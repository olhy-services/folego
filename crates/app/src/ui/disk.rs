//! Disco: espaço, gravação por disco e por app, logs que crescem.

use super::theme::{font, t};
use super::widgets::{self, col, Cell, Col};
use super::{FolegoApp, View};
use eframe::egui::{self, vec2, RichText};
use folego_core::format::{bytes, rate};

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    widgets::page_header(
        ui,
        "Disco",
        "Quanto o SSD está gravando e quem grava. Gravação contínua desgasta o SSD.",
        |_| {},
    );

    widgets::two_cols(
        ui,
        0.5,
        |ui| {
            widgets::panel(ui, "Espaço no sistema (/)", |ui| {
                if let Some((free, total)) = s.root_fs {
                    let used = total.saturating_sub(free);
                    let frac = used as f32 / total.max(1) as f32;
                    widgets::meter_row(
                        ui,
                        &format!("{} livres", bytes(free)),
                        &format!("{} de {}", bytes(used), bytes(total)),
                        frac,
                        widgets::level(&k, frac, k.disk),
                    );
                } else {
                    ui.label(widgets::muted(ui, "Não consegui medir a partição /."));
                }
                let days = (s.uptime / 86400.0).max(1.0 / 24.0);
                widgets::kv(
                    ui,
                    &[
                        ("Gravado no SSD desde o boot", bytes(s.ssd_written_since_boot())),
                        (
                            "Média por dia ligado",
                            bytes((s.ssd_written_since_boot() as f64 / days) as u64),
                        ),
                    ],
                );
                ui.add_space(4.0);
                widgets::note(
                    ui,
                    "Referência: um SSD de 256 GB costuma aguentar 150 TB ou mais gravados.",
                );
            });
        },
        |ui| {
            widgets::panel(ui, "Gravação agora", |ui| {
                let now: f64 = s.disks.iter().map(|d| d.write_rate).sum();
                ui.label(
                    RichText::new(rate(now))
                        .font(super::theme::font_semi(22.0))
                        .color(k.text),
                );
                ui.add_space(4.0);
                let vals: Vec<f64> = v.hist.iter().map(|p| p.disk_write).collect();
                widgets::area_chart(ui, &vals, 0.0, vec2(ui.available_width(), 96.0), k.disk);
            });
        },
    );

    widgets::panel(ui, "Discos", |ui| {
        const COLS: [Col; 5] = [
            col("Disco", 0.0, false),
            col("Lendo", 100.0, true),
            col("Gravando", 100.0, true),
            col("Gravado (boot)", 120.0, true),
            col("Lido (boot)", 110.0, true),
        ];
        widgets::table_head(ui, &COLS, None, false);
        for d in &s.disks {
            let kind = if d.disk.rotational { "HD" } else { "SSD" };
            let name = if d.disk.model.is_empty() {
                format!("{} · {kind}", d.disk.name)
            } else {
                format!("{} · {kind} · {}", d.disk.name, d.disk.model)
            };
            widgets::table_row(
                ui,
                &COLS,
                vec![
                    Cell::strong(name),
                    Cell::t(rate(d.read_rate)),
                    Cell::t(rate(d.write_rate)),
                    Cell::strong(bytes(d.disk.stat.write_bytes)),
                    Cell::t(bytes(d.disk.stat.read_bytes)),
                ],
            );
        }
    });

    widgets::panel(ui, "Quem mais grava", |ui| {
        let mut apps: Vec<_> = s
            .apps
            .iter()
            .filter(|a| a.written_session > 0 || a.written_lifetime > 0)
            .collect();
        apps.sort_by(|a, b| {
            b.written_session
                .cmp(&a.written_session)
                .then(b.written_lifetime.cmp(&a.written_lifetime))
        });
        const COLS: [Col; 4] = [
            col("App", 0.0, false),
            col("Agora", 100.0, true),
            col("Desde que o fôlego abriu", 190.0, true),
            col("Desde que o app abriu", 170.0, true),
        ];
        widgets::table_head(ui, &COLS, None, false);
        if apps.is_empty() {
            ui.add_space(8.0);
            ui.label(widgets::muted(ui, "Ninguém gravou nada ainda."));
        }
        for a in apps.iter().take(15) {
            widgets::table_row(
                ui,
                &COLS,
                vec![
                    Cell::app(app.icons.get(ui.ctx(), &a.key), a.key.clone()),
                    if a.write_rate >= 1.0 {
                        Cell::t(rate(a.write_rate))
                    } else {
                        Cell::muted("0 B/s")
                    },
                    Cell::t(bytes(a.written_session)),
                    Cell::t(bytes(a.written_lifetime)),
                ],
            );
        }
        if s.unattributed_write_rate > 0.0 {
            ui.add_space(6.0);
            widgets::note(
                ui,
                format!(
                    "Sem dono agora: {} (kernel, journal, swap ou outros usuários).",
                    rate(s.unattributed_write_rate)
                ),
            );
        }
    });

    widgets::panel(ui, "Logs do sistema", |ui| {
        if s.logs.is_empty() {
            widgets::loading(ui, "Medindo o crescimento dos logs…");
            return;
        }
        const COLS: [Col; 3] = [
            col("Arquivo", 0.0, false),
            col("Tamanho", 110.0, true),
            col("Crescendo", 120.0, true),
        ];
        widgets::table_head(ui, &COLS, None, false);
        for l in &s.logs {
            let per_min = l.growth * 60.0;
            let growth = format!("+{}/min", bytes(per_min as u64));
            widgets::table_row(
                ui,
                &COLS,
                vec![
                    Cell::mono(&l.path),
                    Cell::t(bytes(l.size)),
                    if per_min > 2.0 * 1024.0 * 1024.0 {
                        Cell::colored(growth, k.warn)
                    } else {
                        Cell::muted(growth)
                    },
                ],
            );
        }
        let _ = font;
    });
}
