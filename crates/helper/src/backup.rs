//! Backups: cada mudança grava antes uma cópia dos arquivos e do estado
//! anterior em `/var/lib/folego/backups/<id>/`.

use crate::Root;
use folego_core::tuning::{SwapfileConfig, ZramConfig};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub const STATE_DIR: &str = "/var/lib/folego";
const LOCK_FILE: &str = "/run/folego-helper.lock";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SavedFile {
    pub path: String,
    pub existed: bool,
    pub mode: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub created: u64,
    pub label: String,
    pub files: Vec<SavedFile>,
    #[serde(default)]
    pub sysctl_before: BTreeMap<String, i64>,
    #[serde(default)]
    pub zram_before: Option<ZramConfig>,
    #[serde(default)]
    pub swapfile_path: Option<String>,
    #[serde(default)]
    pub swapfile_before: Option<SwapfileConfig>,
    #[serde(default)]
    pub hw_before: BTreeMap<String, String>,
    /// O pedido original mexeu no estado ao vivo (a reversão também mexe).
    #[serde(default)]
    pub live: bool,
    #[serde(default)]
    pub reverted: bool,
}

/// `YYYYMMDD-HHMMSS` em UTC, sem depender de crates de data.
pub fn timestamp_id(unix: u64) -> String {
    let days = (unix / 86400) as i64;
    let secs = unix % 86400;
    // Algoritmo civil_from_days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn backups_dir(root: &Root) -> PathBuf {
    root.p(STATE_DIR).join("backups")
}

fn stored_name(path: &str) -> String {
    path.trim_start_matches('/').replace('/', "__")
}

/// Garante uma execução por vez. O lock é liberado quando o arquivo fecha.
pub fn lock(root: &Root) -> Result<std::fs::File, String> {
    use std::os::fd::AsRawFd;
    let f = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.p(LOCK_FILE))
        .map_err(|e| format!("lock: {e}"))?;
    // SAFETY: fd válido enquanto `f` existir.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if r != 0 {
        return Err("outra operação do folego está em andamento".into());
    }
    Ok(f)
}

/// Grava em arquivo temporário + rename (atômico), preservando o modo.
pub fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    let mode = std::fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o7777)
        .unwrap_or(0o644);
    let tmp = path.with_extension("folego-tmp");
    std::fs::write(&tmp, content).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
    let f = std::fs::File::open(&tmp).map_err(|e| e.to_string())?;
    f.sync_all().ok();
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Cria o diretório do backup e copia os arquivos (que existirem).
pub fn create(root: &Root, label: &str, files: &[String]) -> Result<Manifest, String> {
    let base = backups_dir(root);
    std::fs::create_dir_all(&base).map_err(|e| format!("{}: {e}", base.display()))?;
    // Legível por todos: a GUI (sem root) lista os backups. Só contém cópias
    // de arquivos que já são públicos (fstab, sysctl, zramswap).
    std::fs::set_permissions(root.p(STATE_DIR), std::fs::Permissions::from_mode(0o755)).ok();
    let now = folego_core::util::now_unix();
    let mut id = timestamp_id(now);
    let mut n = 2;
    while base.join(&id).exists() {
        id = format!("{}-{n}", timestamp_id(now));
        n += 1;
    }
    let dir = base.join(&id);
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let mut saved = Vec::new();
    for f in files {
        let src = root.p(f);
        match std::fs::metadata(&src) {
            Ok(meta) => {
                std::fs::copy(&src, dir.join(stored_name(f))).map_err(|e| format!("backup de {f}: {e}"))?;
                saved.push(SavedFile {
                    path: f.clone(),
                    existed: true,
                    mode: meta.permissions().mode() & 0o7777,
                });
            }
            Err(_) => saved.push(SavedFile {
                path: f.clone(),
                existed: false,
                mode: 0o644,
            }),
        }
    }
    Ok(Manifest {
        id,
        created: now,
        label: label.into(),
        files: saved,
        ..Default::default()
    })
}

pub fn save_manifest(root: &Root, m: &Manifest) -> Result<(), String> {
    let path = backups_dir(root).join(&m.id).join("manifest.json");
    let json = serde_json::to_string_pretty(m).map_err(|e| e.to_string())?;
    write_atomic(&path, &json)
}

pub fn list(root: &Root) -> Result<Vec<Manifest>, String> {
    let base = backups_dir(root);
    let Ok(rd) = std::fs::read_dir(&base) else {
        return Ok(Vec::new());
    };
    let mut v: Vec<Manifest> = rd
        .flatten()
        .filter_map(|e| {
            let s = std::fs::read_to_string(e.path().join("manifest.json")).ok()?;
            serde_json::from_str(&s).ok()
        })
        .collect();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    Ok(v)
}

/// Carrega um backup pelo id, ou o mais recente ainda não revertido.
pub fn load(root: &Root, id: Option<&str>) -> Result<Manifest, String> {
    if let Some(id) = id {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit() || c == '-') {
            return Err("id de backup inválido".into());
        }
    }
    let all = list(root)?;
    match id {
        Some(id) => all
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| format!("backup {id} não encontrado")),
        None => all
            .into_iter()
            .find(|m| !m.reverted)
            .ok_or_else(|| "nenhum backup para reverter".into()),
    }
}

pub fn restore_files(root: &Root, m: &Manifest) -> Result<(), String> {
    let dir = backups_dir(root).join(&m.id);
    for f in &m.files {
        let dst = root.p(&f.path);
        if f.existed {
            let content = std::fs::read_to_string(dir.join(stored_name(&f.path)))
                .map_err(|e| format!("lendo backup de {}: {e}", f.path))?;
            write_atomic(&dst, &content)?;
            std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(f.mode)).ok();
        } else if dst.exists() {
            std::fs::remove_file(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_root(name: &str) -> Root {
        let d = std::env::temp_dir().join(format!("folego-helper-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for sub in ["etc/default", "etc/sysctl.d", "var/lib", "run"] {
            std::fs::create_dir_all(d.join(sub)).unwrap();
        }
        Root(d)
    }

    #[test]
    fn timestamp() {
        assert_eq!(timestamp_id(0), "19700101-000000");
        assert_eq!(timestamp_id(1_796_660_000), "20261207-161320");
        assert_eq!(timestamp_id(951_782_400), "20000229-000000");
    }

    #[test]
    fn backup_and_restore_roundtrip() {
        let root = tmp_root("rt");
        let fstab = root.p("/etc/fstab");
        std::fs::write(&fstab, "original\n").unwrap();
        let files = vec!["/etc/fstab".to_string(), "/etc/sysctl.d/zz-folego.conf".to_string()];
        let mut m = create(&root, "teste", &files).unwrap();
        m.sysctl_before.insert("vm.swappiness".into(), 60);
        save_manifest(&root, &m).unwrap();

        // "Aplica" mudanças.
        write_atomic(&fstab, "alterado\n").unwrap();
        std::fs::write(root.p("/etc/sysctl.d/zz-folego.conf"), "vm.swappiness = 150\n").unwrap();

        let loaded = load(&root, None).unwrap();
        assert_eq!(loaded, m);
        restore_files(&root, &loaded).unwrap();
        assert_eq!(std::fs::read_to_string(&fstab).unwrap(), "original\n");
        assert!(
            !root.p("/etc/sysctl.d/zz-folego.conf").exists(),
            "arquivo novo deve ser apagado"
        );

        let mut done = loaded.clone();
        done.reverted = true;
        save_manifest(&root, &done).unwrap();
        assert!(load(&root, None).is_err(), "nada mais a reverter");
        assert!(load(&root, Some(&m.id)).is_ok());
        assert!(load(&root, Some("../../etc")).is_err());
        std::fs::remove_dir_all(&root.0).unwrap();
    }

    #[test]
    fn lock_is_exclusive() {
        let root = tmp_root("lock");
        let a = lock(&root).unwrap();
        assert!(lock(&root).is_err());
        drop(a);
        assert!(lock(&root).is_ok());
        std::fs::remove_dir_all(&root.0).unwrap();
    }
}
