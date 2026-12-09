//! Janela principal: barra lateral, tela de bloqueio, avisos, confirmações e
//! screenshots automáticas.

mod app_icons;
mod cleanup;
mod disk;
mod hardware;
pub mod icons;
mod memory;
mod network;
mod overview;
mod processes;
pub mod theme;
mod tuning;
pub mod widgets;

use crate::state::{self, App, LockState};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, StrokeKind};
use folego_core::caches::CacheEntry;
use folego_core::collector::{HistPoint, Snapshot};
use folego_core::diagnose::{self, Alert, Hint, Severity};
use folego_core::format::bytes;
use folego_core::tuning::ApplyRequest;
use icons::Icon;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use theme::{font, font_semi};
use widgets::Btn;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Processes,
    Memory,
    Disk,
    Network,
    Hardware,
    Cleanup,
    Tuning,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::Overview,
        Tab::Processes,
        Tab::Memory,
        Tab::Disk,
        Tab::Network,
        Tab::Hardware,
        Tab::Cleanup,
        Tab::Tuning,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Visão geral",
            Tab::Processes => "Processos",
            Tab::Memory => "Memória e swap",
            Tab::Disk => "Disco",
            Tab::Network => "Rede",
            Tab::Hardware => "Hardware",
            Tab::Cleanup => "Limpeza",
            Tab::Tuning => "Ajustes",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Tab::Overview => Icon::Overview,
            Tab::Processes => Icon::Processes,
            Tab::Memory => Icon::Memory,
            Tab::Disk => Icon::Disk,
            Tab::Network => Icon::Network,
            Tab::Hardware => Icon::Hardware,
            Tab::Cleanup => Icon::Cleanup,
            Tab::Tuning => Icon::Tuning,
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Tab::Overview => "visao-geral",
            Tab::Processes => "processos",
            Tab::Memory => "memoria",
            Tab::Disk => "disco",
            Tab::Network => "rede",
            Tab::Hardware => "hardware",
            Tab::Cleanup => "limpeza",
            Tab::Tuning => "ajustes",
        }
    }
}

/// Ação que exige confirmação explícita.
#[derive(Clone)]
pub enum Confirm {
    DockerBuilderPrune(u64),
    DockerImagePrune(u64),
    CleanCache(CacheEntry),
    Apply(ApplyRequest, Vec<String>),
    Revert(String, String),
    HwSet {
        target: String,
        value: String,
        label: String,
    },
    /// Finalizar processos: nome, PIDs, memória que volta (RAM, swap) e se
    /// algum é de outro usuário (vai pedir senha).
    Kill {
        label: String,
        pids: Vec<u32>,
        ram: u64,
        swap: u64,
        others: bool,
    },
}

/// Cópia do estado compartilhado usada durante um frame (sem segurar o lock).
pub struct View {
    pub snap: Arc<Snapshot>,
    pub hist: Arc<VecDeque<HistPoint>>,
    pub docker: Option<Result<folego_core::docker::DockerDf, String>>,
    pub caches: Option<Vec<CacheEntry>>,
    pub faults: Option<Result<Vec<folego_core::hardware::FaultEvent>, String>>,
    pub counters: folego_core::hardware::ErrorCounters,
    pub hw_report: Option<Result<folego_core::hardware::PrivilegedHwReport, String>>,
    pub cooling: Vec<folego_core::hardware::CoolingControl>,
    pub gpu_switching: folego_core::hardware::GpuSwitching,
    pub backups: Vec<state::BackupInfo>,
    pub busy: Option<String>,
    pub message: Option<(bool, String)>,
    pub docker_scanning: bool,
    pub caches_scanning: bool,
    pub alerts: Vec<Alert>,
    pub lock: LockState,
    pub wifi: Option<folego_core::net::WifiInfo>,
    pub app_conns: Vec<(String, usize)>,
    pub lan: Option<Result<Vec<folego_core::net::Neighbor>, String>>,
    pub lan_scanning: bool,
}

impl View {
    /// Alertas que pedem atenção (aviso ou crítico).
    pub fn attention(&self) -> usize {
        self.alerts.iter().filter(|a| a.severity != Severity::Info).count()
    }
}

pub struct FolegoApp {
    pub app: App,
    pub tab: Tab,
    pub confirm: Option<Confirm>,
    pub procs: processes::ProcState,
    pub tuning: tuning::TuningState,
    /// Painel de detalhes de um processo (aberto ao clicar nele).
    pub details: Option<processes::Details>,
    /// Ícones dos apps vindos do tema do sistema.
    pub icons: app_icons::AppIcons,
    /// Barra lateral só com ícones (Ctrl+B). Fica salva entre aberturas.
    nav_collapsed: bool,
    screenshots: Option<ScreenshotRun>,
}

/// O que cada screenshot automática mostra.
#[derive(Clone, Copy)]
enum Shot {
    Lock,
    Tab(Tab),
    /// Aba Processos com o painel de detalhes aberto.
    Details,
}

struct ScreenshotRun {
    dir: PathBuf,
    started: std::time::Instant,
    index: usize,
    frames: u32,
    pending: Arc<std::sync::atomic::AtomicBool>,
}

impl ScreenshotRun {
    fn list() -> Vec<Shot> {
        let mut v = vec![Shot::Lock];
        v.extend(Tab::ALL.iter().map(|t| Shot::Tab(*t)));
        v.push(Shot::Details);
        v
    }
}

impl FolegoApp {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshots: Option<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        FolegoApp {
            app: App::start(cc.egui_ctx.clone()),
            tab: Tab::Overview,
            confirm: None,
            procs: Default::default(),
            tuning: Default::default(),
            details: None,
            icons: Default::default(),
            // Screenshots do README saem sempre com a barra aberta.
            nav_collapsed: screenshots.is_none() && nav_pref_path().is_some_and(|p| p.exists()),
            screenshots: screenshots.map(|dir| {
                let _ = std::fs::create_dir_all(&dir);
                ScreenshotRun {
                    dir,
                    started: std::time::Instant::now(),
                    index: 0,
                    frames: 0,
                    pending: Default::default(),
                }
            }),
        }
    }

    fn view(&self) -> View {
        let s = self.app.lock();
        let ex_docker = s.docker.as_ref().and_then(|d| d.as_ref().ok()).cloned();
        let ex_caches = s.caches.clone().unwrap_or_default();
        let ex_faults = s
            .faults
            .as_ref()
            .and_then(|f| f.as_ref().ok())
            .cloned()
            .unwrap_or_default();
        let alerts = if s.lock == LockState::Unlocked && s.snap.mem.total > 0 {
            diagnose::diagnose(
                &s.snap,
                &s.hist,
                &diagnose::Extras {
                    docker: ex_docker.as_ref(),
                    caches: &ex_caches,
                    faults: &ex_faults,
                },
            )
        } else {
            Vec::new()
        };
        View {
            snap: s.snap.clone(),
            hist: s.hist.clone(),
            docker: s.docker.clone(),
            caches: s.caches.clone(),
            faults: s.faults.clone(),
            counters: s.counters.clone(),
            hw_report: s.hw_report.clone(),
            cooling: s.cooling.clone(),
            gpu_switching: s.gpu_switching.clone(),
            backups: s.backups.clone(),
            busy: s.busy.clone(),
            message: s.message.clone(),
            docker_scanning: s.docker_scanning,
            caches_scanning: s.caches_scanning,
            alerts,
            lock: s.lock.clone(),
            wifi: s.wifi.clone(),
            app_conns: s.app_conns.clone(),
            lan: s.lan.clone(),
            lan_scanning: s.lan_scanning,
        }
    }

    /// Nas screenshots (que vão para o README), esconde dados pessoais:
    /// usuário, pasta pessoal, nome do computador, rede Wi-Fi, IPs da rede
    /// local, nomes e MACs dos aparelhos.
    fn redact(&self, v: &mut View) {
        if self.screenshots.is_none() {
            return;
        }
        if let Some(w) = &mut v.wifi {
            w.ssid = "Minha rede".into();
        }
        if let Some(Ok(list)) = &mut v.lan {
            for n in list.iter_mut() {
                n.mac = format!("{}:xx:xx:xx", n.mac.get(..8).unwrap_or(""));
                n.ip = self.anon(&n.ip.to_string()).parse().unwrap_or(n.ip);
                if n.is_me {
                    n.hostname = Some("meu-notebook".into());
                } else if n.hostname.is_some() {
                    n.hostname = Some("pc-da-sala".into());
                }
            }
        }
        let mut snap = (*v.snap).clone();
        for n in &mut snap.net {
            n.iface.ipv4 = n.iface.ipv4.iter().map(|a| self.anon(a)).collect();
            n.iface.mac = format!("{}:xx:xx:xx", n.iface.mac.get(..8).unwrap_or(""));
        }
        for a in &mut snap.apps {
            a.key = self.anon(&a.key);
            a.top_name = self.anon(&a.top_name);
            for m in &mut a.members {
                m.name = self.anon(&m.name);
            }
        }
        for l in &mut snap.logs {
            l.path = self.anon(&l.path);
        }
        v.snap = Arc::new(snap);
        if let Some(c) = &mut v.caches {
            for e in c.iter_mut() {
                e.path = PathBuf::from(self.anon(&e.path.display().to_string()));
            }
        }
        if let Some(Ok(f)) = &mut v.faults {
            for e in f.iter_mut() {
                e.message = self.anon(&e.message);
            }
        }
        for (k, _) in &mut v.app_conns {
            *k = self.anon(k);
        }
        for a in &mut v.alerts {
            a.title = self.anon(&a.title);
            a.detail = self.anon(&a.detail);
        }
    }

    /// Troca dados pessoais num texto (só nas screenshots).
    pub fn anon(&self, s: &str) -> String {
        anon_text(s, self.screenshots.is_some())
    }
}

/// Troca dados pessoais num texto quando `on` (screenshots do README).
pub fn anon_text(s: &str, on: bool) -> String {
    {
        if !on {
            return s.to_string();
        }
        let mut out = s.to_string();
        if let Some(h) = folego_core::util::home_dir() {
            let h = h.display().to_string();
            if h.len() > 1 {
                out = out.replace(&h, "~");
            }
        }
        if let Some(host) = folego_core::util::read_trim("/proc/sys/kernel/hostname") {
            out = out.replace(&host, "meu-notebook");
        }
        if let Ok(user) = std::env::var("USER") {
            if user.len() > 2 {
                out = out.replace(&user, "voce");
            }
        }
        // Prefixo da rede local (ex.: 192.168.100.) → 192.168.1.
        if let Some((_, gw)) = folego_core::net::default_route() {
            let o = gw.octets();
            out = out.replace(&format!("{}.{}.{}.", o[0], o[1], o[2]), "192.168.1.");
        }
        out
    }
}

impl FolegoApp {
    pub fn redacting(&self) -> bool {
        self.screenshots.is_some()
    }

    pub fn follow_hint(&mut self, h: Hint, v: &View) {
        match h {
            Hint::ApplyAiPreset => {
                self.tab = Tab::Tuning;
                let req = folego_core::tuning::Preset::AiNotebook.request(v.snap.mem.total);
                let changes = tuning::describe_changes(&req, &v.snap);
                self.confirm = Some(Confirm::Apply(req, changes));
            }
            Hint::OpenProcesses => self.tab = Tab::Processes,
            Hint::OpenCleanup => self.tab = Tab::Cleanup,
            Hint::OpenHardware => self.tab = Tab::Hardware,
            Hint::OpenTuning => self.tab = Tab::Tuning,
        }
    }

    // ------------------------------------------------------------ barra lateral

    fn sidebar(&mut self, ui: &mut egui::Ui, v: &View) {
        let k = theme::t(ui);
        let collapsed = self.nav_collapsed;
        ui.add_space(18.0);
        let mut toggle = false;
        if collapsed {
            ui.vertical_centered(|ui| {
                brand_mark(ui, 22.0);
                ui.add_space(14.0);
                toggle = nav_toggle(ui, Icon::NavExpand, "Expandir menu (Ctrl+B)");
            });
        } else {
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                brand_mark(ui, 22.0);
                ui.add_space(2.0);
                ui.label(RichText::new("fôlego").font(font_semi(17.0)).color(k.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    toggle = nav_toggle(ui, Icon::NavCollapse, "Recolher menu (Ctrl+B)");
                });
            });
        }
        if toggle {
            self.set_nav_collapsed(!collapsed);
        }
        ui.add_space(20.0);
        let attention = v.attention();
        for tab in Tab::ALL {
            let badge = (tab == Tab::Overview && attention > 0).then_some(attention);
            let nav = if collapsed { NavStyle::Icon } else { NavStyle::Full };
            if nav_item(ui, nav, tab.icon(), tab.label(), self.tab == tab, badge) {
                self.tab = tab;
            }
        }
        if collapsed {
            return;
        }

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .font(font(11.5))
                        .color(k.faint),
                );
                if !state::helper_is_installed() {
                    ui.label(RichText::new("· helper não instalado").font(font(11.5)).color(k.warn));
                }
            });
            ui.add_space(10.0);
            let s = &v.snap;
            if s.mem.total > 0 {
                let mini = |ui: &mut egui::Ui, label: &str, value: String, frac: f32, color: Color32| {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width() - 8.0, 30.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(label).font(font(12.0)).color(k.muted));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(value).font(font(12.0)).color(k.text));
                                    });
                                });
                                widgets::bar(ui, frac, color, 4.0);
                            },
                        );
                    });
                };
                let swap_frac = s.mem.swap_used() as f32 / s.mem.swap_total.max(1) as f32;
                mini(ui, "Swap", bytes(s.mem.swap_used()), swap_frac, k.swap);
                let ram_frac = s.mem.used() as f32 / s.mem.total.max(1) as f32;
                mini(
                    ui,
                    "Memória",
                    folego_core::format::percent(ram_frac as f64 * 100.0),
                    ram_frac,
                    k.mem,
                );
                mini(
                    ui,
                    "CPU",
                    format!("{:.0}%", s.cpu_total),
                    s.cpu_total as f32 / 100.0,
                    k.cpu,
                );
            }
        });
    }

    // ------------------------------------------------------------ bloqueio

    fn lock_screen(&mut self, ui: &mut egui::Ui, lock: &LockState) {
        let k = theme::t(ui);
        let card_w = 400.0;
        let avail = ui.available_rect_before_wrap();
        let card = Rect::from_center_size(avail.center() - vec2(0.0, 30.0), vec2(card_w, 300.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
                ui.painter().rect(r, 14.0, k.surface, Stroke::new(1.0, k.border), StrokeKind::Inside);
                icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(22.0, 22.0)), Icon::Lock, k.text);
                ui.add_space(18.0);
                ui.label(RichText::new("O fôlego está bloqueado").font(font_semi(20.0)).color(k.text));
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "Só administradores deste computador podem abrir. Confirme a senha na janela do sistema: o fôlego não vê nem guarda a senha.",
                        )
                        .font(font(13.5))
                        .color(k.muted),
                    )
                    .wrap(),
                );
                ui.add_space(20.0);
                match lock {
                    LockState::Waiting => {
                        ui.horizontal(|ui| {
                            let w = 210.0;
                            ui.add_space((ui.available_width() - w) / 2.0);
                            ui.add(egui::Spinner::new().size(14.0).color(k.muted));
                            ui.label(RichText::new("Aguardando a janela de senha…").font(font(13.5)).color(k.muted));
                        });
                    }
                    LockState::Failed(e) => {
                        let msg = match e.as_str() {
                            "autorização cancelada" => "A janela de senha foi fechada.".to_string(),
                            "não autorizado pelo polkit" => {
                                "Este usuário não é administrador (grupo sudo) ou a senha não confere.".to_string()
                            }
                            other => other.to_string(),
                        };
                        ui.label(RichText::new(msg).font(font(13.5)).color(k.crit));
                        ui.add_space(12.0);
                        if ui.add(Btn::primary("Desbloquear")).clicked() {
                            self.app.request_unlock();
                        }
                    }
                    _ => {
                        if ui.add(Btn::primary("Desbloquear")).clicked() {
                            self.app.request_unlock();
                        }
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------ avisos

    fn toast(&mut self, ctx: &egui::Context, v: &View) {
        let (icon, color, text, closable) = if let Some(b) = &v.busy {
            (None, theme::tc(ctx).muted, b.clone(), false)
        } else if let Some((ok, m)) = &v.message {
            let k = theme::tc(ctx);
            if *ok {
                (Some(Icon::Ok), k.ok, m.clone(), true)
            } else {
                (Some(Icon::Crit), k.crit, m.clone(), true)
            }
        } else {
            return;
        };
        let k = theme::tc(ctx);
        let mut close = false;
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(k.surface)
                    .stroke(Stroke::new(1.0, k.border_strong))
                    .corner_radius(CornerRadius::same(10))
                    .shadow(ui.visuals().popup_shadow)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.horizontal(|ui| {
                            match icon {
                                Some(i) => {
                                    icons::show(ui, i, 16.0, color);
                                }
                                None => {
                                    ui.add(egui::Spinner::new().size(14.0).color(k.accent));
                                }
                            }
                            ui.add(egui::Label::new(RichText::new(text).font(font(13.5)).color(k.text)).wrap());
                            if closable && ui.add(Btn::ghost("Fechar").small()).clicked() {
                                close = true;
                            }
                        });
                    });
            });
        if close {
            self.app.lock().message = None;
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = self.confirm.clone() else { return };
        let k = theme::tc(ctx);
        let (title, intro, list, footer, button, danger): (&str, String, Vec<String>, Vec<String>, &str, bool) =
            match &c {
                Confirm::DockerBuilderPrune(sz) => (
                    "Limpar o cache de build do Docker?",
                    format!("Libera até {}.", bytes(*sz)),
                    vec![],
                    vec!["O cache volta no próximo docker build, que vai ser mais lento uma vez.".into()],
                    "Limpar cache",
                    true,
                ),
                Confirm::DockerImagePrune(sz) => (
                    "Apagar imagens órfãs?",
                    format!("Imagens sem tag e sem container. Até {} recuperáveis.", bytes(*sz)),
                    vec![],
                    vec![],
                    "Apagar imagens",
                    true,
                ),
                Confirm::CleanCache(e) => (
                    "Limpar este cache?",
                    format!("{}: {} em {}", e.label, bytes(e.size), e.path.display()),
                    vec![match &e.cleaner {
                        folego_core::caches::Cleaner::Command { program, args } => {
                            format!("{program} {}", args.join(" "))
                        }
                        _ => "Apaga o conteúdo da pasta; a pasta continua existindo.".into(),
                    }],
                    if e.note.is_empty() {
                        vec![]
                    } else {
                        vec![e.note.clone()]
                    },
                    "Limpar",
                    true,
                ),
                Confirm::Apply(req, changes) => (
                    "Aplicar estes ajustes?",
                    "O que vai mudar:".into(),
                    changes
                        .iter()
                        .filter(|c| !c.ends_with("(sem mudança)"))
                        .cloned()
                        .collect(),
                    vec![
                        "Um backup é feito antes, e dá para reverter na aba Ajustes.".into(),
                        if req.live {
                            "O sistema pede a senha na janela dele. O fôlego não vê nem guarda a senha.".into()
                        } else {
                            "Só a configuração é gravada: vale a partir do próximo boot.".into()
                        },
                    ],
                    "Aplicar",
                    false,
                ),
                Confirm::Revert(id, label) => (
                    "Reverter este ajuste?",
                    format!("{label} ({id})"),
                    vec![],
                    vec!["Os arquivos e valores de antes voltam ao lugar.".into()],
                    "Reverter",
                    false,
                ),
                Confirm::HwSet { label, .. } => {
                    ("Alterar o hardware?", label.clone(), vec![], vec![], "Alterar", false)
                }
                Confirm::Kill {
                    label,
                    pids,
                    ram,
                    swap,
                    others,
                } => (
                    "Finalizar?",
                    if pids.len() == 1 {
                        format!("{label} (PID {})", pids[0])
                    } else {
                        format!("{label}: {} processos", pids.len())
                    },
                    vec![format!(
                        "Libera cerca de {} de RAM e {} de swap.",
                        bytes(*ram),
                        bytes(*swap)
                    )],
                    {
                        let mut f = vec![
                        "O app recebe um pedido para fechar; quem não fechar em 5 segundos é forçado. Trabalho não salvo nele se perde.".to_string(),
                    ];
                        if *others {
                            f.push("Alguns processos são de outro usuário: o sistema vai pedir a senha.".into());
                        }
                        f
                    },
                    "Finalizar",
                    true,
                ),
            };
        let mut close = false;
        let mut go = false;
        let modal = egui::Modal::new(egui::Id::unique("confirm"))
            .backdrop_color(Color32::from_black_alpha(if ctx.global_style().visuals.dark_mode {
                150
            } else {
                70
            }))
            .frame(
                egui::Frame::new()
                    .fill(k.surface)
                    .stroke(Stroke::new(1.0, k.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .shadow(ctx.global_style().visuals.window_shadow)
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(RichText::new(title).font(font_semi(17.0)).color(k.text));
                ui.add(egui::Label::new(RichText::new(&intro).font(font(13.5)).color(k.muted)).wrap());
                if !list.is_empty() {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(k.raised)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for l in &list {
                                ui.add(egui::Label::new(RichText::new(l).font(font(13.0)).color(k.text)).wrap());
                            }
                        });
                }
                for f in &footer {
                    ui.add(egui::Label::new(RichText::new(f).font(font(12.5)).color(k.muted)).wrap());
                }
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = if danger {
                        Btn::new(button, widgets::Kind::Danger)
                    } else {
                        Btn::primary(button)
                    };
                    if ui.add(b).clicked() {
                        go = true;
                    }
                    if ui.add(Btn::secondary("Cancelar")).clicked() {
                        close = true;
                    }
                });
            });
        if modal.should_close() {
            close = true;
        }
        if go {
            self.run_confirmed(c);
            close = true;
        }
        if close {
            self.confirm = None;
        }
    }

    fn run_confirmed(&mut self, c: Confirm) {
        use folego_core::docker;
        let app = self.app.clone();
        match c {
            Confirm::DockerBuilderPrune(_) => {
                let a2 = app.clone();
                app.run_task("Limpando o cache de build do Docker…", move || {
                    let r = docker::builder_prune(docker::DEFAULT_SOCKET).map_err(|e| e.to_string())?;
                    a2.refresh_docker();
                    Ok(format!("Docker: {} liberados", bytes(r)))
                });
            }
            Confirm::DockerImagePrune(_) => {
                let a2 = app.clone();
                app.run_task("Apagando imagens órfãs…", move || {
                    let r = docker::image_prune_dangling(docker::DEFAULT_SOCKET).map_err(|e| e.to_string())?;
                    a2.refresh_docker();
                    Ok(format!("Docker: {} liberados", bytes(r)))
                });
            }
            Confirm::CleanCache(e) => {
                let a2 = app.clone();
                app.run_task(&format!("Limpando {}…", e.label), move || {
                    folego_core::caches::clean(&e)?;
                    let after = folego_core::caches::dir_size(&e.path);
                    a2.refresh_caches();
                    Ok(format!(
                        "{}: {} liberados",
                        e.label,
                        bytes(e.size.saturating_sub(after))
                    ))
                });
            }
            Confirm::Apply(req, _) => {
                let json = serde_json::to_string(&req).unwrap_or_default();
                app.helper(
                    "Aplicando ajustes (o sistema vai pedir a senha)…",
                    vec!["apply".into(), json],
                    None,
                );
            }
            Confirm::Revert(id, _) => {
                app.helper("Revertendo…", vec!["revert".into(), id], None);
            }
            Confirm::HwSet { target, value, .. } => {
                app.helper("Alterando o hardware…", vec!["hw-set".into(), target, value], None);
            }
            Confirm::Kill { label, pids, .. } => {
                if self.details.as_ref().map(|d| pids.contains(&d.pid)).unwrap_or(false) {
                    self.details = None;
                }
                app.kill(&label, pids);
            }
        }
    }

    /// Devolve true se a screenshot atual é da tela de bloqueio.
    fn screenshot_step(&mut self, ctx: &egui::Context) -> bool {
        let Some(run) = &mut self.screenshots else { return false };
        let shots = ScreenshotRun::list();
        if run.index == 1 && run.pending.load(std::sync::atomic::Ordering::SeqCst) {
            // Ainda capturando a tela de bloqueio.
            ctx.request_repaint();
            return true;
        }
        if run.index == 0 {
            // A tela de bloqueio sai logo; o resto espera os dados chegarem.
            run.frames += 1;
            if run.frames >= 6 && !run.pending.load(std::sync::atomic::Ordering::SeqCst) {
                take(ctx, run, "bloqueio");
                run.index = 1;
                run.frames = 0;
            }
            ctx.request_repaint();
            return true;
        }
        if run.started.elapsed() < std::time::Duration::from_secs(25) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return false;
        }
        if run.pending.load(std::sync::atomic::Ordering::SeqCst) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return false;
        }
        let (tab, name) = match shots.get(run.index).copied() {
            Some(Shot::Tab(t)) => (t, t.slug()),
            Some(Shot::Details) => (Tab::Processes, "processo-detalhes"),
            _ => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return false;
            }
        };
        if self.tab != tab || (name == "processo-detalhes" && self.details.is_none()) {
            self.tab = tab;
            run.frames = 0;
            if name == "processo-detalhes" {
                // O maior app com vários processos, aberto, e o maior processo dele.
                let snap = self.app.lock().snap.clone();
                if let Some(a) = snap.apps.iter().find(|a| a.count > 1 && a.key != "kernel") {
                    self.procs.expanded = Some(a.key.clone());
                    if let Some(m) = a.members.iter().max_by_key(|m| m.rss_anon + m.swap) {
                        self.details = Some(processes::Details::new(m.pid, &a.key));
                    }
                }
            }
        }
        if tab == Tab::Network && run.frames == 0 && self.app.lock().lan.is_none() {
            self.app.scan_lan();
        }
        if tab == Tab::Network && (self.app.lock().lan_scanning || self.app.lock().wifi.is_none()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            run.frames = 1;
            return false;
        }
        run.frames += 1;
        if run.frames < 4 {
            ctx.request_repaint();
            return false;
        }
        take(ctx, run, name);
        run.index += 1;
        false
    }
}

fn take(ctx: &egui::Context, run: &mut ScreenshotRun, name: &str) {
    let dark = ctx.global_style().visuals.dark_mode;
    let path = run.dir.join(format!("{name}{}.png", if dark { "" } else { "-claro" }));
    let pending = run.pending.clone();
    pending.store(true, std::sync::atomic::Ordering::SeqCst);
    let ctx2 = ctx.clone();
    ctx.request_screenshot(move |img| {
        match save_png(&path, &img) {
            Ok(()) => eprintln!("salvo {}", path.display()),
            Err(e) => eprintln!("screenshot {}: {e}", path.display()),
        }
        pending.store(false, std::sync::atomic::Ordering::SeqCst);
        ctx2.request_repaint();
    });
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(f),
        img.resolution()[0] as u32,
        img.resolution()[1] as u32,
    );
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
    w.write_image_data(&data).map_err(|e| e.to_string())
}

/// Marca do fôlego: quadrado arredondado no acento com uma onda de respiração.
/// Arquivo-marcador da preferência "barra lateral recolhida" (existe = recolhida).
fn nav_pref_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| folego_core::util::home_dir().map(|h| h.join(".config")))?;
    Some(base.join("folego").join("nav-collapsed"))
}

impl FolegoApp {
    fn set_nav_collapsed(&mut self, collapsed: bool) {
        self.nav_collapsed = collapsed;
        let Some(p) = nav_pref_path() else { return };
        if collapsed {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&p, b"");
        } else {
            let _ = std::fs::remove_file(&p);
        }
    }
}

fn brand_mark(ui: &mut egui::Ui, size: f32) {
    let k = theme::t(ui);
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect_filled(r, size * 0.28, k.accent);
    let pts: Vec<egui::Pos2> = (0..=24)
        .map(|i| {
            let f = i as f32 / 24.0;
            let x = r.left() + size * (0.2 + 0.6 * f);
            let y = r.center().y - (f * std::f32::consts::TAU).sin() * size * 0.16;
            pos2(x, y)
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(pts, Stroke::new(size * 0.09, k.on_accent)));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NavStyle {
    /// Ícone e nome.
    Full,
    /// Só o ícone (barra recolhida); o nome aparece no tooltip.
    Icon,
}

/// Botão de recolher/expandir a barra lateral.
fn nav_toggle(ui: &mut egui::Ui, icon: Icon, hint: &str) -> bool {
    let k = theme::t(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(r, 6.0, k.hover.gamma_multiply(0.7));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fg = if resp.hovered() { k.text } else { k.muted };
    icons::paint(
        ui.painter(),
        Rect::from_center_size(r.center(), vec2(16.0, 16.0)),
        icon,
        fg,
    );
    resp.on_hover_text(hint).clicked()
}

fn nav_item(ui: &mut egui::Ui, style: NavStyle, icon: Icon, label: &str, selected: bool, badge: Option<usize>) -> bool {
    let k = theme::t(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let resp = if style == NavStyle::Icon {
        resp.on_hover_text(label)
    } else {
        resp
    };
    let hovered = resp.hovered();
    if selected {
        ui.painter()
            .rect(r, 8.0, k.raised, Stroke::new(1.0, k.border), StrokeKind::Inside);
    } else if hovered {
        ui.painter().rect_filled(r, 8.0, k.hover.gamma_multiply(0.7));
    }
    let fg = if selected || hovered { k.text } else { k.muted };
    let icon_rect = match style {
        NavStyle::Full => Rect::from_min_size(pos2(r.left() + 10.0, r.center().y - 8.0), vec2(16.0, 16.0)),
        NavStyle::Icon => Rect::from_center_size(r.center(), vec2(16.0, 16.0)),
    };
    icons::paint(ui.painter(), icon_rect, icon, if selected { k.accent } else { fg });
    if style == NavStyle::Icon {
        // Recolhida: o número vira um ponto no canto do ícone.
        if badge.is_some() {
            ui.painter()
                .circle_filled(pos2(icon_rect.right() + 1.0, icon_rect.top()), 3.5, k.warn);
        }
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.add_space(2.0);
        return resp.clicked();
    }
    ui.painter().text(
        pos2(r.left() + 36.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        if selected { font_semi(13.5) } else { font(13.5) },
        fg,
    );
    if let Some(n) = badge {
        let txt = n.to_string();
        let g = ui.painter().layout_no_wrap(txt, font_semi(11.5), k.warn);
        let w = (g.size().x + 12.0).max(20.0);
        let br = Rect::from_center_size(pos2(r.right() - 10.0 - w / 2.0, r.center().y), vec2(w, 18.0));
        ui.painter().rect_filled(br, 9.0, k.warn.gamma_multiply(0.16));
        ui.painter().galley(br.center() - g.size() / 2.0, g, k.warn);
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.add_space(2.0);
    resp.clicked()
}

impl eframe::App for FolegoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let force_lock = self.screenshot_step(&ctx);
        let mut v = self.view();
        self.redact(&mut v);
        let k = theme::t(ui);
        let lock = if force_lock { LockState::Waiting } else { v.lock.clone() };

        if lock != LockState::Unlocked {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(k.bg))
                .show(ui, |ui| self.lock_screen(ui, &lock));
            return;
        }

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::B)) {
            self.set_nav_collapsed(!self.nav_collapsed);
        }
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(if self.nav_collapsed { 64.0 } else { 224.0 })
            .frame(
                egui::Frame::new()
                    .fill(k.sidebar)
                    .stroke(Stroke::new(1.0, k.border))
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .show(ui, |ui| self.sidebar(ui, &v));
        self.app
            .net_visible
            .store(self.tab == Tab::Network, std::sync::atomic::Ordering::Relaxed);
        let mut details_rect = None;
        let details_before = self.details.as_ref().map(|d| d.pid);
        if self.tab == Tab::Processes && self.details.is_some() {
            details_rect = Some(
                egui::Panel::right("details")
                    .resizable(false)
                    .exact_size(380.0)
                    .frame(
                        egui::Frame::new()
                            .fill(k.surface)
                            .stroke(Stroke::new(1.0, k.border))
                            .inner_margin(egui::Margin::symmetric(20, 20)),
                    )
                    .show(ui, |ui| processes::details_panel(self, ui, &v))
                    .response
                    .rect,
            );
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(k.bg))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.tab.slug())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: 28,
                                right: 28,
                                top: 24,
                                bottom: 28,
                            })
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                match self.tab {
                                    Tab::Overview => overview::show(self, ui, &v),
                                    Tab::Processes => processes::show(self, ui, &v),
                                    Tab::Memory => memory::show(self, ui, &v),
                                    Tab::Disk => disk::show(self, ui, &v),
                                    Tab::Network => network::show(self, ui, &v),
                                    Tab::Hardware => hardware::show(self, ui, &v),
                                    Tab::Cleanup => cleanup::show(self, ui, &v),
                                    Tab::Tuning => tuning::show(self, ui, &v),
                                }
                            });
                    });
            });
        // O painel de detalhes fecha com Esc ou com um clique fora dele (menos quando o
        // clique abriu outro processo, que troca o conteúdo do painel).
        if let Some(rect) = details_rect {
            if self.confirm.is_none() {
                let (esc, outside) = ctx.input(|i| {
                    (
                        i.key_pressed(egui::Key::Escape),
                        i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p)),
                    )
                });
                let same = self.details.as_ref().map(|d| d.pid) == details_before;
                if esc || (outside && same) {
                    self.details = None;
                }
            }
        }
        self.toast(&ctx, &v);
        self.confirm_dialog(&ctx);
    }
}

/// Selo de status usado no cabeçalho das páginas.
pub fn status_pill(ui: &mut egui::Ui, v: &View) {
    let k = theme::t(ui);
    let crit = v.alerts.iter().any(|a| a.severity == Severity::Critical);
    let n = v.attention();
    if n == 0 {
        widgets::pill(ui, Some(Icon::Ok), "Tudo certo", k.ok);
    } else if crit {
        widgets::pill(
            ui,
            Some(Icon::Crit),
            &format!("{n} {}", if n == 1 { "problema" } else { "problemas" }),
            k.crit,
        );
    } else {
        widgets::pill(
            ui,
            Some(Icon::Warn),
            &format!("{n} {}", if n == 1 { "alerta" } else { "alertas" }),
            k.warn,
        );
    }
}
