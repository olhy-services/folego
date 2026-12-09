//! Ícones dos apps (Brave, Claude, Código…) tirados do tema de ícones do sistema.
//! O índice é montado na primeira vez que uma tabela pede um ícone; cada ícone é
//! lido uma vez e fica em cache (inclusive "não tem").

use eframe::egui::{self, ColorImage, TextureFilter, TextureHandle, TextureId, TextureOptions};
use folego_core::desktop::{self, DesktopIndex};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Lado do bitmap gerado para SVG (o ícone aparece com 16–18 px; 64 fica nítido em tela 2×).
const SVG_PX: u32 = 64;
/// PNG maior que isso é reduzido antes de virar textura (alguns temas só têm 512 px).
const MAX_PX: usize = 128;

#[derive(Default)]
pub struct AppIcons {
    ready: bool,
    index: DesktopIndex,
    themes: Vec<String>,
    bases: Vec<PathBuf>,
    cache: HashMap<String, Option<TextureHandle>>,
}

impl AppIcons {
    /// Textura do ícone do app, ou `None` se o app não tem `.desktop`/ícone.
    pub fn get(&mut self, ctx: &egui::Context, app: &str) -> Option<TextureId> {
        if let Some(hit) = self.cache.get(app) {
            return hit.as_ref().map(TextureHandle::id);
        }
        if !self.ready {
            self.ready = true;
            self.index = DesktopIndex::load();
            self.bases = desktop::icon_bases();
            self.themes = desktop::theme_chain(current_theme().as_deref(), &self.bases);
        }
        let tex = self
            .index
            .icon_name(app)
            .and_then(|name| desktop::find_icon_file(name, &self.themes, &self.bases))
            .and_then(|file| load_image(&file))
            .map(|img| {
                let opts = TextureOptions {
                    mipmap_mode: Some(TextureFilter::Linear),
                    ..TextureOptions::LINEAR
                };
                ctx.load_texture(format!("app-icon:{app}"), img, opts)
            });
        let id = tex.as_ref().map(TextureHandle::id);
        self.cache.insert(app.to_string(), tex);
        id
    }
}

/// Tema de ícones do GNOME (`gsettings`), ou do GTK (`settings.ini`) se não houver GNOME.
fn current_theme() -> Option<String> {
    let from_gsettings = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().trim_matches('\'').to_string())
        .filter(|s| !s.is_empty());
    from_gsettings.or_else(|| {
        let ini = folego_core::util::home_dir()?.join(".config/gtk-3.0/settings.ini");
        std::fs::read_to_string(ini).ok()?.lines().find_map(|l| {
            let v = l
                .trim()
                .strip_prefix("gtk-icon-theme-name")?
                .trim_start()
                .strip_prefix('=')?;
            Some(v.trim().trim_matches('"').to_string())
        })
    })
}

fn load_image(path: &Path) -> Option<ColorImage> {
    match path.extension().and_then(|e| e.to_str()) {
        Some("svg") => load_svg(path),
        Some("png") => load_png(path),
        _ => None,
    }
}

fn load_svg(path: &Path) -> Option<ColorImage> {
    use resvg::{tiny_skia, usvg};
    let data = std::fs::read(path).ok()?;
    let tree = usvg::Tree::from_data(&data, &usvg::Options::default()).ok()?;
    let size = tree.size();
    let mut pixmap = tiny_skia::Pixmap::new(SVG_PX, SVG_PX)?;
    let scale = SVG_PX as f32 / size.width().max(size.height());
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let side = SVG_PX as usize;
    Some(ColorImage::from_rgba_premultiplied([side, side], pixmap.data()))
}

fn load_png(path: &Path) -> Option<ColorImage> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut dec = png::Decoder::new(file);
    dec.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    if rgba.len() != w * h * 4 {
        return None;
    }
    let (rgba, w, h) = shrink(rgba, w, h);
    Some(ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

/// Reduz pela metade (média 2×2) até caber em `MAX_PX`.
fn shrink(mut px: Vec<u8>, mut w: usize, mut h: usize) -> (Vec<u8>, usize, usize) {
    while w > MAX_PX && h > MAX_PX && w % 2 == 0 && h % 2 == 0 {
        let (nw, nh) = (w / 2, h / 2);
        let mut out = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let at = |xx: usize, yy: usize| u32::from(px[(yy * w + xx) * 4 + c]);
                    let sum = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                    out[(y * nw + x) * 4 + c] = u8::try_from(sum / 4).unwrap_or(u8::MAX);
                }
            }
        }
        px = out;
        w = nw;
        h = nh;
    }
    (px, w, h)
}
