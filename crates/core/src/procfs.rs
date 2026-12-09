//! Parsers de arquivos globais de `/proc`.

use crate::util::{parse_kv_kb, read_opt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------- meminfo

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MemInfo {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub buffers: u64,
    pub cached: u64,
    pub shmem: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    pub swap_cached: u64,
    pub dirty: u64,
}

impl MemInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
    pub fn swap_used(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_free)
    }
}

pub fn parse_meminfo(s: &str) -> MemInfo {
    let mut m = MemInfo::default();
    for line in s.lines() {
        if let Some((k, v)) = parse_kv_kb(line) {
            match k {
                "MemTotal" => m.total = v,
                "MemFree" => m.free = v,
                "MemAvailable" => m.available = v,
                "Buffers" => m.buffers = v,
                "Cached" => m.cached = v,
                "Shmem" => m.shmem = v,
                "SwapTotal" => m.swap_total = v,
                "SwapFree" => m.swap_free = v,
                "SwapCached" => m.swap_cached = v,
                "Dirty" => m.dirty = v,
                _ => {}
            }
        }
    }
    m
}

pub fn read_meminfo() -> MemInfo {
    read_opt("/proc/meminfo").map(|s| parse_meminfo(&s)).unwrap_or_default()
}

// ---------------------------------------------------------------- stat (CPU)

/// Contadores de tempo de CPU (em jiffies) de uma linha `cpuN` do `/proc/stat`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CpuTimes {
    pub busy: u64,
    pub total: u64,
    pub iowait: u64,
}

/// Devolve (total agregado, por núcleo).
pub fn parse_stat_cpus(s: &str) -> (CpuTimes, Vec<CpuTimes>) {
    let mut total = CpuTimes::default();
    let mut cores = Vec::new();
    for line in s.lines() {
        let mut it = line.split_whitespace();
        let Some(label) = it.next() else { continue };
        if !label.starts_with("cpu") {
            continue;
        }
        let v: Vec<u64> = it.filter_map(|x| x.parse().ok()).collect();
        if v.len() < 4 {
            continue;
        }
        // user nice system idle iowait irq softirq steal guest guest_nice
        // guest/guest_nice já estão contados em user/nice.
        let get = |i: usize| v.get(i).copied().unwrap_or(0);
        let idle = get(3) + get(4);
        let all: u64 = (0..8).map(get).sum();
        let t = CpuTimes {
            busy: all.saturating_sub(idle),
            total: all,
            iowait: get(4),
        };
        if label == "cpu" {
            total = t;
        } else {
            cores.push(t);
        }
    }
    (total, cores)
}

/// Uso (0..=100) entre duas leituras.
pub fn cpu_usage(prev: CpuTimes, cur: CpuTimes) -> f64 {
    let dt = cur.total.saturating_sub(prev.total);
    if dt == 0 {
        return 0.0;
    }
    cur.busy.saturating_sub(prev.busy) as f64 * 100.0 / dt as f64
}

/// Segundos desde o boot (`/proc/uptime`).
pub fn read_uptime() -> f64 {
    read_opt("/proc/uptime")
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .unwrap_or(0.0)
}

/// `(load1, load5, load15)`.
pub fn read_loadavg() -> (f64, f64, f64) {
    let s = read_opt("/proc/loadavg").unwrap_or_default();
    let v: Vec<f64> = s.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
    (
        v.first().copied().unwrap_or(0.0),
        v.get(1).copied().unwrap_or(0.0),
        v.get(2).copied().unwrap_or(0.0),
    )
}

// ---------------------------------------------------------------- swaps

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SwapKind {
    Zram,
    File,
    Partition,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SwapDev {
    pub name: String,
    pub kind: SwapKind,
    pub size: u64,
    pub used: u64,
    pub priority: i32,
}

pub fn parse_swaps(s: &str) -> Vec<SwapDev> {
    s.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 5 {
                return None;
            }
            // Nomes com espaço viram "\040" no /proc/swaps.
            let name = f[0].replace("\\040", " ");
            let kind = if name.starts_with("/dev/zram") {
                SwapKind::Zram
            } else if f[1] == "file" {
                SwapKind::File
            } else {
                SwapKind::Partition
            };
            Some(SwapDev {
                name,
                kind,
                size: f[2].parse::<u64>().ok()? * 1024,
                used: f[3].parse::<u64>().ok()? * 1024,
                priority: f[4].parse().ok()?,
            })
        })
        .collect()
}

pub fn read_swaps() -> Vec<SwapDev> {
    read_opt("/proc/swaps").map(|s| parse_swaps(&s)).unwrap_or_default()
}

// ---------------------------------------------------------------- vmstat

pub fn parse_vmstat(s: &str) -> HashMap<String, u64> {
    s.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(' ')?;
            Some((k.to_string(), v.trim().parse().ok()?))
        })
        .collect()
}

/// Contadores relevantes de swap (em páginas).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SwapActivity {
    pub pswpin: u64,
    pub pswpout: u64,
    pub pgmajfault: u64,
}

pub fn read_swap_activity() -> SwapActivity {
    let m = read_opt("/proc/vmstat").map(|s| parse_vmstat(&s)).unwrap_or_default();
    SwapActivity {
        pswpin: m.get("pswpin").copied().unwrap_or(0),
        pswpout: m.get("pswpout").copied().unwrap_or(0),
        pgmajfault: m.get("pgmajfault").copied().unwrap_or(0),
    }
}

/// Lê os parâmetros de VM que o folego sabe ajustar.
pub fn read_vm_sysctls() -> Vec<(String, Option<i64>)> {
    crate::tuning::SYSCTL_KEYS
        .iter()
        .map(|k| {
            let path = format!("/proc/sys/{}", k.replace('.', "/"));
            (k.to_string(), crate::util::read_i64(path))
        })
        .collect()
}

pub fn page_size() -> u64 {
    // SAFETY: sysconf é thread-safe e não tem pré-condições.
    let v = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if v > 0 {
        v as u64
    } else {
        4096
    }
}

pub fn clock_ticks() -> u64 {
    // SAFETY: idem.
    let v = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if v > 0 {
        v as u64
    } else {
        100
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo() {
        let s =
            "MemTotal:       1000 kB\nMemFree: 100 kB\nMemAvailable:  400 kB\nSwapTotal: 2000 kB\nSwapFree: 500 kB\n";
        let m = parse_meminfo(s);
        assert_eq!(m.total, 1000 * 1024);
        assert_eq!(m.used(), 600 * 1024);
        assert_eq!(m.swap_used(), 1500 * 1024);
    }

    #[test]
    fn stat_cpus() {
        let s = "cpu  10 0 10 70 10 0 0 0 0 0\ncpu0 5 0 5 35 5 0 0 0 0 0\ncpu1 5 0 5 35 5 0 0 0 0 0\nintr 1\n";
        let (t, cores) = parse_stat_cpus(s);
        assert_eq!(cores.len(), 2);
        assert_eq!(t.total, 100);
        assert_eq!(t.busy, 20);
        let next = CpuTimes {
            busy: 70,
            total: 200,
            iowait: 10,
        };
        assert!((cpu_usage(t, next) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn swaps() {
        let s = "Filename\t\t\t\tType\t\tSize\t\tUsed\t\tPriority\n/swapfile                               file\t\t8388604\t\t0\t\t10\n/dev/zram0                              partition\t8388604\t\t3640408\t\t100\n/dev/nvme0n1p3 partition 1024 0 -2\n";
        let v = parse_swaps(s);
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].kind, SwapKind::File);
        assert_eq!(v[1].kind, SwapKind::Zram);
        assert_eq!(v[1].used, 3640408 * 1024);
        assert_eq!(v[1].priority, 100);
        assert_eq!(v[2].kind, SwapKind::Partition);
        assert_eq!(v[2].priority, -2);
    }

    #[test]
    fn vmstat() {
        let m = parse_vmstat("pswpin 12\npswpout 34\n");
        assert_eq!(m["pswpout"], 34);
    }
}
