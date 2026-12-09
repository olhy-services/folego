//! Mudanças ao vivo em zram, swapfile e sysctl, com checagem de segurança
//! antes de qualquer `swapoff` (para não causar OOM).

use crate::Root;
use folego_core::procfs::{self, SwapKind};
use folego_core::tuning::{self, SwapfileConfig, ZramConfig};
use std::path::Path;
use std::process::Command;

const MIB: u64 = 1024 * 1024;
/// Folga mínima de memória que deve sobrar depois de um swapoff.
const SAFETY_MARGIN: u64 = 768 * MIB;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZramBackend {
    /// Debian/Ubuntu: pacote `zram-tools`, `/etc/default/zramswap`.
    ZramTools,
    /// Fedora/Arch/Pop: `systemd-zram-generator`.
    Generator,
    None,
}

impl ZramBackend {
    pub fn detect(root: &Root) -> Self {
        let exists = |p: &str| root.p(p).exists();
        if exists(tuning::ZRAMSWAP_FILE)
            || exists("/usr/lib/systemd/system/zramswap.service")
            || exists("/lib/systemd/system/zramswap.service")
        {
            ZramBackend::ZramTools
        } else if exists("/usr/lib/systemd/system-generators/zram-generator")
            || exists("/lib/systemd/system-generators/zram-generator")
        {
            ZramBackend::Generator
        } else {
            ZramBackend::None
        }
    }

    pub fn config_file(self) -> &'static str {
        match self {
            ZramBackend::ZramTools => tuning::ZRAMSWAP_FILE,
            ZramBackend::Generator | ZramBackend::None => tuning::ZRAM_GENERATOR_FILE,
        }
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} {} falhou: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

pub fn read_sysctl(key: &str) -> Option<i64> {
    folego_core::util::read_i64(format!("/proc/sys/{}", key.replace('.', "/")))
}

pub fn write_sysctl(key: &str, v: i64) -> Result<(), String> {
    // Só chaves da allowlist chegam aqui (validadas antes ou vindas do backup).
    if tuning::sysctl_range(key).is_none() {
        return Err(format!("sysctl não permitido: {key}"));
    }
    let path = format!("/proc/sys/{}", key.replace('.', "/"));
    std::fs::write(&path, v.to_string()).map_err(|e| format!("{path}: {e}"))
}

/// O swapfile gerenciado: o primeiro swap em arquivo do fstab, ou `/swapfile`.
pub fn swapfile_path(root: &Root) -> String {
    let fstab = std::fs::read_to_string(root.p(tuning::FSTAB)).unwrap_or_default();
    tuning::fstab_swaps(&fstab)
        .into_iter()
        .map(|s| s.spec)
        .find(|spec| spec.starts_with('/') && !spec.starts_with("/dev/"))
        .unwrap_or_else(|| tuning::DEFAULT_SWAPFILE.to_string())
}

pub fn current_zram() -> Option<ZramConfig> {
    let dev = folego_core::sysfs::read_zram_devices().into_iter().next()?;
    let prio = procfs::read_swaps()
        .into_iter()
        .find(|s| s.name == format!("/dev/{}", dev.name))
        .map(|s| s.priority)
        .unwrap_or(100);
    Some(ZramConfig {
        size_mib: dev.disksize / MIB,
        algo: dev.algorithm.unwrap_or_else(|| "lzo-rle".into()),
        priority: prio,
    })
}

pub fn current_swapfile(path: &str) -> Option<SwapfileConfig> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let active = procfs::read_swaps().into_iter().find(|s| s.name == path);
    let fstab = std::fs::read_to_string(tuning::FSTAB).unwrap_or_default();
    let fstab_prio = tuning::fstab_swaps(&fstab)
        .into_iter()
        .find(|s| s.spec == path)
        .and_then(|s| s.priority);
    Some(SwapfileConfig {
        size_mib: meta.len() / MIB,
        priority: active.map(|a| a.priority).or(fstab_prio).unwrap_or(-2),
    })
}

/// Memória que pode receber as páginas de um dispositivo que vai sair.
fn room_without(dev_name: &str) -> u64 {
    let mem = procfs::read_meminfo();
    let other_swap_free: u64 = procfs::read_swaps()
        .iter()
        .filter(|s| s.name != dev_name)
        .map(|s| s.size.saturating_sub(s.used))
        .sum();
    mem.available + other_swap_free
}

fn zram_service_restart(backend: ZramBackend) -> Result<(), String> {
    match backend {
        ZramBackend::ZramTools => run("systemctl", &["restart", "zramswap.service"]),
        ZramBackend::Generator => {
            run("systemctl", &["daemon-reload"])?;
            run("systemctl", &["restart", "systemd-zram-setup@zram0.service"])
        }
        ZramBackend::None => Err("sem gerenciador de zram".into()),
    }
}

/// Leva a zram ao estado pedido. A configuração já foi gravada em disco.
pub fn converge_zram(backend: ZramBackend, want: &ZramConfig) -> Result<String, String> {
    if let Some(cur) = current_zram() {
        if &cur == want {
            return Ok("zram já estava assim".into());
        }
        // Reiniciar a zram descomprime tudo que está nela: precisa caber.
        let used = folego_core::sysfs::read_zram_devices()
            .first()
            .map(|d| d.mm.orig_data_size)
            .unwrap_or(0);
        let room = room_without("/dev/zram0");
        if used + SAFETY_MARGIN > room {
            return Ok(format!(
                "zram NÃO reiniciada agora: ela guarda {} MiB e só há {} MiB livres para recebê-los. A nova configuração vale no próximo boot",
                used / MIB,
                room / MIB
            ));
        }
    }
    zram_service_restart(backend)?;
    match current_zram() {
        Some(now) if now.size_mib == want.size_mib && now.algo == want.algo => Ok(format!(
            "zram: {} MiB, {}, prioridade {}",
            now.size_mib, now.algo, now.priority
        )),
        Some(now) => Ok(format!(
            "zram reiniciada, mas o kernel reporta {} MiB/{} (o gerenciador pode arredondar)",
            now.size_mib, now.algo
        )),
        None => Err("a zram não voltou depois de reiniciar o serviço".into()),
    }
}

fn is_active(path: &str) -> bool {
    procfs::read_swaps()
        .iter()
        .any(|s| s.name == path && s.kind != SwapKind::Zram)
}

fn swapoff_safely(path: &str) -> Result<(), String> {
    if !is_active(path) {
        return Ok(());
    }
    let used = procfs::read_swaps()
        .into_iter()
        .find(|s| s.name == path)
        .map(|s| s.used)
        .unwrap_or(0);
    let room = room_without(path);
    if used + SAFETY_MARGIN > room {
        return Err(format!(
            "não é seguro desligar {path} agora: ele guarda {} MiB e só há {} MiB livres. Feche alguns apps e tente de novo",
            used / MIB,
            room / MIB
        ));
    }
    run("swapoff", &[path])
}

const BTRFS_SUPER_MAGIC: i64 = 0x9123_683E;

fn is_btrfs(dir: &Path) -> bool {
    use std::ffi::CString;
    let Ok(c) = CString::new(dir.as_os_str().as_encoded_bytes()) else {
        return false;
    };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: ponteiros válidos durante a chamada.
    unsafe { libc::statfs(c.as_ptr(), &mut st) == 0 && st.f_type as i64 == BTRFS_SUPER_MAGIC }
}

fn create_swapfile(path: &str, size_mib: u64) -> Result<(), String> {
    let p = Path::new(path);
    let dir = p.parent().ok_or("caminho de swapfile inválido")?;
    let (free, _) = folego_core::sysfs::fs_space(dir).ok_or("não consegui medir o espaço livre")?;
    if free < size_mib * MIB + 2 * 1024 * MIB {
        return Err(format!(
            "espaço insuficiente para um swapfile de {size_mib} MiB (livre: {} MiB)",
            free / MIB
        ));
    }
    let size = format!("{size_mib}M");
    if is_btrfs(dir) {
        run(
            "btrfs",
            &["filesystem", "mkswapfile", "--size", &format!("{size_mib}m"), path],
        )?;
    } else {
        if run("fallocate", &["-l", &size, path]).is_err() {
            run(
                "dd",
                &[
                    "if=/dev/zero",
                    &format!("of={path}"),
                    "bs=1M",
                    &format!("count={size_mib}"),
                    "status=none",
                ],
            )?;
        }
        std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(|e| e.to_string())?;
        run("mkswap", &[path])?;
    }
    Ok(())
}

/// Leva o swapfile ao tamanho/prioridade pedidos (0 = remover).
pub fn converge_swapfile(path: &str, want: &SwapfileConfig) -> Result<String, String> {
    if !path.starts_with('/')
        || ["/dev/", "/proc/", "/sys/", "/run/"]
            .iter()
            .any(|p| path.starts_with(p))
    {
        return Err(format!("caminho de swapfile recusado: {path}"));
    }
    if let Ok(m) = std::fs::symlink_metadata(path) {
        if !m.is_file() {
            return Err(format!("{path} existe e não é um arquivo comum"));
        }
    }
    let cur = current_swapfile(path);
    let active = is_active(path);
    if want.size_mib == 0 {
        if cur.is_none() {
            return Ok("sem swapfile (nada a fazer)".into());
        }
        swapoff_safely(path)?;
        std::fs::remove_file(path).map_err(|e| format!("{path}: {e}"))?;
        return Ok(format!("swapfile {path} removido"));
    }
    let same_size = cur
        .as_ref()
        .map(|c| c.size_mib.abs_diff(want.size_mib) <= 1)
        .unwrap_or(false);
    let same_prio = cur.as_ref().map(|c| c.priority == want.priority).unwrap_or(false);
    if same_size && same_prio && active {
        return Ok("swapfile já estava assim".into());
    }
    if !same_size {
        swapoff_safely(path)?;
        if cur.is_some() {
            std::fs::remove_file(path).map_err(|e| format!("{path}: {e}"))?;
        }
        create_swapfile(path, want.size_mib)?;
    } else if active {
        swapoff_safely(path)?;
    }
    run("swapon", &["-p", &want.priority.to_string(), path])?;
    Ok(format!(
        "swapfile {path}: {} MiB, prioridade {}",
        want.size_mib, want.priority
    ))
}
