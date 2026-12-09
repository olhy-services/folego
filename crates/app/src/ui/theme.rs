//! Tokens de design (claro e escuro) e aplicação no estilo do egui.
//!
//! Referências: Linear/Raycast (superfícies em camadas, um acento só),
//! iStat Menus (cada métrica tem sua cor) e Vercel/Grafana (status claros).

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme, Ui};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Tokens {
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub crit: Color32,
    pub cpu: Color32,
    pub mem: Color32,
    pub swap: Color32,
    pub disk: Color32,
    pub temp: Color32,
    pub gpu: Color32,
    pub net_rx: Color32,
    pub net_tx: Color32,
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const DARK: Tokens = Tokens {
    bg: hex(0x111214),
    sidebar: hex(0x0b0c0e),
    surface: hex(0x17181b),
    raised: hex(0x1f2125),
    hover: hex(0x25272c),
    border: hex(0x26282d),
    border_strong: hex(0x34373d),
    text: hex(0xecedee),
    muted: hex(0x9a9fa8),
    faint: hex(0x6b717b),
    accent: hex(0x6c68ff),
    on_accent: hex(0xffffff),
    ok: hex(0x3dd68c),
    warn: hex(0xf5a524),
    crit: hex(0xff5c5f),
    cpu: hex(0x4c9aff),
    mem: hex(0xa78bfa),
    swap: hex(0xf472b6),
    disk: hex(0xfb923c),
    temp: hex(0xf87171),
    gpu: hex(0x34d399),
    net_rx: hex(0x22d3ee),
    net_tx: hex(0xa3e635),
};

pub const LIGHT: Tokens = Tokens {
    bg: hex(0xf7f7f8),
    sidebar: hex(0xeeeef1),
    surface: hex(0xffffff),
    raised: hex(0xf3f3f5),
    hover: hex(0xebebef),
    border: hex(0xe3e4e8),
    border_strong: hex(0xd1d3d8),
    text: hex(0x17181b),
    muted: hex(0x5b606b),
    faint: hex(0x878c96),
    accent: hex(0x5551ec),
    on_accent: hex(0xffffff),
    ok: hex(0x138a52),
    warn: hex(0xa86400),
    crit: hex(0xd42f35),
    cpu: hex(0x2f7cf6),
    mem: hex(0x8b5cf6),
    swap: hex(0xdb2777),
    disk: hex(0xea580c),
    temp: hex(0xdc2626),
    gpu: hex(0x059669),
    net_rx: hex(0x0891b2),
    net_tx: hex(0x4d7c0f),
};

pub fn t(ui: &Ui) -> Tokens {
    if ui.visuals().dark_mode {
        DARK
    } else {
        LIGHT
    }
}

pub fn tc(ctx: &egui::Context) -> Tokens {
    if ctx.global_style().visuals.dark_mode {
        DARK
    } else {
        LIGHT
    }
}

/// Família da Inter SemiBold (o egui não sintetiza peso).
pub fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn font_semi(size: f32) -> FontId {
    FontId::new(size, semi())
}

pub const RADIUS: u8 = 10;

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter-semi".into(),
        Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    // Reserva do sistema para símbolos que a Inter não tem.
    let fallback = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
    ]
    .iter()
    .find_map(|p| std::fs::read(p).ok());
    let defaults = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut prop = vec!["inter".to_string()];
    prop.extend(defaults.iter().cloned());
    let mut semi_fam = vec!["inter-semi".to_string(), "inter".to_string()];
    semi_fam.extend(defaults.iter().cloned());
    if let Some(bytes) = fallback {
        fonts
            .font_data
            .insert("fallback".into(), Arc::new(egui::FontData::from_owned(bytes)));
        prop.push("fallback".into());
        semi_fam.push("fallback".into());
    }
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(semi(), semi_fam);
    ctx.set_fonts(fonts);
}

fn style_for(style: &mut egui::Style, k: Tokens, dark: bool) {
    use TextStyle::*;
    style.text_styles = [
        (Heading, font_semi(20.0)),
        (Body, font(14.0)),
        (Button, font(14.0)),
        (Small, font(12.0)),
        (Monospace, FontId::new(13.0, FontFamily::Monospace)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating = true;

    let v = &mut style.visuals;
    *v = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = k.bg;
    v.window_fill = k.surface;
    v.extreme_bg_color = k.raised;
    v.faint_bg_color = k.raised;
    v.window_stroke = Stroke::new(1.0, k.border_strong);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    v.window_shadow = Shadow {
        offset: [0, 12],
        blur: 40,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 140 } else { 40 }),
    };
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if dark { 110 } else { 30 }),
    };
    v.selection.bg_fill = k.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, k.accent);
    v.hyperlink_color = k.accent;
    v.warn_fg_color = k.warn;
    v.error_fg_color = k.crit;

    let r = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = k.surface;
    w.noninteractive.weak_bg_fill = k.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, k.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, k.text);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = k.raised;
    w.inactive.weak_bg_fill = k.raised;
    w.inactive.bg_stroke = Stroke::new(1.0, k.border);
    w.inactive.fg_stroke = Stroke::new(1.0, k.text);
    w.inactive.corner_radius = r;
    w.hovered.bg_fill = k.hover;
    w.hovered.weak_bg_fill = k.hover;
    w.hovered.bg_stroke = Stroke::new(1.0, k.border_strong);
    w.hovered.fg_stroke = Stroke::new(1.0, k.text);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;
    w.active.bg_fill = k.border_strong;
    w.active.weak_bg_fill = k.border_strong;
    w.active.bg_stroke = Stroke::new(1.0, k.accent);
    w.active.fg_stroke = Stroke::new(1.0, k.text);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;
    w.open = w.hovered;
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.style_mut_of(Theme::Dark, |s| style_for(s, DARK, true));
    ctx.style_mut_of(Theme::Light, |s| style_for(s, LIGHT, false));
}
