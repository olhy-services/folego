//! Visão geral: seis métricas com gráfico, diagnóstico, caminho da memória e
//! quem mais usa memória.

use super::theme::{font, t};
use super::widgets::{self, col, Cell, Col};
use super::{icons::Icon, status_pill, FolegoApp, Tab, View};
use eframe::egui::{self, vec2, RichText};
use folego_core::diagnose::Hint;
use folego_core::format::{bytes, decimal, duration, rate};
use folego_core::procfs::SwapKind;

fn hint_label(h: Hint) -> &'static str {
    match h {
        Hint::ApplyAiPreset => "Aplicar preset",
        Hint::OpenProcesses => "Ver processos",
        Hint::OpenCleanup => "Abrir limpeza",
        Hint::OpenHardware => "Ver hardware",
        Hint::OpenTuning => "Abrir ajustes",
    }
}

/// "7,4 GiB" → ("7,4", "GiB").
fn split_unit(s: String) -> (String, String) {
    match s.rsplit_once(' ') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (s, String::new()),
    }
}

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    widgets::page_header(
        ui,
        "Visão geral",
        &format!(
            "Ligado há {} · {} processos",
            duration(s.uptime as u64),
            s.process_count
        ),
        |ui| status_pill(ui, v),
    );

    if s.mem.total == 0 {
        widgets::loading(ui, "Lendo as primeiras medidas…");
        return;
    }

    // ------------------------------------------------ métricas
    let h = &v.hist;
    let cpu: Vec<f64> = h.iter().map(|p| p.cpu).collect();
    let mem: Vec<f64> = h.iter().map(|p| p.mem_used as f64).collect();
    let swap: Vec<f64> = h.iter().map(|p| p.swap_used as f64).collect();
    let disk: Vec<f64> = h.iter().map(|p| p.disk_write).collect();
    let temp: Vec<f64> = h.iter().map(|p| p.cpu_temp.unwrap_or(0.0)).collect();
    let gpu: Vec<f64> = h.iter().map(|p| p.gpu.unwrap_or(0.0)).collect();

    let (mem_v, mem_u) = split_unit(bytes(s.mem.used()));
    let (swap_v, swap_u) = split_unit(bytes(s.mem.swap_used()));
    let disk_now: f64 = s.disks.iter().map(|d| d.write_rate).sum();
    let (ssd_v, ssd_u) = split_unit(bytes(s.ssd_written_since_boot()));
    let swap_io = s.swap_in_rate + s.swap_out_rate;
    let gpu_busy = s.gpus.iter().filter_map(|g| g.busy).reduce(f64::max);
    let gpu_name = s.gpus.first().map(|g| g.gpu.name.clone()).unwrap_or_default();

    struct Tile {
        color: egui::Color32,
        label: &'static str,
        value: String,
        unit: String,
        sub: String,
        values: Vec<f64>,
        max: f64,
        tab: Tab,
    }
    let tiles = [
        Tile {
            color: k.cpu,
            label: "CPU",
            value: format!("{:.0}", s.cpu_total),
            unit: "%".into(),
            sub: format!("carga {} · {} núcleos", decimal(s.load.0, 2), s.cpu_cores.len()),
            values: cpu,
            max: 100.0,
            tab: Tab::Hardware,
        },
        Tile {
            color: k.mem,
            label: "Memória",
            value: mem_v,
            unit: mem_u,
            sub: format!("de {} · {} disponível", bytes(s.mem.total), bytes(s.mem.available)),
            values: mem,
            max: s.mem.total as f64,
            tab: Tab::Memory,
        },
        Tile {
            color: k.swap,
            label: "Swap",
            value: swap_v,
            unit: swap_u,
            sub: if swap_io > 1024.0 {
                format!("de {} · movendo {}", bytes(s.mem.swap_total), rate(swap_io))
            } else {
                format!("de {} · parado", bytes(s.mem.swap_total))
            },
            values: swap,
            max: s.mem.swap_total as f64,
            tab: Tab::Memory,
        },
        Tile {
            color: k.disk,
            label: "SSD gravado desde o boot",
            value: ssd_v,
            unit: ssd_u,
            sub: format!("agora {}", rate(disk_now)),
            values: disk,
            max: 0.0,
            tab: Tab::Disk,
        },
        Tile {
            color: k.temp,
            label: "Temperatura da CPU",
            value: s.cpu_temp.map(|t| format!("{t:.0}")).unwrap_or_else(|| "—".into()),
            unit: if s.cpu_temp.is_some() {
                "°C".into()
            } else {
                String::new()
            },
            sub: if s.throttle_since_start > 0 {
                format!("{} freadas por calor nesta sessão", s.throttle_since_start)
            } else {
                "sem freadas por calor nesta sessão".into()
            },
            values: temp,
            max: 105.0,
            tab: Tab::Hardware,
        },
        Tile {
            color: k.gpu,
            label: "GPU",
            value: gpu_busy.map(|g| format!("{g:.0}")).unwrap_or_else(|| "—".into()),
            unit: if gpu_busy.is_some() { "%".into() } else { String::new() },
            sub: gpu_name,
            values: gpu,
            max: 100.0,
            tab: Tab::Hardware,
        },
    ];

    let w = ui.available_width();
    let cols = if w >= 900.0 { 3 } else { 2 };
    let gap = 12.0;
    let tile_w = ((w - gap * (cols - 1) as f32) / cols as f32).floor();
    for row in tiles.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for tile in row {
                let r = widgets::metric_tile(
                    ui,
                    tile_w,
                    tile.color,
                    tile.label,
                    &tile.value,
                    &tile.unit,
                    &tile.sub,
                    &tile.values,
                    tile.max,
                );
                if r.clicked() {
                    app.tab = tile.tab;
                }
            }
        });
        ui.add_space(gap - ui.spacing().item_spacing.y);
    }
    ui.add_space(12.0);

    // ------------------------------------------------ diagnóstico + memória
    let mut follow = None;
    widgets::two_cols(
        ui,
        0.58,
        |ui| {
            widgets::panel(ui, "Diagnóstico", |ui| {
                if v.alerts.is_empty() {
                    ui.add_space(4.0);
                    widgets::empty_state(
                        ui,
                        Icon::Ok,
                        "Nada de errado por aqui",
                        "Memória, swap, disco e temperatura estão dentro do esperado.",
                        k.ok,
                    );
                    ui.add_space(4.0);
                }
                for (i, a) in v.alerts.iter().enumerate() {
                    if widgets::issue_row(ui, a, a.hint.map(hint_label), i == 0) {
                        follow = a.hint;
                    }
                }
            });
        },
        |ui| {
            widgets::panel(ui, "Caminho da memória", |ui| memory_path(ui, v));
        },
    );
    if let Some(hint) = follow {
        app.follow_hint(hint, v);
    }

    // ------------------------------------------------ top apps
    widgets::panel_with(
        ui,
        "Quem mais usa memória",
        |ui| {
            if ui.add(widgets::Btn::ghost("Ver todos").small()).clicked() {
                app.tab = Tab::Processes;
            }
        },
        |ui| {
            const COLS: [Col; 5] = [
                col("App", 0.0, false),
                col("Memória + swap", 260.0, true),
                col("Swap", 90.0, true),
                col("CPU", 70.0, true),
                col("Proc.", 60.0, true),
            ];
            widgets::table_head(ui, &COLS, None, false);
            let max = s.apps.first().map(|a| a.rss_anon + a.swap).unwrap_or(1).max(1);
            for a in s.apps.iter().filter(|a| a.key != "kernel").take(8) {
                widgets::table_row(
                    ui,
                    &COLS,
                    vec![
                        Cell::app(app.icons.get(ui.ctx(), &a.key), a.key.clone()),
                        Cell::Bar {
                            frac: (a.rss_anon + a.swap) as f32 / max as f32,
                            color: k.mem,
                            text: bytes(a.rss_anon + a.swap),
                        },
                        if a.swap > 0 {
                            Cell::t(bytes(a.swap))
                        } else {
                            Cell::muted("—")
                        },
                        Cell::t(format!("{:.0}%", a.cpu)),
                        Cell::muted(a.count.to_string()),
                    ],
                );
            }
        },
    );
}

/// RAM → zram → swapfile, com quanto cada degrau guarda.
fn memory_path(ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    let ram_frac = s.mem.used() as f32 / s.mem.total.max(1) as f32;
    step(
        ui,
        "RAM",
        &format!("{} de {}", bytes(s.mem.used()), bytes(s.mem.total)),
        "memória rápida, usada primeiro",
        ram_frac,
        widgets::level(&k, ram_frac, k.mem),
    );
    let mut swaps: Vec<_> = s.swaps.iter().collect();
    swaps.sort_by_key(|w| std::cmp::Reverse(w.priority));
    if swaps.is_empty() {
        connector(ui);
        widgets::empty_state(
            ui,
            Icon::Warn,
            "Sem swap",
            "Quando a RAM acabar, o kernel mata apps.",
            k.warn,
        );
    }
    for sw in swaps {
        connector(ui);
        let frac = sw.used as f32 / sw.size.max(1) as f32;
        match sw.kind {
            SwapKind::Zram => {
                let z = s.zram.iter().find(|z| sw.name.ends_with(&z.name));
                let detail = match z.and_then(|z| z.mm.ratio().map(|r| (z, r))) {
                    Some((z, r)) => format!(
                        "ocupa {} de RAM · comprime {}× · {}",
                        bytes(z.mm.mem_used_total),
                        decimal(r, 1),
                        z.algorithm.clone().unwrap_or_default()
                    ),
                    None => "RAM comprimida, ainda vazia".into(),
                };
                step(
                    ui,
                    "zram",
                    &format!("{} de {}", bytes(sw.used), bytes(sw.size)),
                    &detail,
                    frac,
                    k.swap,
                );
            }
            _ => {
                let label = if sw.kind == SwapKind::File {
                    "swapfile"
                } else {
                    "partição"
                };
                step(
                    ui,
                    label,
                    &format!("{} de {}", bytes(sw.used), bytes(sw.size)),
                    &format!("no SSD · prioridade {}", sw.priority),
                    frac,
                    k.disk,
                );
            }
        }
    }
}

fn step(ui: &mut egui::Ui, name: &str, value: &str, detail: &str, frac: f32, color: egui::Color32) {
    let k = t(ui);
    ui.horizontal(|ui| {
        ui.label(widgets::semi(name, 13.5).color(k.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).font(font(13.0)).color(k.text));
        });
    });
    ui.add_space(-3.0);
    widgets::bar(ui, frac, color, 6.0);
    ui.add_space(-2.0);
    ui.label(RichText::new(detail).font(font(12.0)).color(k.muted));
}

fn connector(ui: &mut egui::Ui) {
    let k = t(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), egui::Sense::hover());
    let x = r.left() + 4.0;
    ui.painter().line_segment(
        [egui::pos2(x, r.top()), egui::pos2(x, r.bottom() - 3.0)],
        egui::Stroke::new(1.0, k.border_strong),
    );
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x - 3.0, r.bottom() - 5.0),
            egui::pos2(x + 3.0, r.bottom() - 5.0),
            egui::pos2(x, r.bottom() - 1.0),
        ],
        k.border_strong,
        egui::Stroke::NONE,
    ));
}
