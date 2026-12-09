//! Componentes visuais: painéis, blocos de métrica com gráfico de área,
//! linhas de diagnóstico, tabelas, botões e estados vazios.

use super::icons::{self, Icon};
use super::theme::{font, font_semi, t, Tokens, RADIUS};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Mesh, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind,
    Ui, Widget,
};
use folego_core::diagnose::{Alert, Severity};

// ---------------------------------------------------------------- cores

pub fn severity_color(k: &Tokens, s: Severity) -> Color32 {
    match s {
        Severity::Info => k.accent,
        Severity::Warning => k.warn,
        Severity::Critical => k.crit,
    }
}

pub fn severity_icon(s: Severity) -> Icon {
    match s {
        Severity::Info => Icon::Info,
        Severity::Warning => Icon::Warn,
        Severity::Critical => Icon::Crit,
    }
}

/// Cor de ocupação: a cor da métrica até 75%, depois âmbar e vermelho.
pub fn level(k: &Tokens, frac: f32, base: Color32) -> Color32 {
    if frac >= 0.92 {
        k.crit
    } else if frac >= 0.8 {
        k.warn
    } else {
        base
    }
}

// ---------------------------------------------------------------- texto

pub fn muted(ui: &Ui, s: impl Into<String>) -> RichText {
    RichText::new(s).color(t(ui).muted)
}

pub fn note(ui: &mut Ui, s: impl Into<String>) {
    let k = t(ui);
    ui.add(egui::Label::new(RichText::new(s).font(font(12.5)).color(k.muted)).wrap());
}

pub fn semi(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(font_semi(size))
}

// ---------------------------------------------------------------- estrutura

/// Título da página com subtítulo e um espaço à direita.
pub fn page_header(ui: &mut Ui, title: &str, subtitle: &str, right: impl FnOnce(&mut Ui)) {
    let k = t(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(semi(title, 22.0).color(k.text));
            if !subtitle.is_empty() {
                ui.label(RichText::new(subtitle).font(font(13.0)).color(k.muted));
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
    });
    ui.add_space(14.0);
}

/// Superfície com borda de 1 px, título e ações opcionais à direita.
pub fn panel_with(ui: &mut Ui, title: &str, actions: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui)) {
    let k = t(ui);
    egui::Frame::new()
        .fill(k.surface)
        .stroke(Stroke::new(1.0, k.border))
        .corner_radius(CornerRadius::same(RADIUS))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.horizontal(|ui| {
                    ui.set_min_height(24.0);
                    ui.label(semi(title, 14.0).color(k.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), actions);
                });
                ui.add_space(8.0);
            }
            add(ui);
        });
    ui.add_space(12.0);
}

pub fn panel(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    panel_with(ui, title, |_| {}, add);
}

/// Duas colunas lado a lado (ou empilhadas se a janela for estreita).
pub fn two_cols(ui: &mut Ui, left_frac: f32, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    if w < 820.0 {
        left(ui);
        right(ui);
        return;
    }
    let gap = 12.0;
    let lw = ((w - gap) * left_frac).floor();
    let rw = w - gap - lw;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(vec2(lw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(lw);
            left(ui)
        });
        ui.allocate_ui_with_layout(vec2(rw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(rw);
            right(ui)
        });
    });
}

pub fn divider(ui: &mut Ui) {
    let k = t(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, k.border);
}

// ---------------------------------------------------------------- pílulas e estados

pub fn pill(ui: &mut Ui, icon: Option<Icon>, text: &str, color: Color32) -> Response {
    let k = t(ui);
    let galley = ui.painter().layout_no_wrap(text.into(), font_semi(12.5), color);
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let size = vec2(galley.size().x + 20.0 + icon_w, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let bg = color.gamma_multiply(if ui.visuals().dark_mode { 0.14 } else { 0.10 });
    ui.painter().rect_filled(rect, 13.0, bg);
    let _ = k.text;
    let mut x = rect.left() + 10.0;
    if let Some(i) = icon {
        icons::paint(
            ui.painter(),
            Rect::from_min_size(pos2(x, rect.center().y - 7.0), vec2(14.0, 14.0)),
            i,
            color,
        );
        x += icon_w;
    }
    ui.painter()
        .galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, color);
    resp
}

pub fn loading(ui: &mut Ui, text: &str) {
    let k = t(ui);
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0).color(k.muted));
        ui.label(muted(ui, text));
    });
}

pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, detail: &str, color: Color32) {
    let k = t(ui);
    ui.horizontal(|ui| {
        ui.add_space(2.0);
        icons::show(ui, icon, 18.0, color);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(semi(title, 14.0).color(k.text));
            if !detail.is_empty() {
                ui.label(RichText::new(detail).font(font(13.0)).color(k.muted));
            }
        });
    });
}

// ---------------------------------------------------------------- botões

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub struct Btn {
    text: String,
    kind: Kind,
    enabled: bool,
    small: bool,
}

impl Btn {
    pub fn new(text: impl Into<String>, kind: Kind) -> Self {
        Btn {
            text: text.into(),
            kind,
            enabled: true,
            small: false,
        }
    }
    pub fn primary(text: impl Into<String>) -> Self {
        Self::new(text, Kind::Primary)
    }
    pub fn secondary(text: impl Into<String>) -> Self {
        Self::new(text, Kind::Secondary)
    }
    pub fn ghost(text: impl Into<String>) -> Self {
        Self::new(text, Kind::Ghost)
    }
    pub fn enabled(mut self, e: bool) -> Self {
        self.enabled = e;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
}

impl Widget for Btn {
    fn ui(self, ui: &mut Ui) -> Response {
        let k = t(ui);
        let size_px = if self.small { 12.5 } else { 13.5 };
        let (fill, fg, stroke) = match self.kind {
            Kind::Primary => (k.accent, k.on_accent, Color32::TRANSPARENT),
            Kind::Danger => (k.crit, Color32::WHITE, Color32::TRANSPARENT),
            Kind::Secondary => (k.raised, k.text, k.border_strong),
            Kind::Ghost => (Color32::TRANSPARENT, k.muted, Color32::TRANSPARENT),
        };
        let galley = ui.painter().layout_no_wrap(self.text, font_semi(size_px), fg);
        let h = if self.small { 26.0 } else { 32.0 };
        let pad = if self.small { 10.0 } else { 14.0 };
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + pad * 2.0, h), sense);
        if ui.is_rect_visible(rect) {
            let hovered = self.enabled && resp.hovered();
            let pressed = self.enabled && resp.is_pointer_button_down_on();
            let mut bg = fill;
            if hovered {
                bg = match self.kind {
                    Kind::Secondary | Kind::Ghost => k.hover,
                    _ => bg.lerp_to_gamma(Color32::WHITE, if ui.visuals().dark_mode { 0.10 } else { 0.12 }),
                };
            }
            if pressed {
                bg = bg.lerp_to_gamma(Color32::BLACK, 0.08);
            }
            let alpha = if self.enabled { 1.0 } else { 0.45 };
            ui.painter().rect(
                rect,
                CornerRadius::same(8),
                bg.gamma_multiply(alpha),
                Stroke::new(1.0, stroke.gamma_multiply(alpha)),
                StrokeKind::Inside,
            );
            if resp.has_focus() {
                ui.painter().rect_stroke(
                    rect.expand(2.0),
                    10.0,
                    Stroke::new(2.0, k.accent.gamma_multiply(0.6)),
                    StrokeKind::Outside,
                );
            }
            let pos = rect.center() - galley.size() / 2.0;
            ui.painter().galley(pos, galley, fg.gamma_multiply(alpha));
        }
        if self.enabled {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        } else {
            resp
        }
    }
}

/// Controle segmentado (escolha única). Devolve o índice clicado.
pub fn segmented(ui: &mut Ui, options: &[&str], selected: Option<usize>, enabled: bool) -> Option<usize> {
    let k = t(ui);
    let mut clicked = None;
    let galleys: Vec<_> = options
        .iter()
        .map(|o| ui.painter().layout_no_wrap((*o).into(), font_semi(12.5), k.text))
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + 24.0).collect();
    let total = widths.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 32.0), Sense::hover());
    ui.painter()
        .rect(rect, 9.0, k.raised, Stroke::new(1.0, k.border), StrokeKind::Inside);
    let mut x = rect.left() + 3.0;
    for (i, (g, w)) in galleys.into_iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(w, 26.0));
        let resp = ui.interact(
            r,
            ui.scope_id().with(("seg", options[i])),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        let sel = selected == Some(i);
        if sel {
            ui.painter()
                .rect(r, 7.0, k.surface, Stroke::new(1.0, k.border_strong), StrokeKind::Inside);
        } else if enabled && resp.hovered() {
            ui.painter().rect_filled(r, 7.0, k.hover);
        }
        let color = if sel { k.text } else { k.muted };
        let color = if enabled { color } else { color.gamma_multiply(0.5) };
        ui.painter().galley(r.center() - g.size() / 2.0, g, color);
        if enabled && resp.clicked() && !sel {
            clicked = Some(i);
        }
        x += w;
    }
    clicked
}

// ---------------------------------------------------------------- gráficos

/// Gráfico de área com degradê (estilo iStat). `max <= 0` = escala automática.
pub fn area_chart(ui: &mut Ui, values: &[f64], max: f64, size: egui::Vec2, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    paint_area(ui, rect, values, max, color);
}

pub fn paint_area(ui: &Ui, rect: Rect, values: &[f64], max: f64, color: Color32) {
    let k = t(ui);
    let p = ui.painter_at(rect.expand(1.0));
    p.line_segment(
        [
            pos2(rect.left(), rect.bottom() - 0.5),
            pos2(rect.right(), rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, k.border),
    );
    if values.len() < 2 {
        return;
    }
    let max = if max > 0.0 {
        max
    } else {
        values.iter().cloned().fold(1e-9, f64::max) * 1.15
    };
    // Janela fixa de 5 min: o gráfico cresce da direita para a esquerda.
    let cap = 300usize.max(values.len());
    let step = rect.width() / (cap - 1) as f32;
    let x0 = rect.right() - step * (values.len() - 1) as f32;
    let pts: Vec<egui::Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let y = rect.bottom() - 1.0 - (rect.height() - 3.0) * (v / max).clamp(0.0, 1.0) as f32;
            pos2(x0 + step * i as f32, y)
        })
        .collect();
    let top = color.gamma_multiply(if ui.visuals().dark_mode { 0.32 } else { 0.22 });
    let mut mesh = Mesh::default();
    for (i, pt) in pts.iter().enumerate() {
        mesh.colored_vertex(*pt, top);
        mesh.colored_vertex(pos2(pt.x, rect.bottom()), Color32::TRANSPARENT);
        if i > 0 {
            let b = (i as u32) * 2;
            mesh.add_triangle(b - 2, b - 1, b);
            mesh.add_triangle(b - 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    p.add(Shape::line(pts, Stroke::new(1.5, color)));
}

/// Barra fina arredondada.
pub fn bar(ui: &mut Ui, frac: f32, color: Color32, height: f32) {
    let k = t(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    paint_bar(ui, rect, frac, color, k.raised);
}

pub fn paint_bar(ui: &Ui, rect: Rect, frac: f32, color: Color32, track: Color32) {
    let r = rect.height() / 2.0;
    ui.painter().rect_filled(rect, r, track);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let w = (rect.width() * f).max(rect.height());
        ui.painter()
            .rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), r, color);
    }
}

/// Linha "rótulo ........ valor" seguida de uma barra.
pub fn meter_row(ui: &mut Ui, label: &str, value: &str, frac: f32, color: Color32) {
    let k = t(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(font(13.0)).color(k.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).font(font(13.0)).color(k.muted));
        });
    });
    ui.add_space(-2.0);
    bar(ui, frac, color, 6.0);
    ui.add_space(6.0);
}

/// Bloco de métrica: rótulo com ponto colorido, número grande e gráfico.
#[allow(clippy::too_many_arguments)]
pub fn metric_tile(
    ui: &mut Ui,
    width: f32,
    color: Color32,
    label: &str,
    value: &str,
    unit: &str,
    sub: &str,
    values: &[f64],
    max: f64,
) -> Response {
    let k = t(ui);
    let h = 148.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS),
        k.surface,
        Stroke::new(1.0, if hovered { k.border_strong } else { k.border }),
        StrokeKind::Inside,
    );
    let inner = rect.shrink2(vec2(16.0, 14.0));
    let p = ui.painter();
    p.circle_filled(pos2(inner.left() + 4.0, inner.top() + 8.0), 4.0, color);
    p.text(
        pos2(inner.left() + 14.0, inner.top() + 8.0),
        Align2::LEFT_CENTER,
        label,
        font(13.0),
        k.muted,
    );
    let value_g = p.layout_no_wrap(value.into(), font_semi(28.0), k.text);
    let vpos = pos2(inner.left(), inner.top() + 22.0);
    let vw = value_g.size().x;
    let vh = value_g.size().y;
    p.galley(vpos, value_g, k.text);
    if !unit.is_empty() {
        p.text(
            pos2(vpos.x + vw + 4.0, vpos.y + vh - 6.0),
            Align2::LEFT_BOTTOM,
            unit,
            font(14.0),
            k.muted,
        );
    }
    if !sub.is_empty() {
        let g = p.layout(sub.into(), font(12.0), k.muted, inner.width());
        p.galley(pos2(inner.left(), vpos.y + vh + 1.0), g, k.muted);
    }
    let chart = Rect::from_min_max(
        pos2(rect.left() + 1.0, rect.bottom() - 46.0),
        pos2(rect.right() - 1.0, rect.bottom() - 1.0),
    );
    paint_area(ui, chart, values, max, color);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

// ---------------------------------------------------------------- diagnóstico

/// Linha de diagnóstico (ícone, título, detalhe, ação à direita).
pub fn issue_row(ui: &mut Ui, a: &Alert, action: Option<&str>, first: bool) -> bool {
    let k = t(ui);
    let color = severity_color(&k, a.severity);
    if !first {
        divider(ui);
    }
    let mut clicked = false;
    ui.add_space(10.0);
    ui.horizontal_top(|ui| {
        ui.add_space(2.0);
        ui.vertical(|ui| {
            ui.add_space(1.0);
            icons::show(ui, severity_icon(a.severity), 16.0, color);
        });
        ui.add_space(4.0);
        let action_w = action.map(|t| t.len() as f32 * 7.4 + 34.0).unwrap_or(0.0);
        let text_w = (ui.available_width() - action_w - 12.0).max(160.0);
        ui.allocate_ui_with_layout(vec2(text_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(text_w);
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.add(egui::Label::new(semi(&a.title, 14.0).color(k.text)).wrap());
            ui.add(egui::Label::new(RichText::new(&a.detail).font(font(13.0)).color(k.muted)).wrap());
        });
        if let Some(act) = action {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let b = if a.severity == Severity::Info {
                    Btn::secondary(act)
                } else {
                    Btn::primary(act)
                };
                if ui.add(b.small()).clicked() {
                    clicked = true;
                }
            });
        }
    });
    ui.add_space(10.0);
    clicked
}

// ---------------------------------------------------------------- tabelas

#[derive(Clone, Copy)]
pub struct Col {
    pub label: &'static str,
    /// 0 = ocupa o espaço que sobrar.
    pub width: f32,
    pub right: bool,
}

pub const fn col(label: &'static str, width: f32, right: bool) -> Col {
    Col { label, width, right }
}

pub enum Cell {
    Text {
        text: String,
        color: Option<Color32>,
        strong: bool,
        mono: bool,
    },
    /// Nome de app com o ícone do sistema à esquerda (espaço reservado mesmo sem ícone,
    /// para os nomes ficarem alinhados).
    App {
        icon: Option<egui::TextureId>,
        text: String,
        /// `None` = cor de texto normal.
        color: Option<Color32>,
    },
    Bar {
        frac: f32,
        color: Color32,
        text: String,
    },
    Button {
        text: String,
        enabled: bool,
    },
    Empty,
}

impl Cell {
    pub fn app(icon: Option<egui::TextureId>, text: impl Into<String>) -> Self {
        Cell::App {
            icon,
            text: text.into(),
            color: None,
        }
    }
    pub fn t(s: impl Into<String>) -> Self {
        Cell::Text {
            text: s.into(),
            color: None,
            strong: false,
            mono: false,
        }
    }
    pub fn strong(s: impl Into<String>) -> Self {
        Cell::Text {
            text: s.into(),
            color: None,
            strong: true,
            mono: false,
        }
    }
    pub fn muted(s: impl Into<String>) -> Self {
        Cell::Text {
            text: s.into(),
            color: Some(Color32::PLACEHOLDER),
            strong: false,
            mono: false,
        }
    }
    pub fn mono(s: impl Into<String>) -> Self {
        Cell::Text {
            text: s.into(),
            color: None,
            strong: false,
            mono: true,
        }
    }
    pub fn colored(s: impl Into<String>, c: Color32) -> Self {
        Cell::Text {
            text: s.into(),
            color: Some(c),
            strong: false,
            mono: false,
        }
    }
    pub fn button(s: impl Into<String>, enabled: bool) -> Self {
        Cell::Button {
            text: s.into(),
            enabled,
        }
    }
}

fn widths(total: f32, cols: &[Col]) -> Vec<f32> {
    let fixed: f32 = cols.iter().map(|c| c.width).sum();
    let flex = cols.iter().filter(|c| c.width == 0.0).count().max(1) as f32;
    let rest = ((total - fixed) / flex).max(120.0);
    cols.iter()
        .map(|c| if c.width == 0.0 { rest } else { c.width })
        .collect()
}

fn cell_rects(row: Rect, w: &[f32]) -> Vec<Rect> {
    let mut x = row.left();
    w.iter()
        .map(|cw| {
            let r = Rect::from_min_size(pos2(x, row.top()), vec2(*cw, row.height()));
            x += cw;
            r.shrink2(vec2(8.0, 0.0))
        })
        .collect()
}

/// Cabeçalho de tabela. `sorted` = (coluna, decrescente). Devolve a coluna clicada.
pub fn table_head(ui: &mut Ui, cols: &[Col], sorted: Option<(usize, bool)>, sortable: bool) -> Option<usize> {
    let k = t(ui);
    let w = widths(ui.available_width(), cols);
    let (row, _) = ui.allocate_exact_size(vec2(w.iter().sum(), 30.0), Sense::hover());
    let mut clicked = None;
    for (i, (c, r)) in cols.iter().zip(cell_rects(row, &w)).enumerate() {
        if c.label.is_empty() {
            continue;
        }
        let active = sorted.map(|(s, _)| s == i).unwrap_or(false);
        let resp = ui.interact(
            r,
            ui.scope_id().with(("th", i, c.label)),
            if sortable { Sense::click() } else { Sense::hover() },
        );
        let color = if active || (sortable && resp.hovered()) {
            k.text
        } else {
            k.muted
        };
        let g = ui.painter().layout_no_wrap(c.label.into(), font_semi(12.0), color);
        let gw = g.size().x;
        let gx = if c.right { r.right() - gw } else { r.left() };
        let gy = r.center().y - g.size().y / 2.0;
        ui.painter().galley(pos2(gx, gy), g, color);
        if active {
            let desc = sorted.map(|(_, d)| d).unwrap_or(true);
            let ax = if c.right { gx - 9.0 } else { gx + gw + 5.0 };
            let cy = r.center().y;
            let pts = if desc {
                vec![pos2(ax, cy - 2.0), pos2(ax + 6.0, cy - 2.0), pos2(ax + 3.0, cy + 2.0)]
            } else {
                vec![pos2(ax, cy + 2.0), pos2(ax + 6.0, cy + 2.0), pos2(ax + 3.0, cy - 2.0)]
            };
            ui.painter().add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        if sortable && resp.clicked() {
            clicked = Some(i);
        }
        if sortable && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
    }
    ui.painter().line_segment(
        [
            pos2(row.left(), row.bottom() - 0.5),
            pos2(row.right(), row.bottom() - 0.5),
        ],
        Stroke::new(1.0, k.border),
    );
    clicked
}

/// Linha de tabela com realce ao passar o mouse. Devolve (resposta, botão clicado).
pub fn table_row(ui: &mut Ui, cols: &[Col], cells: Vec<Cell>) -> (Response, Option<usize>) {
    let k = t(ui);
    let w = widths(ui.available_width(), cols);
    let (row, resp) = ui.allocate_exact_size(vec2(w.iter().sum(), 36.0), Sense::click());
    let mut btn = None;
    if !ui.is_rect_visible(row) {
        return (resp, None);
    }
    if resp.hovered() {
        ui.painter().rect_filled(row, 6.0, k.raised);
    } else {
        ui.painter().line_segment(
            [
                pos2(row.left() + 8.0, row.bottom() - 0.5),
                pos2(row.right() - 8.0, row.bottom() - 0.5),
            ],
            Stroke::new(1.0, k.border.gamma_multiply(0.6)),
        );
    }
    for (i, ((c, r), cell)) in cols.iter().zip(cell_rects(row, &w)).zip(cells).enumerate() {
        match cell {
            Cell::Text {
                text,
                color,
                strong,
                mono,
            } => {
                let color = match color {
                    Some(Color32::PLACEHOLDER) => k.muted,
                    Some(c) => c,
                    None => k.text,
                };
                let f = if mono {
                    egui::FontId::monospace(12.5)
                } else if strong {
                    font_semi(13.5)
                } else {
                    font(13.5)
                };
                let mut job = egui::text::LayoutJob::single_section(text, egui::TextFormat::simple(f, color));
                job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
                let g = ui.painter().layout_job(job);
                let x = if c.right { r.right() - g.size().x } else { r.left() };
                ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g, color);
            }
            Cell::App { icon, text, color } => {
                let color = color.unwrap_or(k.text);
                const ICON: f32 = 18.0;
                const GAP: f32 = 10.0;
                if let Some(id) = icon {
                    let ir = Rect::from_min_size(pos2(r.left(), r.center().y - ICON / 2.0), vec2(ICON, ICON));
                    ui.painter().image(
                        id,
                        ir,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                let tw = (r.width() - ICON - GAP).max(0.0);
                let mut job = egui::text::LayoutJob::single_section(
                    text,
                    egui::TextFormat::simple(
                        if icon.is_some() || color == k.text {
                            font_semi(13.5)
                        } else {
                            font(13.5)
                        },
                        color,
                    ),
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(tw);
                let g = ui.painter().layout_job(job);
                ui.painter()
                    .galley(pos2(r.left() + ICON + GAP, r.center().y - g.size().y / 2.0), g, color);
            }
            Cell::Bar { frac, color, text } => {
                let g = ui.painter().layout_no_wrap(text, font(13.0), k.text);
                // A barra ocupa só o espaço que sobra à esquerda do texto, nunca por baixo dele.
                let tw = g.size().x;
                ui.painter()
                    .galley(pos2(r.right() - tw, r.center().y - g.size().y / 2.0), g, k.text);
                let br = Rect::from_min_max(
                    pos2(r.left(), r.center().y - 3.0),
                    pos2(r.right() - tw - 12.0, r.center().y + 3.0),
                );
                if br.width() > 20.0 {
                    paint_bar(ui, br, frac, color, k.raised);
                }
            }
            Cell::Button { text, enabled } => {
                let b = Btn::secondary(text).small().enabled(enabled);
                let bw = ui
                    .painter()
                    .layout_no_wrap(b.text.clone(), font_semi(12.5), k.text)
                    .size()
                    .x
                    + 20.0;
                let br = Rect::from_min_size(pos2(r.right() - bw, r.center().y - 13.0), vec2(bw, 26.0));
                if ui.put(br, b).clicked() {
                    btn = Some(i);
                }
            }
            Cell::Empty => {}
        }
    }
    (resp, btn)
}

/// Pares rótulo/valor alinhados (valor à direita).
pub fn kv(ui: &mut Ui, rows: &[(&str, String)]) {
    let k = t(ui);
    for (i, (label, value)) in rows.iter().enumerate() {
        if i > 0 {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(r, 0.0, k.border.gamma_multiply(0.6));
        }
        ui.horizontal(|ui| {
            ui.set_min_height(30.0);
            ui.label(RichText::new(*label).font(font(13.5)).color(k.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(value).font(font(13.5)).color(k.text));
            });
        });
    }
}
