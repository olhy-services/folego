//! Limpeza: Docker (via API) e caches de desenvolvimento, sempre com prévia
//! do tamanho e confirmação.

use super::theme::t;
use super::widgets::{self, col, Btn, Cell, Col};
use super::{Confirm, FolegoApp, View};
use eframe::egui;
use folego_core::caches::Cleaner;
use folego_core::format::bytes;

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let reclaim_docker = v
        .docker
        .as_ref()
        .and_then(|d| d.as_ref().ok())
        .map(|d| d.reclaimable())
        .unwrap_or(0);
    let reclaim_caches: u64 = v
        .caches
        .as_ref()
        .map(|c| {
            c.iter()
                .filter(|c| !matches!(c.cleaner, Cleaner::None))
                .map(|c| c.size)
                .sum()
        })
        .unwrap_or(0);
    widgets::page_header(
        ui,
        "Limpeza",
        "Só coisas que voltam sozinhas quando precisar. Nada é apagado sem confirmação.",
        |ui| {
            if reclaim_docker + reclaim_caches > 0 {
                widgets::pill(
                    ui,
                    None,
                    &format!("{} recuperáveis", bytes(reclaim_docker + reclaim_caches)),
                    k.accent,
                );
            }
        },
    );
    let free = v.busy.is_none();

    widgets::panel_with(
        ui,
        "Docker",
        |ui| {
            if v.docker_scanning {
                ui.add(egui::Spinner::new().size(14.0).color(k.muted));
            } else if ui.add(Btn::ghost("Atualizar").small()).clicked() {
                app.app.refresh_docker();
            }
        },
        |ui| match &v.docker {
            None => widgets::loading(ui, "Perguntando ao Docker…"),
            Some(Err(e)) => widgets::empty_state(ui, super::icons::Icon::Info, "Docker indisponível", e, k.muted),
            Some(Ok(d)) => {
                const COLS: [Col; 4] = [
                    col("Tipo", 0.0, false),
                    col("Itens (em uso)", 130.0, true),
                    col("Tamanho", 110.0, true),
                    col("Recuperável", 120.0, true),
                ];
                widgets::table_head(ui, &COLS, None, false);
                for (name, c) in [
                    ("Imagens", &d.images),
                    ("Containers", &d.containers),
                    ("Volumes", &d.volumes),
                    ("Cache de build", &d.build_cache),
                ] {
                    widgets::table_row(
                        ui,
                        &COLS,
                        vec![
                            Cell::strong(name),
                            Cell::t(format!("{} ({})", c.count, c.active)),
                            Cell::t(bytes(c.size)),
                            if c.reclaimable > 0 {
                                Cell::strong(bytes(c.reclaimable))
                            } else {
                                Cell::muted("—")
                            },
                        ],
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            Btn::primary(format!("Limpar cache de build ({})", bytes(d.build_cache.reclaimable)))
                                .enabled(free && d.build_cache.reclaimable > 0),
                        )
                        .clicked()
                    {
                        app.confirm = Some(Confirm::DockerBuilderPrune(d.build_cache.reclaimable));
                    }
                    if ui.add(Btn::secondary("Apagar imagens órfãs").enabled(free)).clicked() {
                        app.confirm = Some(Confirm::DockerImagePrune(d.images.reclaimable));
                    }
                });
                ui.add_space(6.0);
                widgets::note(
                    ui,
                    "Volumes nunca são apagados pelo fôlego: podem guardar dados de banco. Tamanhos vêm da API do Docker, porque o du comum não enxerga /var/lib/docker.",
                );
            }
        },
    );

    widgets::panel_with(
        ui,
        "Caches de desenvolvimento",
        |ui| {
            if v.caches_scanning {
                ui.add(egui::Spinner::new().size(14.0).color(k.muted));
            } else if ui.add(Btn::ghost("Medir de novo").small()).clicked() {
                app.app.refresh_caches();
            }
        },
        |ui| {
            let Some(caches) = &v.caches else {
                widgets::loading(ui, "Medindo as pastas de cache…");
                return;
            };
            if caches.is_empty() {
                widgets::empty_state(
                    ui,
                    super::icons::Icon::Ok,
                    "Nenhum cache conhecido encontrado",
                    "",
                    k.ok,
                );
                return;
            }
            const COLS: [Col; 4] = [
                col("Cache", 170.0, false),
                col("Pasta", 0.0, false),
                col("Tamanho", 100.0, true),
                col("", 110.0, true),
            ];
            widgets::table_head(ui, &COLS, None, false);
            for c in caches {
                let action = match c.cleaner {
                    Cleaner::None => Cell::muted(if c.note.is_empty() {
                        "só informativo"
                    } else {
                        "ver nota"
                    }),
                    _ => Cell::button("Limpar…", free && c.size > 0),
                };
                let (resp, clicked) = widgets::table_row(
                    ui,
                    &COLS,
                    vec![
                        Cell::strong(&c.label),
                        Cell::mono(c.path.display().to_string()),
                        Cell::t(bytes(c.size)),
                        action,
                    ],
                );
                if !c.note.is_empty() {
                    resp.on_hover_text(&c.note);
                }
                if clicked.is_some() {
                    app.confirm = Some(Confirm::CleanCache(c.clone()));
                }
            }
        },
    );
}
