//! Caches grandes de ferramentas de desenvolvimento, com tamanho e limpeza.

use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cleaner {
    /// Roda o comando oficial da ferramenta (preferido).
    Command { program: String, args: Vec<String> },
    /// Apaga o conteúdo do diretório (mantém o diretório).
    RemoveContents,
    /// Só informativo: não oferecemos limpeza (ex.: modelos de IA baixados).
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheSpec {
    pub id: &'static str,
    pub label: &'static str,
    /// Relativo ao HOME.
    pub rel_path: &'static str,
    pub note: &'static str,
}

/// Lista de caches conhecidos. A ordem é a de exibição.
pub const CACHES: &[CacheSpec] = &[
    CacheSpec {
        id: "npm",
        label: "npm",
        rel_path: ".npm/_cacache",
        note: "Baixado de novo quando preciso.",
    },
    CacheSpec {
        id: "pnpm",
        label: "pnpm (store)",
        rel_path: ".local/share/pnpm/store",
        note: "`pnpm store prune` remove só pacotes sem uso.",
    },
    CacheSpec {
        id: "yarn",
        label: "Yarn",
        rel_path: ".cache/yarn",
        note: "",
    },
    CacheSpec {
        id: "bun",
        label: "Bun",
        rel_path: ".bun/install/cache",
        note: "",
    },
    CacheSpec {
        id: "gradle",
        label: "Gradle",
        rel_path: ".gradle/caches",
        note: "Feche o Android Studio/Gradle antes.",
    },
    CacheSpec {
        id: "maven",
        label: "Maven (~/.m2)",
        rel_path: ".m2/repository",
        note: "Dependências são baixadas de novo no próximo build.",
    },
    CacheSpec {
        id: "cargo",
        label: "Cargo (registry)",
        rel_path: ".cargo/registry",
        note: "",
    },
    CacheSpec {
        id: "go-build",
        label: "Go (build cache)",
        rel_path: ".cache/go-build",
        note: "",
    },
    CacheSpec {
        id: "go-mod",
        label: "Go (módulos)",
        rel_path: "go/pkg/mod",
        note: "",
    },
    CacheSpec {
        id: "pip",
        label: "pip",
        rel_path: ".cache/pip",
        note: "",
    },
    CacheSpec {
        id: "thumbnails",
        label: "Miniaturas",
        rel_path: ".cache/thumbnails",
        note: "",
    },
    CacheSpec {
        id: "trash",
        label: "Lixeira",
        rel_path: ".local/share/Trash",
        note: "Apaga definitivamente os arquivos da lixeira.",
    },
    CacheSpec {
        id: "huggingface",
        label: "Modelos Hugging Face",
        rel_path: ".cache/huggingface",
        note: "Modelos baixados: apague pelo próprio app se não usar mais.",
    },
    CacheSpec {
        id: "ollama",
        label: "Modelos Ollama",
        rel_path: ".ollama/models",
        note: "Use `ollama rm <modelo>`.",
    },
    CacheSpec {
        id: "cache-all",
        label: "~/.cache (total)",
        rel_path: ".cache",
        note: "Total da pasta; inclui itens acima.",
    },
];

pub fn cleaner_for(id: &str) -> Cleaner {
    let cmd = |p: &str, a: &[&str]| Cleaner::Command {
        program: p.into(),
        args: a.iter().map(|s| s.to_string()).collect(),
    };
    let has = |p: &str| crate::util::which(p).is_some();
    match id {
        "npm" if has("npm") => cmd("npm", &["cache", "clean", "--force"]),
        "pnpm" if has("pnpm") => cmd("pnpm", &["store", "prune"]),
        "yarn" if has("yarn") => cmd("yarn", &["cache", "clean"]),
        "bun" if has("bun") => cmd("bun", &["pm", "cache", "rm"]),
        "go-build" if has("go") => cmd("go", &["clean", "-cache"]),
        // Os módulos do Go são somente leitura; só o próprio go apaga bem.
        "go-mod" if has("go") => cmd("go", &["clean", "-modcache"]),
        "go-mod" => Cleaner::None,
        "pip" if has("pip3") => cmd("pip3", &["cache", "purge"]),
        "npm" | "pnpm" | "yarn" | "bun" | "gradle" | "maven" | "cargo" | "go-build" | "pip" | "thumbnails"
        | "trash" => Cleaner::RemoveContents,
        _ => Cleaner::None,
    }
}

/// Tamanho real em disco (blocos alocados), sem seguir links nem atravessar
/// para outro sistema de arquivos. Erros de permissão são ignorados.
pub fn dir_size(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    let dev = meta.dev();
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut seen_inodes = std::collections::HashSet::new();
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.dev() != dev {
                continue;
            }
            // Hardlinks (comuns no pnpm) contam uma vez só.
            if m.nlink() > 1 && !seen_inodes.insert(m.ino()) {
                continue;
            }
            total += m.blocks() * 512;
            if m.is_dir() {
                stack.push(e.path());
            }
        }
    }
    total
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheEntry {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    pub size: u64,
    pub cleaner: Cleaner,
    pub note: String,
}

/// Mede todos os caches que existem. Pode levar alguns segundos: rode fora da UI.
pub fn scan(home: &Path) -> Vec<CacheEntry> {
    CACHES
        .iter()
        .filter_map(|c| {
            let path = home.join(c.rel_path);
            if !path.exists() {
                return None;
            }
            Some(CacheEntry {
                id: c.id.into(),
                label: c.label.into(),
                size: dir_size(&path),
                cleaner: cleaner_for(c.id),
                note: c.note.into(),
                path,
            })
        })
        .collect()
}

/// Limpa um cache. O chamador já mostrou a prévia e pediu confirmação.
pub fn clean(entry: &CacheEntry) -> Result<(), String> {
    match &entry.cleaner {
        Cleaner::None => Err("este item não tem limpeza automática".into()),
        Cleaner::Command { program, args } => {
            let st = std::process::Command::new(program)
                .args(args)
                .stdin(std::process::Stdio::null())
                .status()
                .map_err(|e| e.to_string())?;
            if st.success() {
                Ok(())
            } else {
                Err(format!("{program} terminou com erro ({st})"))
            }
        }
        Cleaner::RemoveContents => remove_contents(&entry.path),
    }
}

/// Apaga o que está dentro de `dir`, recusando caminhos fora do HOME.
pub fn remove_contents(dir: &Path) -> Result<(), String> {
    let home = crate::util::home_dir().ok_or("HOME não definido")?;
    let canon = dir.canonicalize().map_err(|e| e.to_string())?;
    if !canon.starts_with(&home) || canon == home {
        return Err(format!("recusado: {} está fora do HOME", canon.display()));
    }
    let mut errors = 0;
    for e in std::fs::read_dir(&canon).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        let r = match e.file_type() {
            Ok(t) if t.is_dir() => std::fs::remove_dir_all(&p),
            _ => std::fs::remove_file(&p),
        };
        if r.is_err() {
            errors += 1;
        }
    }
    if errors > 0 {
        Err(format!("{errors} itens não puderam ser apagados"))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("folego-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn size_counts_hardlinks_once() {
        let d = tmpdir("size");
        std::fs::create_dir(d.join("sub")).unwrap();
        std::fs::write(d.join("sub/a"), vec![1u8; 64 * 1024]).unwrap();
        std::fs::hard_link(d.join("sub/a"), d.join("b")).unwrap();
        let s = dir_size(&d);
        assert!((64 * 1024..2 * 64 * 1024 + 16 * 1024).contains(&s), "{s}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn remove_refuses_outside_home() {
        assert!(
            remove_contents(Path::new("/tmp")).is_err()
                || !std::env::var("HOME").unwrap_or_default().starts_with("/tmp")
        );
        assert!(remove_contents(Path::new("/etc")).is_err());
    }

    #[test]
    fn known_caches_have_unique_ids() {
        let mut ids: Vec<_> = CACHES.iter().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), CACHES.len());
        assert_eq!(cleaner_for("huggingface"), Cleaner::None);
    }
}
