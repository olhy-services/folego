//! Coletor: lê o sistema periodicamente e calcula taxas entre amostras.

use crate::hardware::{self, Battery, Fan, Gpu, TempSensor};
use crate::procfs::{self, CpuTimes, MemInfo, SwapActivity, SwapDev};
use crate::procs::{self, AppGroup};
use crate::sysfs::{self, Disk, Throttle, ZramDevice};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::OnceLock;
use std::time::Instant;

pub fn num_cpus() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| {
        crate::util::read_trim("/sys/devices/system/cpu/present")
            .and_then(|s| s.rsplit(['-', ',']).next()?.parse::<usize>().ok().map(|n| n + 1))
            .or_else(|| std::thread::available_parallelism().ok().map(|n| n.get()))
            .unwrap_or(1)
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetSnap {
    pub iface: crate::net::Interface,
    pub rx_rate: f64,
    pub tx_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskSnap {
    pub disk: Disk,
    pub read_rate: f64,
    pub write_rate: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuSnap {
    pub gpu: Gpu,
    /// Uso estimado 0..=100 (direto do driver ou via RC6 no Intel).
    pub busy: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogFile {
    pub path: String,
    pub size: u64,
    /// bytes/s desde a última medição.
    pub growth: f64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct HistPoint {
    pub cpu: f64,
    pub mem_used: u64,
    pub swap_used: u64,
    pub swap_in: f64,
    pub swap_out: f64,
    pub disk_write: f64,
    pub cpu_temp: Option<f64>,
    /// Uso da GPU mais ocupada (0..=100), se o driver informar.
    #[serde(default)]
    pub gpu: Option<f64>,
    #[serde(default)]
    pub net_rx: f64,
    #[serde(default)]
    pub net_tx: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub uptime: f64,
    pub cpu_total: f64,
    pub cpu_cores: Vec<f64>,
    pub cpu_iowait: f64,
    pub cpu_freqs: Vec<u64>,
    pub cpu_max_freq: u64,
    pub load: (f64, f64, f64),
    pub mem: MemInfo,
    pub swaps: Vec<SwapDev>,
    pub zram: Vec<ZramDevice>,
    /// bytes/s lidos do swap / gravados no swap.
    pub swap_in_rate: f64,
    pub swap_out_rate: f64,
    pub disks: Vec<DiskSnap>,
    /// Interfaces de rede com taxas (bytes/s).
    #[serde(default)]
    pub net: Vec<NetSnap>,
    pub root_fs: Option<(u64, u64)>,
    pub temps: Vec<TempSensor>,
    pub fans: Vec<Fan>,
    pub cpu_temp: Option<f64>,
    pub throttle: Throttle,
    /// Eventos de throttling desde que o folego abriu.
    pub throttle_since_start: u64,
    pub gpus: Vec<GpuSnap>,
    pub batteries: Vec<Battery>,
    pub on_ac: Option<bool>,
    pub apps: Vec<AppGroup>,
    pub process_count: usize,
    /// Gravação em disco que não foi atribuída a nenhum processo visível (kernel, swap, outros usuários).
    pub unattributed_write_rate: f64,
    pub sysctl: Vec<(String, Option<i64>)>,
    pub logs: Vec<LogFile>,
    /// Segundos desde que o coletor começou.
    pub session_secs: u64,
}

impl Snapshot {
    pub fn ssd_written_since_boot(&self) -> u64 {
        self.disks
            .iter()
            .filter(|d| !d.disk.rotational)
            .map(|d| d.disk.stat.write_bytes)
            .sum()
    }
    /// Interfaces físicas (Wi-Fi e cabo): o tráfego que sai/entra de verdade.
    pub fn net_physical(&self) -> impl Iterator<Item = &NetSnap> {
        self.net
            .iter()
            .filter(|n| matches!(n.iface.kind, crate::net::IfKind::Wifi | crate::net::IfKind::Ethernet))
    }

    pub fn zram_total(&self) -> u64 {
        self.swaps
            .iter()
            .filter(|s| s.kind == procfs::SwapKind::Zram)
            .map(|s| s.size)
            .sum()
    }
}

#[derive(Clone, Copy)]
struct PrevProc {
    start: u64,
    written: u64,
    cpu: u64,
}

pub struct Collector {
    started: Instant,
    last: Option<Instant>,
    last_procs: Option<Instant>,
    prev_cpu: Option<(CpuTimes, Vec<CpuTimes>)>,
    prev_swap: Option<SwapActivity>,
    prev_disks: HashMap<String, sysfs::BlockStat>,
    prev_net: HashMap<String, (u64, u64)>,
    prev_rc6: HashMap<String, (u64, Instant)>,
    prev_procs: HashMap<u32, PrevProc>,
    session_written: HashMap<String, u64>,
    first_throttle: Option<Throttle>,
    prev_logs: HashMap<String, (u64, Instant)>,
    last_logs: Option<Instant>,
    page: u64,
    ticks: u64,
    gpu_names: HashMap<String, String>,
    pub history: VecDeque<HistPoint>,
    pub history_len: usize,
    pub last_snapshot: Snapshot,
    /// Intervalo entre varreduras de processos (custa mais que o resto).
    pub procs_every: std::time::Duration,
}

impl Default for Collector {
    fn default() -> Self {
        Self::new()
    }
}

const LOG_FILES: &[&str] = &[
    "/var/log/syslog",
    "/var/log/kern.log",
    "/var/log/messages",
    "/var/log/journal",
];

impl Collector {
    pub fn new() -> Self {
        Collector {
            started: Instant::now(),
            last: None,
            last_procs: None,
            prev_cpu: None,
            prev_swap: None,
            prev_disks: HashMap::new(),
            prev_net: HashMap::new(),
            prev_rc6: HashMap::new(),
            prev_procs: HashMap::new(),
            session_written: HashMap::new(),
            first_throttle: None,
            prev_logs: HashMap::new(),
            last_logs: None,
            page: procfs::page_size(),
            ticks: procfs::clock_ticks(),
            gpu_names: HashMap::new(),
            history: VecDeque::new(),
            history_len: 300,
            last_snapshot: Snapshot::default(),
            procs_every: std::time::Duration::from_secs(2),
        }
    }

    /// Faz uma amostra completa. Chame a cada ~1 s.
    pub fn sample(&mut self) -> &Snapshot {
        let now = Instant::now();
        let dt = self
            .last
            .map(|l| now.duration_since(l).as_secs_f64())
            .unwrap_or(0.0)
            .max(1e-3);
        let first = self.last.is_none();
        self.last = Some(now);
        let mut s = std::mem::take(&mut self.last_snapshot);

        // CPU
        let stat = crate::util::read_opt("/proc/stat").unwrap_or_default();
        let (tot, cores) = procfs::parse_stat_cpus(&stat);
        if let Some((pt, pc)) = &self.prev_cpu {
            s.cpu_total = procfs::cpu_usage(*pt, tot);
            let dt_all = tot.total.saturating_sub(pt.total).max(1) as f64;
            s.cpu_iowait = tot.iowait.saturating_sub(pt.iowait) as f64 * 100.0 / dt_all;
            s.cpu_cores = cores.iter().zip(pc).map(|(c, p)| procfs::cpu_usage(*p, *c)).collect();
        } else {
            s.cpu_cores = vec![0.0; cores.len()];
        }
        self.prev_cpu = Some((tot, cores));
        s.cpu_freqs = sysfs::read_cpu_freqs();
        if s.cpu_max_freq == 0 {
            s.cpu_max_freq = sysfs::read_cpu_max_freq();
        }
        s.load = procfs::read_loadavg();
        s.uptime = procfs::read_uptime();

        // Memória e swap
        s.mem = procfs::read_meminfo();
        s.swaps = procfs::read_swaps();
        s.zram = sysfs::read_zram_devices();
        let act = procfs::read_swap_activity();
        if let Some(p) = self.prev_swap {
            s.swap_in_rate = act.pswpin.saturating_sub(p.pswpin) as f64 * self.page as f64 / dt;
            s.swap_out_rate = act.pswpout.saturating_sub(p.pswpout) as f64 * self.page as f64 / dt;
        }
        self.prev_swap = Some(act);

        // Discos
        let disks = sysfs::read_disks();
        s.disks = disks
            .into_iter()
            .map(|d| {
                let (r, w) = match self.prev_disks.get(&d.name) {
                    Some(p) => (
                        d.stat.read_bytes.saturating_sub(p.read_bytes) as f64 / dt,
                        d.stat.write_bytes.saturating_sub(p.write_bytes) as f64 / dt,
                    ),
                    None => (0.0, 0.0),
                };
                self.prev_disks.insert(d.name.clone(), d.stat);
                DiskSnap {
                    disk: d,
                    read_rate: r,
                    write_rate: w,
                }
            })
            .collect();
        s.root_fs = sysfs::fs_space("/");

        // Rede
        s.net = crate::net::read_interfaces()
            .into_iter()
            .map(|i| {
                let c = i.counters;
                let (rx, tx) = match self.prev_net.get(&i.name) {
                    Some((r, t)) => (
                        c.rx_bytes.saturating_sub(*r) as f64 / dt,
                        c.tx_bytes.saturating_sub(*t) as f64 / dt,
                    ),
                    None => (0.0, 0.0),
                };
                self.prev_net.insert(i.name.clone(), (c.rx_bytes, c.tx_bytes));
                NetSnap {
                    iface: i,
                    rx_rate: rx,
                    tx_rate: tx,
                }
            })
            .collect();

        // Sensores
        let (temps, fans) = hardware::read_hwmon();
        s.cpu_temp = hardware::cpu_temp(&temps);
        s.temps = temps;
        s.fans = fans;
        s.throttle = sysfs::read_throttle();
        let ft = *self.first_throttle.get_or_insert(s.throttle);
        s.throttle_since_start =
            s.throttle.core.saturating_sub(ft.core) + s.throttle.package.saturating_sub(ft.package);

        // GPU (nomes via lspci só na primeira vez)
        let need_names = self.gpu_names.is_empty();
        let gpus = hardware::read_gpus(need_names);
        s.gpus = gpus
            .into_iter()
            .map(|mut g| {
                if need_names {
                    self.gpu_names.insert(g.card.clone(), g.name.clone());
                } else if g.name.is_empty() {
                    g.name = self.gpu_names.get(&g.card).cloned().unwrap_or_default();
                }
                let busy = g.busy_pct.or_else(|| {
                    let rc6 = g.rc6_ms?;
                    let prev = self.prev_rc6.insert(g.card.clone(), (rc6, now));
                    let (p, pt) = prev?;
                    let wall = now.duration_since(pt).as_secs_f64() * 1000.0;
                    (wall > 0.0).then(|| (100.0 - rc6.saturating_sub(p) as f64 * 100.0 / wall).clamp(0.0, 100.0))
                });
                GpuSnap { gpu: g, busy }
            })
            .collect();
        s.batteries = hardware::read_batteries();
        s.on_ac = hardware::on_ac_power();
        s.sysctl = procfs::read_vm_sysctls();

        // Processos (mais caro: a cada `procs_every`)
        let due = self
            .last_procs
            .map(|l| now.duration_since(l) >= self.procs_every)
            .unwrap_or(true);
        if due {
            let pdt = self
                .last_procs
                .map(|l| now.duration_since(l).as_secs_f64())
                .unwrap_or(0.0);
            self.last_procs = Some(now);
            self.scan_processes(&mut s, pdt, first);
        }

        // Logs (a cada 30 s)
        if self
            .last_logs
            .map(|l| now.duration_since(l).as_secs() >= 30)
            .unwrap_or(true)
        {
            self.last_logs = Some(now);
            s.logs = LOG_FILES
                .iter()
                .filter_map(|p| {
                    let path = std::path::Path::new(p);
                    let size = if path.is_dir() {
                        crate::caches::dir_size(path)
                    } else {
                        std::fs::metadata(path).ok()?.len()
                    };
                    if size == 0 {
                        return None;
                    }
                    let growth = match self.prev_logs.insert(p.to_string(), (size, now)) {
                        Some((ps, pt)) => {
                            size.saturating_sub(ps) as f64 / now.duration_since(pt).as_secs_f64().max(1.0)
                        }
                        None => 0.0,
                    };
                    Some(LogFile {
                        path: p.to_string(),
                        size,
                        growth,
                    })
                })
                .collect();
        }

        s.session_secs = now.duration_since(self.started).as_secs();
        self.history.push_back(HistPoint {
            cpu: s.cpu_total,
            mem_used: s.mem.used(),
            swap_used: s.mem.swap_used(),
            swap_in: s.swap_in_rate,
            swap_out: s.swap_out_rate,
            disk_write: s.disks.iter().map(|d| d.write_rate).sum(),
            cpu_temp: s.cpu_temp,
            gpu: s.gpus.iter().filter_map(|g| g.busy).reduce(f64::max),
            net_rx: s.net_physical().map(|n| n.rx_rate).sum(),
            net_tx: s.net_physical().map(|n| n.tx_rate).sum(),
        });
        while self.history.len() > self.history_len {
            self.history.pop_front();
        }
        self.last_snapshot = s;
        &self.last_snapshot
    }

    fn scan_processes(&mut self, s: &mut Snapshot, dt: f64, first: bool) {
        let list: Vec<procs::Process> = procs::list_pids().into_iter().filter_map(procs::read_process).collect();
        let mut groups = procs::group_processes(&list);
        let mut next = HashMap::with_capacity(list.len());
        let mut attributed_write = 0.0;
        for p in &list {
            let written = p.io.map(|i| i.written()).unwrap_or(0);
            let prev = self
                .prev_procs
                .get(&p.pid)
                .filter(|pp| pp.start == p.start_ticks)
                .copied();
            let (dw, dcpu) = match prev {
                Some(pp) => (written.saturating_sub(pp.written), p.cpu_ticks.saturating_sub(pp.cpu)),
                // Processo novo depois da primeira varredura: tudo que gravou é desta sessão.
                None if !first && !self.prev_procs.is_empty() => (written, 0),
                None => (0, 0),
            };
            next.insert(
                p.pid,
                PrevProc {
                    start: p.start_ticks,
                    written,
                    cpu: p.cpu_ticks,
                },
            );
            *self.session_written.entry(p.group.clone()).or_default() += dw;
            if let Some(g) = groups.get_mut(&p.group) {
                if dt > 0.0 {
                    let cpu = dcpu as f64 * 100.0 / (dt * self.ticks as f64);
                    if let Some(m) = g.members.iter_mut().find(|m| m.pid == p.pid) {
                        m.cpu = cpu;
                    }
                    g.cpu += cpu;
                    g.write_rate += dw as f64 / dt;
                    attributed_write += dw as f64 / dt;
                }
            }
        }
        self.prev_procs = next;
        for (k, total) in &self.session_written {
            if let Some(g) = groups.get_mut(k) {
                g.written_session = *total;
            }
        }
        // Mantém no relatório quem gravou nesta sessão mesmo que já tenha fechado.
        for (k, total) in &self.session_written {
            if *total > 0 && !groups.contains_key(k) {
                groups.insert(
                    k.clone(),
                    AppGroup {
                        key: k.clone(),
                        top_name: k.clone(),
                        written_session: *total,
                        ..Default::default()
                    },
                );
            }
        }
        let mut apps: Vec<AppGroup> = groups.into_values().collect();
        apps.sort_by_key(|a| std::cmp::Reverse(a.rss_anon + a.swap));
        s.process_count = list.len();
        let disk_write: f64 = s.disks.iter().map(|d| d.write_rate).sum();
        s.unattributed_write_rate = (disk_write - attributed_write).max(0.0);
        s.apps = apps;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_live_system() {
        // Smoke test no sistema real (roda em CI também).
        let mut c = Collector::new();
        c.procs_every = std::time::Duration::from_millis(0);
        c.sample();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let s = c.sample();
        assert!(s.mem.total > 0);
        assert!(!s.cpu_cores.is_empty());
        assert!(s.process_count > 0);
        assert!(s.apps.iter().any(|a| a.count > 0));
        assert_eq!(c.history.len(), 2);
    }
}
