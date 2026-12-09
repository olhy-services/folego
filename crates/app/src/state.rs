//! Estado compartilhado entre a UI e as threads de coleta, e chamadas ao helper.

use eframe::egui;
use folego_core::caches::CacheEntry;
use folego_core::collector::{Collector, HistPoint, Snapshot};
use folego_core::docker::DockerDf;
use folego_core::hardware::{self, CoolingControl, ErrorCounters, FaultEvent, GpuSwitching, PrivilegedHwReport};
use serde::Deserialize;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const INSTALLED_HELPER: &str = "/usr/libexec/folego/folego-helper";
pub const BACKUPS_DIR: &str = "/var/lib/folego/backups";

#[derive(Debug, Clone, Default, PartialEq)]
pub enum LockState {
    #[default]
    Locked,
    Waiting,
    Failed(String),
    Unlocked,
}

/// Abrir o folego exige senha de administrador. Só builds de desenvolvimento
/// (debug) pulam a trava.
pub fn gate_required() -> bool {
    !cfg!(debug_assertions)
}

#[derive(Default)]
pub struct Shared {
    pub lock: LockState,
    pub snap: Arc<Snapshot>,
    pub hist: Arc<VecDeque<HistPoint>>,
    pub docker: Option<Result<DockerDf, String>>,
    pub caches: Option<Vec<CacheEntry>>,
    pub faults: Option<Result<Vec<FaultEvent>, String>>,
    pub counters: ErrorCounters,
    pub hw_report: Option<Result<PrivilegedHwReport, String>>,
    pub cooling: Vec<CoolingControl>,
    pub gpu_switching: GpuSwitching,
    pub backups: Vec<BackupInfo>,
    /// Ação em andamento (texto para o usuário).
    pub busy: Option<String>,
    /// Resultado da última ação: (sucesso, mensagem).
    pub message: Option<(bool, String)>,
    pub docker_scanning: bool,
    pub caches_scanning: bool,
    pub wifi: Option<folego_core::net::WifiInfo>,
    /// Conexões TCP abertas por app (só enquanto a aba Rede está aberta).
    pub app_conns: Vec<(String, usize)>,
    pub lan: Option<Result<Vec<folego_core::net::Neighbor>, String>>,
    pub lan_scanning: bool,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct BackupInfo {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub reverted: bool,
    #[serde(default)]
    pub live: bool,
}

pub fn read_backups() -> Vec<BackupInfo> {
    let Ok(rd) = std::fs::read_dir(BACKUPS_DIR) else {
        return Vec::new();
    };
    let mut v: Vec<BackupInfo> = rd
        .flatten()
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path().join("manifest.json")).ok()?).ok())
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

#[derive(Clone)]
pub struct App {
    pub shared: Arc<Mutex<Shared>>,
    pub ctx: egui::Context,
    refresh_docker: Arc<AtomicBool>,
    refresh_caches: Arc<AtomicBool>,
    refresh_faults: Arc<AtomicBool>,
    /// A aba Rede está visível: só então lemos Wi-Fi e conexões.
    pub net_visible: Arc<AtomicBool>,
}

impl App {
    pub fn start(ctx: egui::Context) -> Self {
        let app = App {
            shared: Arc::new(Mutex::new(Shared {
                backups: read_backups(),
                ..Default::default()
            })),
            ctx,
            refresh_docker: Arc::new(AtomicBool::new(true)),
            refresh_caches: Arc::new(AtomicBool::new(true)),
            refresh_faults: Arc::new(AtomicBool::new(true)),
            net_visible: Arc::new(AtomicBool::new(false)),
        };
        // A coleta só começa depois do desbloqueio (senha de administrador).
        if !gate_required() {
            app.unlocked();
        } else {
            app.request_unlock();
        }
        app
    }

    fn unlocked(&self) {
        {
            let mut s = self.lock();
            if s.lock == LockState::Unlocked {
                return;
            }
            s.lock = LockState::Unlocked;
        }
        self.spawn_sampler();
        self.spawn_slow();
        self.spawn_net();
        self.ctx.request_repaint();
    }

    /// Pede a senha de administrador via polkit (janela do sistema).
    pub fn request_unlock(&self) {
        {
            let mut s = self.lock();
            if s.lock == LockState::Waiting {
                return;
            }
            s.lock = LockState::Waiting;
        }
        let me = self.clone();
        std::thread::spawn(move || match call_helper(&["unlock".to_string()]) {
            Ok(_) => me.unlocked(),
            Err(e) => {
                me.lock().lock = LockState::Failed(e);
                me.ctx.request_repaint();
            }
        });
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn spawn_sampler(&self) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("sampler".into())
            .spawn(move || {
                let mut c = Collector::new();
                let mut n: u64 = 0;
                loop {
                    let t0 = Instant::now();
                    c.sample();
                    let cooling = (n % 5 == 0).then(hardware::read_cooling_controls);
                    {
                        let mut s = me.lock();
                        s.snap = Arc::new(c.last_snapshot.clone());
                        s.hist = Arc::new(c.history.clone());
                        if let Some(cool) = cooling {
                            s.cooling = cool;
                        }
                    }
                    me.ctx.request_repaint();
                    n += 1;
                    std::thread::sleep(Duration::from_secs(1).saturating_sub(t0.elapsed()));
                }
            })
            .expect("thread sampler");
    }

    /// Tarefas lentas, cada uma na sua thread de baixa prioridade: rodam no
    /// início, a cada alguns minutos e quando o usuário pede.
    fn spawn_slow(&self) {
        let me = self.clone();
        spawn_periodic(
            "faults",
            self.refresh_faults.clone(),
            Duration::from_secs(300),
            move || {
                let f = hardware::read_kernel_faults(7);
                let counters = hardware::read_error_counters();
                let sw = hardware::read_gpu_switching();
                let mut s = me.lock();
                s.faults = Some(f);
                s.counters = counters;
                s.gpu_switching = sw;
                drop(s);
                me.ctx.request_repaint();
            },
        );
        let me = self.clone();
        spawn_periodic(
            "docker",
            self.refresh_docker.clone(),
            Duration::from_secs(300),
            move || {
                me.lock().docker_scanning = true;
                let r = folego_core::docker::system_df(folego_core::docker::DEFAULT_SOCKET).map_err(|e| e.to_string());
                let mut s = me.lock();
                s.docker = Some(r);
                s.docker_scanning = false;
                drop(s);
                me.ctx.request_repaint();
            },
        );
        let me = self.clone();
        spawn_periodic(
            "caches",
            self.refresh_caches.clone(),
            Duration::from_secs(900),
            move || {
                me.lock().caches_scanning = true;
                let r = folego_core::util::home_dir()
                    .map(|h| folego_core::caches::scan(&h))
                    .unwrap_or_default();
                let mut s = me.lock();
                s.caches = Some(r);
                s.caches_scanning = false;
                drop(s);
                me.ctx.request_repaint();
            },
        );
    }

    /// Wi-Fi e conexões por app, a cada 5 s, só com a aba Rede aberta.
    fn spawn_net(&self) {
        let me = self.clone();
        std::thread::Builder::new()
            .name("net".into())
            .spawn(move || {
                // SAFETY: setpriority na própria thread.
                unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) };
                let mut n: u64 = 0;
                loop {
                    if me.net_visible.load(Ordering::Relaxed) {
                        let wifi = (n % 2 == 0).then(folego_core::net::read_wifi);
                        let snap = me.lock().snap.clone();
                        let pids: Vec<u32> = snap.apps.iter().flat_map(|a| a.pids.iter().copied()).collect();
                        let by_pid = folego_core::net::connections_by_pid(&pids);
                        let mut per_app: Vec<(String, usize)> = snap
                            .apps
                            .iter()
                            .map(|a| (a.key.clone(), a.pids.iter().filter_map(|p| by_pid.get(p)).sum()))
                            .filter(|(_, c)| *c > 0)
                            .collect();
                        per_app.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
                        let mut s = me.lock();
                        if let Some(w) = wifi {
                            s.wifi = w;
                        }
                        s.app_conns = per_app;
                        drop(s);
                        me.ctx.request_repaint();
                        n += 1;
                    }
                    std::thread::sleep(Duration::from_secs(5));
                }
            })
            .expect("thread net");
    }

    /// Procura aparelhos na rede local (só quando o usuário pede).
    pub fn scan_lan(&self) {
        {
            let mut s = self.lock();
            if s.lan_scanning {
                return;
            }
            s.lan_scanning = true;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let (iface, gw) =
                    folego_core::net::default_route().ok_or("sem conexão de rede (nenhuma rota padrão)")?;
                let cidr = folego_core::net::read_interfaces()
                    .into_iter()
                    .find(|i| i.name == iface)
                    .and_then(|i| i.ipv4.first().cloned())
                    .ok_or("a interface da rota padrão não tem IPv4")?;
                let oui = folego_core::net::OuiDb::load();
                folego_core::net::scan_lan(&iface, &cidr, Some(gw), &oui)
            })();
            let mut s = me.lock();
            s.lan = Some(r.map_err(|e: String| e));
            s.lan_scanning = false;
            drop(s);
            me.ctx.request_repaint();
        });
    }

    /// Finaliza processos: os do usuário direto; os de outros usuários pelo
    /// helper (o sistema pede a senha).
    pub fn kill(&self, label: &str, pids: Vec<u32>) {
        let label = label.to_string();
        self.run_task(&format!("Finalizando {label}…"), move || {
            let rep = folego_core::procs::terminate(&pids, Duration::from_secs(5));
            let mut ended = rep.ended.len();
            let mut stuck = rep.stuck.len();
            if !rep.denied.is_empty() {
                let mut args = vec!["kill".to_string()];
                args.extend(rep.denied.iter().map(|p| p.to_string()));
                let v = call_helper(&args)?;
                if let Some(d) = v
                    .get("data")
                    .and_then(|d| serde_json::from_value::<folego_core::procs::KillReport>(d.clone()).ok())
                {
                    ended += d.ended.len();
                    stuck += d.stuck.len();
                }
            }
            if stuck > 0 {
                Err(format!("{label}: {ended} finalizado(s), {stuck} não responderam"))
            } else {
                Ok(format!("{label} finalizado ({ended} processo(s))"))
            }
        });
    }

    pub fn refresh_docker(&self) {
        self.refresh_docker.store(true, Ordering::SeqCst);
    }
    pub fn refresh_caches(&self) {
        self.refresh_caches.store(true, Ordering::SeqCst);
    }
    pub fn refresh_faults(&self) {
        self.refresh_faults.store(true, Ordering::SeqCst);
    }

    /// Roda uma tarefa em segundo plano mostrando "ocupado" na UI.
    pub fn run_task(&self, label: &str, f: impl FnOnce() -> Result<String, String> + Send + 'static) {
        {
            let mut s = self.lock();
            if s.busy.is_some() {
                return;
            }
            s.busy = Some(label.to_string());
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let r = f();
            let mut s = me.lock();
            s.busy = None;
            s.message = Some(match r {
                Ok(m) => (true, m),
                Err(e) => (false, e),
            });
            s.backups = read_backups();
            drop(s);
            me.ctx.request_repaint();
        });
    }

    /// Chama o helper via pkexec (o polkit pede a senha na janela do sistema).
    pub fn helper(&self, label: &str, args: Vec<String>, after: Option<fn(&App, &serde_json::Value)>) {
        let me = self.clone();
        self.run_task(label, move || {
            let v = call_helper(&args)?;
            if let Some(cb) = after {
                if let Some(d) = v.get("data") {
                    cb(&me, d);
                }
            }
            Ok(v.get("message").and_then(|m| m.as_str()).unwrap_or("ok").to_string())
        });
    }
}

/// Caminho do helper: o instalado pelo pacote, ou (em desenvolvimento) o
/// binário ao lado do executável atual.
pub fn helper_path() -> Option<PathBuf> {
    let installed = PathBuf::from(INSTALLED_HELPER);
    if installed.is_file() {
        return Some(installed);
    }
    let dev = std::env::current_exe().ok()?.parent()?.join("folego-helper");
    dev.is_file().then_some(dev)
}

pub fn helper_is_installed() -> bool {
    PathBuf::from(INSTALLED_HELPER).is_file()
}

pub fn call_helper(args: &[String]) -> Result<serde_json::Value, String> {
    let helper = helper_path().ok_or("helper não encontrado: instale o pacote do folego")?;
    let out = std::process::Command::new("pkexec")
        .arg(&helper)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("não consegui rodar o pkexec: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if let Some(line) = stdout.lines().rev().find(|l| l.starts_with('{')) {
        let v: serde_json::Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        if v.get("ok").and_then(|o| o.as_bool()) == Some(true) {
            return Ok(v);
        }
        return Err(v
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("erro no helper")
            .to_string());
    }
    match out.status.code() {
        Some(126) => Err("autorização cancelada".into()),
        Some(127) => Err("não autorizado pelo polkit".into()),
        _ => Err(format!(
            "helper falhou: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
    }
}

/// Roda `job` agora, a cada `every` e sempre que `flag` virar true.
fn spawn_periodic(name: &str, flag: Arc<AtomicBool>, every: Duration, mut job: impl FnMut() + Send + 'static) {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // Prioridade mínima de CPU: medir caches não deve atrapalhar o usuário.
            // SAFETY: setpriority na própria thread (tid 0 = chamador).
            unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 19) };
            let mut last: Option<Instant> = None;
            loop {
                let due = last.map(|l| l.elapsed() >= every).unwrap_or(true);
                if flag.swap(false, Ordering::SeqCst) || due {
                    last = Some(Instant::now());
                    job();
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        })
        .expect("thread periódica");
}
