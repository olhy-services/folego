//! Modelos de ajuste (zram, swapfile, sysctl), presets e edição dos arquivos
//! de configuração. Usado pela GUI (para montar o pedido) e pelo helper (para
//! validar e aplicar). Tudo aqui é puro e testável.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SYSCTL_KEYS: &[&str] = &[
    "vm.swappiness",
    "vm.page-cluster",
    "vm.watermark_boost_factor",
    "vm.vfs_cache_pressure",
];

/// Faixa aceita para cada chave de sysctl.
pub fn sysctl_range(key: &str) -> Option<(i64, i64)> {
    match key {
        "vm.swappiness" => Some((0, 200)),
        "vm.page-cluster" => Some((0, 3)),
        "vm.watermark_boost_factor" => Some((0, 15000)),
        "vm.vfs_cache_pressure" => Some((1, 500)),
        _ => None,
    }
}

pub const ZRAM_ALGOS: &[&str] = &["zstd", "lz4", "lz4hc", "lzo-rle", "lzo", "842", "deflate"];

/// Arquivo de sysctl que o folego grava. Começa com "zz" para ser lido por
/// último pelo systemd-sysctl e vencer `99-*.conf` e o `/etc/sysctl.conf`.
pub const SYSCTL_FILE: &str = "/etc/sysctl.d/zz-folego.conf";
pub const ZRAMSWAP_FILE: &str = "/etc/default/zramswap";
pub const ZRAM_GENERATOR_FILE: &str = "/etc/systemd/zram-generator.conf";
pub const FSTAB: &str = "/etc/fstab";
pub const DEFAULT_SWAPFILE: &str = "/swapfile";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZramConfig {
    pub size_mib: u64,
    pub algo: String,
    pub priority: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwapfileConfig {
    /// 0 desativa e remove o swapfile.
    pub size_mib: u64,
    pub priority: i32,
}

/// Pedido que a GUI manda ao helper. Campos ausentes não são tocados.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ApplyRequest {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub zram: Option<ZramConfig>,
    #[serde(default)]
    pub swapfile: Option<SwapfileConfig>,
    #[serde(default)]
    pub sysctl: BTreeMap<String, i64>,
    /// `true` aplica agora (se for seguro); `false` só grava a configuração.
    #[serde(default)]
    pub live: bool,
}

pub fn validate(req: &ApplyRequest, ram_bytes: u64, algos_available: &[String]) -> Result<(), String> {
    let ram_mib = ram_bytes / (1024 * 1024);
    if req.label.len() > 80 || req.label.chars().any(|c| c.is_control()) {
        return Err("rótulo inválido".into());
    }
    if let Some(z) = &req.zram {
        if z.size_mib < 256 || z.size_mib > ram_mib.max(1024) * 2 {
            return Err(format!(
                "tamanho da zram fora da faixa (256 MiB a {} MiB)",
                ram_mib.max(1024) * 2
            ));
        }
        if !ZRAM_ALGOS.contains(&z.algo.as_str()) {
            return Err(format!("algoritmo desconhecido: {}", z.algo));
        }
        if !algos_available.is_empty() && !algos_available.iter().any(|a| a == &z.algo) {
            return Err(format!("o kernel não oferece o algoritmo {}", z.algo));
        }
        if !(-1..=32767).contains(&z.priority) {
            return Err("prioridade da zram fora da faixa (-1 a 32767)".into());
        }
    }
    if let Some(s) = &req.swapfile {
        if s.size_mib != 0 && !(256..=64 * 1024).contains(&s.size_mib) {
            return Err("tamanho do swapfile fora da faixa (256 MiB a 64 GiB, ou 0 para remover)".into());
        }
        if !(-1..=32767).contains(&s.priority) {
            return Err("prioridade do swapfile fora da faixa (-1 a 32767)".into());
        }
    }
    for (k, v) in &req.sysctl {
        let (lo, hi) = sysctl_range(k).ok_or_else(|| format!("sysctl não permitido: {k}"))?;
        if !(lo..=hi).contains(v) {
            return Err(format!("{k} fora da faixa ({lo} a {hi})"));
        }
    }
    if let (Some(z), Some(s)) = (&req.zram, &req.swapfile) {
        if s.size_mib > 0 && s.priority >= z.priority {
            return Err("a zram precisa ter prioridade maior que o swapfile (senão o SSD é usado primeiro)".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- presets

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// O ajuste feito à mão no notebook que originou o projeto.
    AiNotebook,
    /// Mais conservador: menos zram, swappiness moderado.
    Balanced,
}

impl Preset {
    pub const ALL: [Preset; 2] = [Preset::AiNotebook, Preset::Balanced];

    pub fn name(self) -> &'static str {
        match self {
            Preset::AiNotebook => "Notebook p/ IA",
            Preset::Balanced => "Equilibrado",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::AiNotebook => "zram zstd ≈70% da RAM (prioridade 100) + swapfile do mesmo tamanho como reserva (prioridade 10). swappiness 150, page-cluster 0, watermark_boost 0. Ideal para LLM local, agentes de código, Docker e muitas abas.",
            Preset::Balanced => "zram zstd ≈50% da RAM + swapfile de reserva; swappiness 100. Para quem usa menos memória.",
        }
    }

    pub fn request(self, ram_bytes: u64) -> ApplyRequest {
        let gib = 1024 * 1024 * 1024u64;
        let pct = match self {
            Preset::AiNotebook => 0.70,
            Preset::Balanced => 0.50,
        };
        // Arredonda para GiB inteiro (11,3 GiB × 0,7 → 8 GiB).
        let size_gib = ((ram_bytes as f64 * pct) / gib as f64).round().max(1.0) as u64;
        let mut sysctl = BTreeMap::new();
        match self {
            Preset::AiNotebook => {
                sysctl.insert("vm.swappiness".into(), 150);
                sysctl.insert("vm.page-cluster".into(), 0);
                sysctl.insert("vm.watermark_boost_factor".into(), 0);
            }
            Preset::Balanced => {
                sysctl.insert("vm.swappiness".into(), 100);
                sysctl.insert("vm.page-cluster".into(), 0);
                sysctl.insert("vm.watermark_boost_factor".into(), 0);
            }
        }
        ApplyRequest {
            label: format!("Preset {}", self.name()),
            zram: Some(ZramConfig {
                size_mib: size_gib * 1024,
                algo: "zstd".into(),
                priority: 100,
            }),
            swapfile: Some(SwapfileConfig {
                size_mib: size_gib * 1024,
                priority: 10,
            }),
            sysctl,
            live: true,
        }
    }
}

// ---------------------------------------------------------------- /etc/default/zramswap (zram-tools)

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZramswapFile {
    pub algo: Option<String>,
    pub size_mib: Option<u64>,
    pub percent: Option<u64>,
    pub priority: Option<i32>,
}

fn active_kv(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.starts_with('#') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    Some((k.trim(), v.trim().trim_matches('"').trim_matches('\'')))
}

pub fn parse_zramswap(s: &str) -> ZramswapFile {
    let mut f = ZramswapFile::default();
    for line in s.lines() {
        if let Some((k, v)) = active_kv(line) {
            match k {
                "ALGO" => f.algo = Some(v.to_string()),
                "SIZE" => f.size_mib = v.parse().ok(),
                "PERCENT" => f.percent = v.parse().ok(),
                "PRIORITY" => f.priority = v.parse().ok(),
                _ => {}
            }
        }
    }
    f
}

/// Grava ALGO/SIZE/PRIORITY preservando comentários. PERCENT ativo é
/// comentado porque no zram-tools ele tem precedência sobre SIZE.
pub fn render_zramswap(existing: &str, cfg: &ZramConfig) -> String {
    let wanted = [
        ("ALGO", cfg.algo.clone()),
        ("SIZE", cfg.size_mib.to_string()),
        ("PRIORITY", cfg.priority.to_string()),
    ];
    let mut done = [false; 3];
    let mut out = Vec::new();
    for line in existing.lines() {
        if let Some((k, _)) = active_kv(line) {
            if k == "PERCENT" {
                out.push(format!(
                    "#{line} # desativado pelo folego: PERCENT tem precedência sobre SIZE"
                ));
                continue;
            }
            if let Some(i) = wanted.iter().position(|(wk, _)| *wk == k) {
                if !done[i] {
                    out.push(format!("{}={}", wanted[i].0, wanted[i].1));
                    done[i] = true;
                }
                continue;
            }
        }
        out.push(line.to_string());
    }
    for (i, (k, v)) in wanted.iter().enumerate() {
        if !done[i] {
            out.push(format!("{k}={v}"));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

// ---------------------------------------------------------------- zram-generator

pub fn render_zram_generator(cfg: &ZramConfig) -> String {
    format!(
        "# Gerado pelo folego. Backup do original em /var/lib/folego/backups.\n[zram0]\nzram-size = {}\ncompression-algorithm = {}\nswap-priority = {}\n",
        cfg.size_mib, cfg.algo, cfg.priority
    )
}

// ---------------------------------------------------------------- fstab

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FstabSwap {
    pub spec: String,
    pub options: String,
    pub priority: Option<i32>,
}

pub fn fstab_swaps(s: &str) -> Vec<FstabSwap> {
    s.lines()
        .filter_map(|l| {
            let t = l.trim();
            if t.starts_with('#') {
                return None;
            }
            let f: Vec<&str> = t.split_whitespace().collect();
            if f.len() < 4 || f[2] != "swap" {
                return None;
            }
            let priority = f[3].split(',').find_map(|o| o.strip_prefix("pri=")?.parse().ok());
            Some(FstabSwap {
                spec: f[0].into(),
                options: f[3].into(),
                priority,
            })
        })
        .collect()
}

/// Atualiza (ou cria, ou remove) a linha do swapfile `path` com `pri=N`.
pub fn render_fstab_swapfile(existing: &str, path: &str, priority: i32, present: bool) -> String {
    let mut found = false;
    let mut out = Vec::new();
    for line in existing.lines() {
        let t = line.trim();
        let f: Vec<&str> = t.split_whitespace().collect();
        let is_target = !t.starts_with('#') && f.len() >= 4 && f[0] == path && f[2] == "swap";
        if !is_target {
            out.push(line.to_string());
            continue;
        }
        found = true;
        if !present {
            continue;
        }
        let mut opts: Vec<String> = f[3]
            .split(',')
            .filter(|o| !o.starts_with("pri="))
            .map(String::from)
            .collect();
        if opts.len() > 1 {
            opts.retain(|o| o != "defaults");
        }
        opts.push(format!("pri={priority}"));
        let rest = if f.len() > 4 { f[4..].join(" ") } else { "0 0".into() };
        out.push(format!("{} {} swap {} {}", f[0], f[1], opts.join(","), rest));
    }
    if present && !found {
        out.push(format!("{path} none swap sw,pri={priority} 0 0"));
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

// ---------------------------------------------------------------- sysctl.d

pub fn render_sysctl_conf(values: &BTreeMap<String, i64>) -> String {
    let mut s = String::from(
        "# Gerado pelo folego. Reverta pelo app ou apague este arquivo.\n# Este arquivo começa com \"zz\" para ser aplicado depois dos outros.\n",
    );
    for (k, v) in values {
        s.push_str(&format!("{k} = {v}\n"));
    }
    s
}

pub fn parse_sysctl_conf(s: &str) -> BTreeMap<String, i64> {
    s.lines()
        .filter_map(|l| {
            let t = l.trim();
            if t.starts_with('#') || t.starts_with(';') {
                return None;
            }
            let (k, v) = t.split_once('=')?;
            let k = k.trim().trim_start_matches('-').replace('/', ".");
            Some((k, v.trim().parse().ok()?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn preset_sizes_match_manual_tuning() {
        // 11,3 GiB de RAM (o notebook do projeto) → 8 GiB de zram e de swapfile.
        let r = Preset::AiNotebook.request(11_893_456 * 1024);
        assert_eq!(r.zram.as_ref().unwrap().size_mib, 8192);
        assert_eq!(r.swapfile.as_ref().unwrap().size_mib, 8192);
        assert_eq!(r.sysctl["vm.swappiness"], 150);
        assert!(validate(&r, 11_893_456 * 1024, &["zstd".into()]).is_ok());
        let b = Preset::Balanced.request(16 * GIB);
        assert_eq!(b.zram.unwrap().size_mib, 8192);
    }

    #[test]
    fn validation() {
        let ram = 8 * GIB;
        let mut r = ApplyRequest::default();
        r.sysctl.insert("vm.swappiness".into(), 201);
        assert!(validate(&r, ram, &[]).is_err());
        r.sysctl.clear();
        r.sysctl.insert("kernel.panic".into(), 1);
        assert!(validate(&r, ram, &[]).is_err());
        r.sysctl.clear();
        r.zram = Some(ZramConfig {
            size_mib: 4096,
            algo: "zstd".into(),
            priority: 100,
        });
        assert!(validate(&r, ram, &["lz4".into()]).is_err(), "algoritmo indisponível");
        assert!(validate(&r, ram, &["zstd".into()]).is_ok());
        r.zram.as_mut().unwrap().algo = "rm -rf".into();
        assert!(validate(&r, ram, &[]).is_err());
        r.zram.as_mut().unwrap().algo = "zstd".into();
        r.swapfile = Some(SwapfileConfig {
            size_mib: 4096,
            priority: 100,
        });
        assert!(
            validate(&r, ram, &[]).is_err(),
            "swapfile não pode ter prioridade >= zram"
        );
        r.label = "a\nb".into();
        assert!(validate(&r, ram, &[]).is_err());
    }

    #[test]
    fn zramswap_roundtrip() {
        let original =
            "# Compression algorithm selection\n#ALGO=lz4\n\n# Percent\nPERCENT=50\n\n#SIZE=256\n\n#PRIORITY=100\n";
        let cfg = ZramConfig {
            size_mib: 8192,
            algo: "zstd".into(),
            priority: 100,
        };
        let out = render_zramswap(original, &cfg);
        let p = parse_zramswap(&out);
        assert_eq!(p.algo.as_deref(), Some("zstd"));
        assert_eq!(p.size_mib, Some(8192));
        assert_eq!(p.priority, Some(100));
        assert_eq!(p.percent, None, "PERCENT precisa ser comentado");
        assert!(out.contains("# Compression algorithm selection"));
        // Idempotente.
        assert_eq!(render_zramswap(&out, &cfg), out);
    }

    #[test]
    fn zramswap_real_fixture() {
        let s = include_str!("../tests/fixtures/zramswap");
        let p = parse_zramswap(s);
        assert_eq!(p.algo.as_deref(), Some("zstd"));
        assert_eq!(p.size_mib, Some(8192));
        assert_eq!(p.priority, Some(100));
    }

    #[test]
    fn fstab() {
        let f = "UUID=abc / ext4 errors=remount-ro 0 1\n/swapfile none swap sw 0 0\n# /old none swap sw 0 0\n";
        let out = render_fstab_swapfile(f, "/swapfile", 10, true);
        assert!(out.contains("/swapfile none swap sw,pri=10 0 0"), "{out}");
        assert_eq!(fstab_swaps(&out)[0].priority, Some(10));
        assert!(out.contains("# /old none swap sw 0 0"));
        let again = render_fstab_swapfile(&out, "/swapfile", 20, true);
        assert!(again.contains("sw,pri=20 0 0"), "{again}");
        let removed = render_fstab_swapfile(&out, "/swapfile", 0, false);
        assert!(!removed.contains("/swapfile none"));
        let added = render_fstab_swapfile("UUID=abc / ext4 defaults 0 1\n", "/swapfile", 10, true);
        assert!(added.ends_with("/swapfile none swap sw,pri=10 0 0\n"));
    }

    #[test]
    fn sysctl_conf() {
        let mut m = BTreeMap::new();
        m.insert("vm.swappiness".to_string(), 150);
        m.insert("vm.page-cluster".to_string(), 0);
        let s = render_sysctl_conf(&m);
        assert_eq!(parse_sysctl_conf(&s), m);
        let other = parse_sysctl_conf("vm/swappiness=60\n-vm.page-cluster = 3\n# x=1\n");
        assert_eq!(other["vm.swappiness"], 60);
        assert_eq!(other["vm.page-cluster"], 3);
    }
}
