//! Memória e swap: RAM, dispositivos de swap, zram e parâmetros do kernel.

use super::theme::{font, t};
use super::widgets::{self, col, Cell, Col};
use super::{FolegoApp, View};
use eframe::egui::{self, vec2, RichText};
use folego_core::format::{bytes, decimal, rate};
use folego_core::procfs::SwapKind;

pub fn show(_app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    let m = &s.mem;
    widgets::page_header(
        ui,
        "Memória e swap",
        "Swap cheio e parado é normal: são páginas ociosas. Lento é swap com atividade alta e contínua.",
        |_| {},
    );
    if m.total == 0 {
        widgets::loading(ui, "Lendo a memória…");
        return;
    }

    widgets::two_cols(
        ui,
        0.5,
        |ui| {
            widgets::panel(ui, "RAM", |ui| {
                let frac = m.used() as f32 / m.total.max(1) as f32;
                widgets::meter_row(
                    ui,
                    "Em uso",
                    &format!("{} de {}", bytes(m.used()), bytes(m.total)),
                    frac,
                    widgets::level(&k, frac, k.mem),
                );
                widgets::kv(
                    ui,
                    &[
                        ("Disponível para apps novos", bytes(m.available)),
                        ("Cache de arquivos (sai sob demanda)", bytes(m.cached + m.buffers)),
                        ("Compartilhada (tmpfs, GPU integrada)", bytes(m.shmem)),
                        ("Esperando gravação no disco", bytes(m.dirty)),
                    ],
                );
            });
        },
        |ui| {
            widgets::panel(ui, "Atividade do swap", |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("lendo {}", rate(s.swap_in_rate)))
                            .font(font(13.0))
                            .color(k.text),
                    );
                    ui.label(RichText::new("·").color(k.faint));
                    ui.label(
                        RichText::new(format!("gravando {}", rate(s.swap_out_rate)))
                            .font(font(13.0))
                            .color(k.text),
                    );
                });
                ui.add_space(6.0);
                let vals: Vec<f64> = v.hist.iter().map(|p| p.swap_in + p.swap_out).collect();
                widgets::area_chart(ui, &vals, 0.0, vec2(ui.available_width(), 92.0), k.swap);
                ui.add_space(4.0);
                widgets::note(ui, "Últimos 5 minutos. Picos curtos ao abrir apps são esperados.");
            });
        },
    );

    widgets::panel(ui, "Dispositivos de swap", |ui| {
        const COLS: [Col; 5] = [
            col("Dispositivo", 0.0, false),
            col("Tipo", 150.0, false),
            col("Uso", 260.0, true),
            col("Prioridade", 96.0, true),
            col("", 0.0, false),
        ];
        widgets::table_head(ui, &COLS, None, false);
        if s.swaps.is_empty() {
            ui.add_space(8.0);
            ui.label(widgets::muted(ui, "Nenhum swap ativo."));
        }
        for sw in &s.swaps {
            let (kind, color, note) = match sw.kind {
                SwapKind::Zram => (
                    "zram (RAM comprimida)",
                    k.swap,
                    "usada primeiro quando tem a maior prioridade",
                ),
                SwapKind::File => ("arquivo no SSD", k.disk, "reserva em disco"),
                SwapKind::Partition => ("partição", k.disk, "reserva em disco"),
            };
            widgets::table_row(
                ui,
                &COLS,
                vec![
                    Cell::strong(&sw.name),
                    Cell::t(kind),
                    Cell::Bar {
                        frac: sw.used as f32 / sw.size.max(1) as f32,
                        color,
                        text: format!("{} / {}", bytes(sw.used), bytes(sw.size)),
                    },
                    Cell::t(sw.priority.to_string()),
                    Cell::muted(note),
                ],
            );
        }
    });

    for z in &s.zram {
        widgets::panel(ui, &format!("Compressão da zram ({})", z.name), |ui| {
            let ratio = z.mm.ratio();
            ui.horizontal(|ui| {
                ui.label(
                    widgets::semi(
                        ratio
                            .map(|r| format!("{}×", decimal(r, 2)))
                            .unwrap_or_else(|| "—".into()),
                        28.0,
                    )
                    .color(k.text),
                );
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("compressão real").font(font(12.5)).color(k.muted));
                    if ratio.is_some() {
                        ui.label(
                            RichText::new(format!(
                                "{} de RAM economizados",
                                bytes(z.mm.orig_data_size.saturating_sub(z.mm.mem_used_total))
                            ))
                            .font(font(12.5))
                            .color(k.ok),
                        );
                    }
                });
            });
            ui.add_space(8.0);
            widgets::kv(
                ui,
                &[
                    ("Algoritmo", z.algorithm.clone().unwrap_or_else(|| "?".into())),
                    ("Tamanho máximo (antes de comprimir)", bytes(z.disksize)),
                    ("Dados guardados", bytes(z.mm.orig_data_size)),
                    ("Depois de comprimir", bytes(z.mm.compr_data_size)),
                    ("RAM realmente usada", bytes(z.mm.mem_used_total)),
                    ("Páginas zeradas (custam nada)", z.mm.same_pages.to_string()),
                ],
            );
        });
    }

    widgets::panel(ui, "Parâmetros do kernel", |ui| {
        const COLS: [Col; 3] = [
            col("Parâmetro", 220.0, false),
            col("Valor", 80.0, true),
            col("O que faz", 0.0, false),
        ];
        widgets::table_head(ui, &COLS, None, false);
        for (key, val) in &s.sysctl {
            let what = match key.as_str() {
                "vm.swappiness" => "quanto o kernel prefere mandar páginas ociosas ao swap (com zram: 100 a 180)",
                "vm.page-cluster" => "páginas lidas de uma vez do swap (com zram: 0)",
                "vm.watermark_boost_factor" => "reserva extra depois de fragmentar (0 evita reclaim agressivo)",
                "vm.vfs_cache_pressure" => "quanto o kernel libera o cache de pastas e inodes",
                _ => "",
            };
            widgets::table_row(
                ui,
                &COLS,
                vec![
                    Cell::mono(key),
                    Cell::strong(val.map(|x| x.to_string()).unwrap_or_else(|| "?".into())),
                    Cell::muted(what),
                ],
            );
        }
    });
}
