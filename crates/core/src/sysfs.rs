//! Parsers e leitores de `/sys`: zram, discos, frequência e throttling.

use crate::util::{read_opt, read_trim, read_u64};
use serde::{Deserialize, Serialize};
use std::path::Path;

// ---------------------------------------------------------------- zram

/// `/sys/block/zramN/mm_stat`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct ZramMmStat {
    /// Bytes que os processos acham que estão no swap (antes de comprimir).
    pub orig_data_size: u64,
    /// Bytes depois de comprimir.
    pub compr_data_size: u64,
    /// RAM realmente usada pela zram (inclui fragmentação e metadados).
    pub mem_used_total: u64,
    pub mem_limit: u64,
    pub mem_used_max: u64,
    pub same_pages: u64,
    pub pages_compacted: u64,
    pub huge_pages: u64,
}

impl ZramMmStat {
    /// Taxa de compressão real: dados originais ÷ RAM gasta.
    pub fn ratio(&self) -> Option<f64> {
        (self.mem_used_total > 0).then(|| self.orig_data_size as f64 / self.mem_used_total as f64)
    }
}

pub fn parse_zram_mm_stat(s: &str) -> Option<ZramMmStat> {
    let v: Vec<u64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() < 3 {
        return None;
    }
    let g = |i: usize| v.get(i).copied().unwrap_or(0);
    Some(ZramMmStat {
        orig_data_size: g(0),
        compr_data_size: g(1),
        mem_used_total: g(2),
        mem_limit: g(3),
        mem_used_max: g(4),
        same_pages: g(5),
        pages_compacted: g(6),
        huge_pages: g(7),
    })
}

/// `"lzo-rle lzo lz4 [zstd] 842"` → (selecionado, disponíveis).
pub fn parse_comp_algorithm(s: &str) -> (Option<String>, Vec<String>) {
    let mut sel = None;
    let mut all = Vec::new();
    for tok in s.split_whitespace() {
        if let Some(t) = tok.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
            sel = Some(t.to_string());
            all.push(t.to_string());
        } else {
            all.push(tok.to_string());
        }
    }
    (sel, all)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ZramDevice {
    pub name: String,
    pub disksize: u64,
    pub algorithm: Option<String>,
    pub algorithms: Vec<String>,
    pub mm: ZramMmStat,
}

pub fn read_zram_devices() -> Vec<ZramDevice> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/block") else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("zram") {
            continue;
        }
        let base = e.path();
        let disksize = read_u64(base.join("disksize")).unwrap_or(0);
        if disksize == 0 {
            continue;
        }
        let (algorithm, algorithms) = read_opt(base.join("comp_algorithm"))
            .map(|s| parse_comp_algorithm(&s))
            .unwrap_or_default();
        let mm = read_opt(base.join("mm_stat"))
            .and_then(|s| parse_zram_mm_stat(&s))
            .unwrap_or_default();
        out.push(ZramDevice {
            name,
            disksize,
            algorithm,
            algorithms,
            mm,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Algoritmos que o kernel oferece para zram (lidos de zram0 se existir).
pub fn zram_algorithms_available() -> Vec<String> {
    read_opt("/sys/block/zram0/comp_algorithm")
        .map(|s| parse_comp_algorithm(&s).1)
        .unwrap_or_default()
}

// ---------------------------------------------------------------- block devices

/// Contadores de `/sys/block/X/stat` (setores de 512 bytes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BlockStat {
    pub read_bytes: u64,
    pub write_bytes: u64,
    pub discard_bytes: u64,
    pub io_ms: u64,
}

pub fn parse_block_stat(s: &str) -> Option<BlockStat> {
    let v: Vec<u64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() < 11 {
        return None;
    }
    Some(BlockStat {
        read_bytes: v[2] * 512,
        write_bytes: v[6] * 512,
        discard_bytes: v.get(13).copied().unwrap_or(0) * 512,
        io_ms: v[9],
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Disk {
    pub name: String,
    pub model: String,
    pub rotational: bool,
    pub size: u64,
    pub stat: BlockStat,
}

/// Discos físicos (ignora loop, ram, zram, dm, partições).
pub fn read_disks() -> Vec<Disk> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/block") else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if ["loop", "ram", "zram", "dm-", "sr", "md"]
            .iter()
            .any(|p| name.starts_with(p))
        {
            continue;
        }
        let base = e.path();
        let Some(stat) = read_opt(base.join("stat")).and_then(|s| parse_block_stat(&s)) else {
            continue;
        };
        out.push(Disk {
            model: read_trim(base.join("device/model")).unwrap_or_default(),
            rotational: read_u64(base.join("queue/rotational")) == Some(1),
            size: read_u64(base.join("size")).unwrap_or(0) * 512,
            name,
            stat,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Espaço livre/total de um ponto de montagem.
pub fn fs_space(path: impl AsRef<Path>) -> Option<(u64, u64)> {
    use std::ffi::CString;
    let c = CString::new(path.as_ref().as_os_str().as_encoded_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` é um C string válido e `st` é memória nossa.
    let r = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if r != 0 {
        return None;
    }
    let bs = st.f_frsize as u64;
    Some((st.f_bavail as u64 * bs, st.f_blocks as u64 * bs))
}

// ---------------------------------------------------------------- CPU freq / throttle

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Throttle {
    pub core: u64,
    pub package: u64,
}

/// Soma dos contadores de throttling térmico de todas as CPUs.
pub fn read_throttle() -> Throttle {
    let mut t = Throttle::default();
    let mut pkg_max = 0;
    for i in 0..crate::collector::num_cpus() {
        let base = format!("/sys/devices/system/cpu/cpu{i}/thermal_throttle");
        t.core += read_u64(format!("{base}/core_throttle_count")).unwrap_or(0);
        // O contador de pacote é o mesmo em todos os núcleos do pacote.
        pkg_max = pkg_max.max(read_u64(format!("{base}/package_throttle_count")).unwrap_or(0));
    }
    t.package = pkg_max;
    t
}

/// Frequência atual (MHz) de cada núcleo.
pub fn read_cpu_freqs() -> Vec<u64> {
    (0..crate::collector::num_cpus())
        .map(|i| read_u64(format!("/sys/devices/system/cpu/cpu{i}/cpufreq/scaling_cur_freq")).unwrap_or(0) / 1000)
        .collect()
}

pub fn read_cpu_max_freq() -> u64 {
    read_u64("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").unwrap_or(0) / 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mm_stat() {
        let m = parse_zram_mm_stat(
            "3989139456 952528129 1028476928        0 1035935744     4183        0     4878     5416",
        )
        .unwrap();
        assert_eq!(m.orig_data_size, 3989139456);
        assert_eq!(m.mem_used_total, 1028476928);
        let r = m.ratio().unwrap();
        assert!(r > 3.8 && r < 3.9, "{r}");
        assert!(parse_zram_mm_stat("1 2").is_none());
    }

    #[test]
    fn comp_algo() {
        let (sel, all) = parse_comp_algorithm("lzo-rle lzo lz4 lz4hc [zstd] deflate 842 \n");
        assert_eq!(sel.as_deref(), Some("zstd"));
        assert_eq!(all.len(), 7);
    }

    #[test]
    fn block_stat() {
        let b = parse_block_stat(" 112675435 21941337 10552792962 1111414131  6176025 11350584 364757554 223846783        0 12175673 1335731494   185120        0 46875072    53570   525737   417008").unwrap();
        assert_eq!(b.write_bytes, 364757554 * 512);
        assert_eq!(b.read_bytes, 10552792962 * 512);
        assert_eq!(b.discard_bytes, 46875072 * 512);
    }
}
