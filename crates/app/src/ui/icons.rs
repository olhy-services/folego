//! Ícones de traço desenhados com o painter (16 px, traço 1,5 px).

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Overview,
    Processes,
    Memory,
    Disk,
    Hardware,
    Cleanup,
    Tuning,
    Network,
    Lock,
    Info,
    Warn,
    Crit,
    Ok,
    /// Recolher a barra lateral (seta para a esquerda).
    NavCollapse,
    /// Expandir a barra lateral (seta para a direita).
    NavExpand,
}

pub fn show(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint(ui.painter(), rect, icon, color);
    resp
}

pub fn paint(p: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width() / 16.0;
    let o = rect.min;
    let at = |x: f32, y: f32| -> Pos2 { pos2(o.x + x * s, o.y + y * s) };
    let st = Stroke::new(1.5 * s.max(0.9), color);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at(x0, y0), at(x1, y1));
    match icon {
        Icon::Overview => {
            for (x, y) in [(2.0, 2.0), (9.0, 2.0), (2.0, 9.0), (9.0, 9.0)] {
                p.rect_stroke(r(x, y, x + 5.0, y + 5.0), 1.5 * s, st, egui::StrokeKind::Inside);
            }
        }
        Icon::Processes => {
            for y in [4.0, 8.0, 12.0] {
                p.circle_filled(at(3.0, y), 1.1 * s, color);
                p.line_segment([at(6.0, y), at(14.0, y)], st);
            }
        }
        Icon::Memory => {
            p.rect_stroke(r(2.0, 4.5, 14.0, 11.5), 1.5 * s, st, egui::StrokeKind::Inside);
            for x in [5.0, 8.0, 11.0] {
                p.line_segment([at(x, 11.5), at(x, 14.0)], st);
                p.line_segment([at(x, 7.0), at(x, 9.0)], st);
            }
        }
        Icon::Disk => {
            p.rect_stroke(r(2.0, 3.0, 14.0, 13.0), 2.0 * s, st, egui::StrokeKind::Inside);
            p.line_segment([at(2.0, 9.0), at(14.0, 9.0)], st);
            p.circle_filled(at(11.0, 11.0), 1.0 * s, color);
        }
        Icon::Hardware => {
            p.rect_stroke(r(4.0, 4.0, 12.0, 12.0), 1.5 * s, st, egui::StrokeKind::Inside);
            p.rect_stroke(r(6.5, 6.5, 9.5, 9.5), 0.5 * s, st, egui::StrokeKind::Inside);
            for k in [6.0, 10.0] {
                p.line_segment([at(k, 1.5), at(k, 4.0)], st);
                p.line_segment([at(k, 12.0), at(k, 14.5)], st);
                p.line_segment([at(1.5, k), at(4.0, k)], st);
                p.line_segment([at(12.0, k), at(14.5, k)], st);
            }
        }
        Icon::Cleanup => {
            p.line_segment([at(2.5, 4.0), at(13.5, 4.0)], st);
            p.line_segment([at(6.0, 4.0), at(6.5, 2.0)], st);
            p.line_segment([at(6.5, 2.0), at(9.5, 2.0)], st);
            p.line_segment([at(9.5, 2.0), at(10.0, 4.0)], st);
            p.add(Shape::line(
                vec![at(4.0, 4.0), at(4.8, 14.0), at(11.2, 14.0), at(12.0, 4.0)],
                st,
            ));
            p.line_segment([at(7.0, 7.0), at(7.0, 11.5)], st);
            p.line_segment([at(9.0, 7.0), at(9.0, 11.5)], st);
        }
        Icon::Tuning => {
            for (y, k) in [(4.0, 10.0), (8.0, 5.0), (12.0, 9.0)] {
                p.line_segment([at(2.0, y), at(14.0, y)], st);
                p.circle_filled(at(k, y), 2.0 * s, color);
            }
        }
        Icon::Network => {
            for (rad, k) in [(10.5f32, 0), (7.0, 1), (3.5, 2)] {
                let _ = k;
                let arc: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let a = std::f32::consts::PI * (0.25 + 0.5 * i as f32 / 16.0);
                        at(8.0 + rad * a.cos(), 14.0 - rad * a.sin())
                    })
                    .collect();
                p.add(Shape::line(arc, st));
            }
            p.circle_filled(at(8.0, 13.2), 1.2 * s, color);
        }
        Icon::Lock => {
            p.rect_stroke(r(3.0, 7.0, 13.0, 14.0), 2.0 * s, st, egui::StrokeKind::Inside);
            let arc: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (i as f32 / 16.0);
                    at(8.0 - 3.0 * a.cos(), 7.0 - 3.5 * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, st));
            p.circle_filled(at(8.0, 10.5), 1.1 * s, color);
        }
        Icon::Info | Icon::Ok | Icon::Crit => {
            p.circle_stroke(at(8.0, 8.0), 6.3 * s, st);
            match icon {
                Icon::Info => {
                    p.line_segment([at(8.0, 7.3), at(8.0, 11.0)], st);
                    p.circle_filled(at(8.0, 5.0), 0.95 * s, color);
                }
                Icon::Ok => {
                    p.add(Shape::line(vec![at(5.3, 8.2), at(7.3, 10.2), at(10.9, 6.2)], st));
                }
                _ => {
                    p.line_segment([at(8.0, 4.6), at(8.0, 8.8)], st);
                    p.circle_filled(at(8.0, 11.2), 0.95 * s, color);
                }
            }
        }
        Icon::NavCollapse | Icon::NavExpand => {
            p.rect_stroke(r(2.0, 3.0, 14.0, 13.0), 2.0 * s, st, egui::StrokeKind::Inside);
            p.line_segment([at(6.0, 3.0), at(6.0, 13.0)], st);
            let pts = if icon == Icon::NavCollapse {
                vec![at(11.0, 6.0), at(9.0, 8.0), at(11.0, 10.0)]
            } else {
                vec![at(9.0, 6.0), at(11.0, 8.0), at(9.0, 10.0)]
            };
            p.add(Shape::line(pts, st));
        }
        Icon::Warn => {
            p.add(Shape::closed_line(
                vec![at(8.0, 2.0), at(14.5, 13.5), at(1.5, 13.5)],
                st,
            ));
            p.line_segment([at(8.0, 6.3), at(8.0, 9.5)], st);
            p.circle_filled(at(8.0, 11.5), 0.9 * s, color);
        }
    }
}
