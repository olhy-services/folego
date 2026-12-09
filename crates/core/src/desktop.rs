//! Ícone de cada app: liga o nome do grupo de processos ao arquivo `.desktop` e ao
//! arquivo de imagem no tema de ícones (spec freedesktop, versão simplificada).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Campos do `.desktop` que interessam para achar o ícone.
#[derive(Debug, Default, PartialEq)]
pub struct Entry {
    pub icon: String,
    pub wm_class: Option<String>,
    pub exec: Option<String>,
}

/// Lê a seção `[Desktop Entry]`. `None` se não tem ícone ou se a entrada está escondida.
pub fn parse_entry(content: &str) -> Option<Entry> {
    let mut in_main = false;
    let mut e = Entry::default();
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "Icon" => e.icon = v.to_string(),
            "StartupWMClass" => e.wm_class = Some(v.to_string()),
            "Exec" => e.exec = Some(v.to_string()),
            "Hidden" if v == "true" => return None,
            _ => {}
        }
    }
    (!e.icon.is_empty()).then_some(e)
}

/// Nome do executável de uma linha `Exec=` (`/usr/bin/brave-browser-stable %U` → `brave-browser-stable`).
pub fn exec_basename(exec: &str) -> Option<String> {
    let mut parts = exec.split_whitespace().filter(|p| !p.contains('='));
    let mut first = parts.next()?;
    if first == "env" {
        first = parts.next()?;
    }
    let base = first.trim_matches('"').rsplit('/').next()?;
    (!base.is_empty() && !base.starts_with('%')).then(|| base.to_lowercase())
}

/// Índice nome do app (minúsculo) → valor do `Icon=`.
#[derive(Debug, Default)]
pub struct DesktopIndex {
    exact: HashMap<String, String>,
    /// Primeira parte do nome (`brave-browser` → `brave`), usada só se nada bate exato.
    /// Guarda o tamanho do nome de origem: vence o mais curto (`brave-browser` ganha de
    /// `brave-aonbig…-default`, que é um web app instalado pelo Brave).
    loose: HashMap<String, (usize, String)>,
}

impl DesktopIndex {
    /// Varre as pastas de `applications` (usuário primeiro: ele sobrescreve o sistema).
    pub fn load() -> Self {
        let mut idx = DesktopIndex::default();
        for dir in data_dirs() {
            let Ok(rd) = std::fs::read_dir(dir.join("applications")) else {
                continue;
            };
            for f in rd.flatten() {
                let path = f.path();
                if path.extension().and_then(|x| x.to_str()) != Some("desktop") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Ok(content) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(e) = parse_entry(&content) {
                    idx.add(stem, &e);
                }
            }
        }
        idx
    }

    pub fn add(&mut self, stem: &str, e: &Entry) {
        let stem = stem.to_lowercase();
        let mut keys = vec![stem.clone()];
        // ID reverso (com.anthropic.Claude) → último segmento, igual ao nome que o cgroup gera.
        if stem.matches('.').count() >= 2 {
            if let Some(last) = stem.rsplit('.').next() {
                keys.push(last.to_string());
            }
        }
        if let Some(w) = &e.wm_class {
            keys.push(w.to_lowercase());
        }
        // Atalho de web app (PWA do Chrome/Brave) chama o executável do navegador: o nome
        // dele não identifica este app.
        let web_app = e
            .exec
            .as_deref()
            .is_some_and(|x| x.contains("--app-id=") || x.contains("--app="));
        if let Some(b) = e.exec.as_deref().filter(|_| !web_app).and_then(exec_basename) {
            keys.push(b);
        }
        for k in keys {
            if let Some(head) = k.split('-').next().filter(|h| h.len() >= 3 && *h != k) {
                let slot = self
                    .loose
                    .entry(head.to_string())
                    .or_insert((usize::MAX, String::new()));
                if k.len() < slot.0 {
                    *slot = (k.len(), e.icon.clone());
                }
            }
            self.exact.entry(k).or_insert_with(|| e.icon.clone());
        }
    }

    /// Valor do `Icon=` para um app pelo nome do grupo de processos.
    pub fn icon_name(&self, app: &str) -> Option<&str> {
        let k = app.to_lowercase();
        self.exact
            .get(&k)
            .or_else(|| self.loose.get(&k).map(|(_, icon)| icon))
            .map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.exact.len()
    }

    pub fn is_empty(&self) -> bool {
        self.exact.is_empty()
    }
}

/// `~/.local/share`, `$XDG_DATA_DIRS` (ou `/usr/local/share:/usr/share`), Flatpak e Snap.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let home = crate::util::home_dir();
    match std::env::var_os("XDG_DATA_HOME") {
        Some(d) if !d.is_empty() => out.push(PathBuf::from(d)),
        _ => out.extend(home.as_ref().map(|h| h.join(".local/share"))),
    }
    out.extend(home.as_ref().map(|h| h.join(".local/share/flatpak/exports/share")));
    let sys = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    out.extend(sys.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    for extra in ["/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"] {
        out.push(PathBuf::from(extra));
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    out
}

/// Pastas-base de temas de ícones, na ordem de busca da spec.
pub fn icon_bases() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = crate::util::home_dir().map(|h| h.join(".icons")).into_iter().collect();
    out.extend(data_dirs().into_iter().map(|d| d.join("icons")));
    out.retain(|p| p.is_dir());
    out
}

/// Tema atual + os que ele herda (`Inherits=`), terminando sempre em `hicolor`.
pub fn theme_chain(current: Option<&str>, bases: &[PathBuf]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut queue: Vec<String> = current.map(str::to_string).into_iter().collect();
    while let Some(t) = queue.pop() {
        if out.contains(&t) || out.len() > 12 {
            continue;
        }
        let inherits = bases
            .iter()
            .find_map(|b| std::fs::read_to_string(b.join(&t).join("index.theme")).ok())
            .and_then(|c| {
                c.lines()
                    .find_map(|l| l.trim().strip_prefix("Inherits=").map(str::to_string))
            })
            .unwrap_or_default();
        out.push(t);
        // Pilha: empurra ao contrário para visitar na ordem declarada.
        for i in inherits.split(',').map(str::trim).filter(|s| !s.is_empty()).rev() {
            queue.push(i.to_string());
        }
    }
    for fallback in ["Adwaita", "hicolor"] {
        if !out.iter().any(|t| t == fallback) {
            out.push(fallback.into());
        }
    }
    out
}

/// Pastas de tamanho, da preferida (nítida em 16–32 px na tela) para a última opção.
const SIZES: [&str; 12] = [
    "32x32", "32x32@2x", "48x48", "24x24@2x", "64x64", "scalable", "128x128", "256x256", "512x512", "24x24", "22x22",
    "16x16",
];

/// Arquivo de imagem para um nome de ícone (`.png` ou `.svg`).
pub fn find_icon_file(name: &str, themes: &[String], bases: &[PathBuf]) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf());
    }
    let files = [format!("{name}.png"), format!("{name}.svg")];
    for theme in themes {
        for base in bases {
            let root = base.join(theme);
            if !root.is_dir() {
                continue;
            }
            for size in SIZES {
                for f in &files {
                    let c = root.join(size).join("apps").join(f);
                    if c.is_file() {
                        return Some(c);
                    }
                }
            }
        }
    }
    files
        .iter()
        .map(|f| Path::new("/usr/share/pixmaps").join(f))
        .find(|c| c.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_desktop_entry() {
        let e = parse_entry(
            "[Desktop Entry]\nName=Brave\nExec=/usr/bin/brave-browser-stable %U\nIcon=brave-browser\n\
             StartupWMClass=brave-browser\n\n[Desktop Action new]\nIcon=other\n",
        );
        assert_eq!(
            e,
            Some(Entry {
                icon: "brave-browser".into(),
                wm_class: Some("brave-browser".into()),
                exec: Some("/usr/bin/brave-browser-stable %U".into()),
            })
        );
        assert_eq!(parse_entry("[Desktop Entry]\nIcon=x\nHidden=true\n"), None);
        assert_eq!(parse_entry("[Desktop Entry]\nName=Sem ícone\n"), None);
    }

    #[test]
    fn exec_names() {
        assert_eq!(
            exec_basename("/usr/bin/brave-browser-stable %U").as_deref(),
            Some("brave-browser-stable")
        );
        assert_eq!(exec_basename("env FOO=1 code --new-window").as_deref(), Some("code"));
        assert_eq!(exec_basename("\"/opt/app/bin/run\" --x").as_deref(), Some("run"));
        assert_eq!(exec_basename("%U"), None);
    }

    #[test]
    fn index_matches_cgroup_names() {
        let mut idx = DesktopIndex::default();
        let e = |icon: &str, wm: Option<&str>, exec: &str| Entry {
            icon: icon.into(),
            wm_class: wm.map(str::to_string),
            exec: Some(exec.into()),
        };
        idx.add(
            "brave-aonbigfnaadmagjmmkgajbfbmcajfiib-Default",
            &e(
                "brave-aonbigfnaadmagjmmkgajbfbmcajfiib-Default",
                None,
                "/opt/brave.com/brave/brave --app-id=x",
            ),
        );
        idx.add(
            "brave-browser",
            &e("brave-browser", None, "/usr/bin/brave-browser-stable %U"),
        );
        idx.add(
            "com.anthropic.Claude",
            &e("claude", Some("Claude"), "claude-desktop %U"),
        );
        idx.add(
            "org.gnome.Software",
            &e("org.gnome.Software", None, "gnome-software %U"),
        );
        assert_eq!(idx.icon_name("brave-browser"), Some("brave-browser"));
        assert_eq!(idx.icon_name("brave"), Some("brave-browser"));
        assert_eq!(idx.icon_name("Claude"), Some("claude"));
        assert_eq!(idx.icon_name("claude-desktop"), Some("claude"));
        assert_eq!(idx.icon_name("gnome-software"), Some("org.gnome.Software"));
        assert_eq!(idx.icon_name("mysqld"), None);
    }

    #[test]
    fn finds_icons_in_theme_chain() {
        let dir = std::env::temp_dir().join(format!("folego-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Meu/48x48/apps")).unwrap();
        std::fs::create_dir_all(dir.join("hicolor/scalable/apps")).unwrap();
        std::fs::write(dir.join("Meu/index.theme"), "[Icon Theme]\nInherits=Base\n").unwrap();
        std::fs::write(dir.join("Meu/48x48/apps/a.png"), b"x").unwrap();
        std::fs::write(dir.join("hicolor/scalable/apps/b.svg"), b"x").unwrap();
        let bases = vec![dir.clone()];
        let chain = theme_chain(Some("Meu"), &bases);
        assert_eq!(chain, vec!["Meu", "Base", "Adwaita", "hicolor"]);
        assert_eq!(
            find_icon_file("a", &chain, &bases),
            Some(dir.join("Meu/48x48/apps/a.png"))
        );
        assert_eq!(
            find_icon_file("b", &chain, &bases),
            Some(dir.join("hicolor/scalable/apps/b.svg"))
        );
        assert_eq!(find_icon_file("c", &chain, &bases), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
