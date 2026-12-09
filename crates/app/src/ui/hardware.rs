//! Hardware: temperaturas, CPU por núcleo, ventoinha, GPU, bateria, RAM,
//! saúde do SSD e falhas registradas pelo kernel.

use super::icons::Icon;
use super::theme::{font, t};
use super::widgets::{self, col, Btn, Cell, Col};
use super::{Confirm, FolegoApp, View};
use crate::state::App;
use eframe::egui::{self, vec2, RichText};
use folego_core::format::{bytes, decimal, percent};
use folego_core::hardware::{self, CoolingControl, FaultKind};
use std::collections::BTreeMap;

fn store_hw_report(app: &App, data: &serde_json::Value) {
    let r = serde_json::from_value::<hardware::PrivilegedHwReport>(data.clone()).map_err(|e| e.to_string());
    app.lock().hw_report = Some(r);
}

fn row_label(ui: &mut egui::Ui, title: &str, value: &str) {
    let k = t(ui);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(font(13.5)).color(k.muted));
        ui.label(widgets::semi(value, 13.5).color(k.text));
    });
}

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    widgets::page_header(
        ui,
        "Hardware",
        "Temperatura, ventoinha, GPU, bateria, RAM, saúde do SSD e falhas.",
        |_| {},
    );

    widgets::two_cols(
        ui,
        0.5,
        |ui| {
            widgets::panel(ui, "Temperaturas", |ui| {
                if s.temps.is_empty() {
                    ui.label(widgets::muted(ui, "Nenhum sensor encontrado."));
                }
                const COLS: [Col; 3] = [
                    col("Sensor", 0.0, false),
                    col("Chip", 120.0, false),
                    col("Agora", 80.0, true),
                ];
                widgets::table_head(ui, &COLS, None, false);
                for tmp in &s.temps {
                    let limit = tmp.crit.unwrap_or(100.0);
                    let txt = format!("{:.0} °C", tmp.celsius);
                    let cell = if tmp.celsius >= limit - 10.0 {
                        Cell::colored(txt, k.crit)
                    } else if tmp.celsius >= limit - 25.0 {
                        Cell::colored(txt, k.warn)
                    } else {
                        Cell::t(txt)
                    };
                    widgets::table_row(ui, &COLS, vec![Cell::strong(&tmp.label), Cell::muted(&tmp.chip), cell]);
                }
                ui.add_space(10.0);
                ui.label(
                    RichText::new("CPU nos últimos 5 minutos")
                        .font(font(12.5))
                        .color(k.muted),
                );
                let vals: Vec<f64> = v.hist.iter().map(|p| p.cpu_temp.unwrap_or(0.0)).collect();
                widgets::area_chart(ui, &vals, 105.0, vec2(ui.available_width(), 64.0), k.temp);
            });
        },
        |ui| {
            widgets::panel(ui, "CPU por núcleo", |ui| {
                for (i, (u, f)) in s
                    .cpu_cores
                    .iter()
                    .zip(s.cpu_freqs.iter().chain(std::iter::repeat(&0)))
                    .enumerate()
                {
                    let frac = *u as f32 / 100.0;
                    widgets::meter_row(
                        ui,
                        &format!("Núcleo {i}"),
                        &format!("{u:.0}% · {f} MHz"),
                        frac,
                        widgets::level(&k, frac, k.cpu),
                    );
                }
                widgets::note(
                    ui,
                    format!(
                        "Frequência máxima {} MHz. Freadas por calor desde o boot: {} no núcleo, {} no pacote.",
                        s.cpu_max_freq.max(1),
                        s.throttle.core,
                        s.throttle.package
                    ),
                );
            });
        },
    );

    widgets::panel(ui, "Ventoinha e energia", |ui| {
        for f in &s.fans {
            row_label(ui, &f.label, &format!("{} RPM", f.rpm));
        }
        if s.fans.is_empty() {
            widgets::note(
                ui,
                "Este notebook não informa a rotação da ventoinha ao Linux: quem controla é o firmware.",
            );
            ui.add_space(6.0);
        }
        if v.cooling.is_empty() {
            widgets::note(
                ui,
                "O kernel não expõe controle de ventoinha nem perfil de energia neste modelo.",
            );
        }
        let free = v.busy.is_none();
        for c in &v.cooling {
            ui.add_space(6.0);
            match c {
                CoolingControl::IdeapadFanMode { current, .. } => {
                    ui.label(widgets::semi("Modo da ventoinha", 13.5).color(k.text));
                    let names: Vec<&str> = hardware::IDEAPAD_FAN_MODES.iter().map(|(_, n)| *n).collect();
                    let sel = hardware::IDEAPAD_FAN_MODES
                        .iter()
                        .position(|(val, _)| Some(*val) == *current);
                    ui.horizontal(|ui| {
                        if let Some(i) = widgets::segmented(ui, &names, sel, free) {
                            let (val, name) = hardware::IDEAPAD_FAN_MODES[i];
                            app.confirm = Some(Confirm::HwSet {
                                target: "fan_mode".into(),
                                value: val.to_string(),
                                label: format!(
                                    "Mudar o modo da ventoinha para \"{name}\". Dá para reverter na aba Ajustes."
                                ),
                            });
                        }
                        if sel.is_none() {
                            ui.label(widgets::muted(
                                ui,
                                format!(
                                    "agora: {}",
                                    current
                                        .map(hardware::ideapad_fan_mode_name)
                                        .unwrap_or_else(|| "?".into())
                                ),
                            ));
                        }
                    });
                }
                CoolingControl::IdeapadConservation { enabled, .. } => {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(widgets::semi("Modo conservação da bateria", 13.5).color(k.text));
                            ui.label(widgets::muted(
                                ui,
                                "Carrega só até ~60%. Bom para notebook que vive na tomada.",
                            ));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some(i) =
                                widgets::segmented(ui, &["Desligado", "Ligado"], Some(*enabled as usize), free)
                            {
                                app.confirm = Some(Confirm::HwSet {
                                    target: "conservation_mode".into(),
                                    value: i.to_string(),
                                    label: if i == 0 {
                                        "Desligar o modo conservação: a bateria volta a carregar até 100%.".into()
                                    } else {
                                        "Ligar o modo conservação: a bateria carrega até ~60% e dura mais anos.".into()
                                    },
                                });
                            }
                        });
                    });
                }
                CoolingControl::PlatformProfile { current, choices } => {
                    ui.label(widgets::semi("Perfil de energia", 13.5).color(k.text));
                    let names: Vec<&str> = choices.iter().map(|c| c.as_str()).collect();
                    let sel = choices.iter().position(|c| c == current);
                    if let Some(i) = widgets::segmented(ui, &names, sel, free) {
                        let c = &choices[i];
                        app.confirm = Some(Confirm::HwSet {
                            target: "platform_profile".into(),
                            value: c.clone(),
                            label: format!("Mudar o perfil de energia para {c}. Afeta ventoinha e desempenho."),
                        });
                    }
                }
            }
        }
    });

    widgets::two_cols(
        ui,
        0.5,
        |ui| {
            widgets::panel(ui, "Placa de vídeo", |ui| {
                for g in &s.gpus {
                    ui.horizontal(|ui| {
                        ui.label(widgets::semi(&g.gpu.name, 13.5).color(k.text));
                        if g.gpu.boot_vga {
                            widgets::pill(ui, None, "padrão", k.muted);
                        }
                    });
                    let mut rows = vec![("Driver", format!("{} ({})", g.gpu.driver, g.gpu.card))];
                    if let Some(b) = g.busy {
                        rows.push(("Uso", percent(b)));
                    }
                    if let (Some(c), Some(m)) = (g.gpu.cur_freq_mhz, g.gpu.max_freq_mhz) {
                        rows.push(("Frequência", format!("{c} de {m} MHz")));
                    }
                    if let (Some(u), Some(tt)) = (g.gpu.vram_used, g.gpu.vram_total) {
                        rows.push(("VRAM", format!("{} de {}", bytes(u), bytes(tt))));
                    }
                    if let Some(tc) = g.gpu.temp_c {
                        rows.push(("Temperatura", format!("{tc:.0} °C")));
                    }
                    widgets::kv(ui, &rows);
                    ui.add_space(6.0);
                }
                if s.gpus.len() <= 1 {
                    widgets::note(
                        ui,
                        "Só uma GPU: não há o que trocar. Em notebooks com duas (Intel + NVIDIA, por exemplo), aqui aparece como abrir apps na dedicada.",
                    );
                } else {
                    if v.gpu_switching.switcheroo {
                        widgets::note(ui, "Para abrir um app na GPU dedicada: botão direito no ícone > \"Iniciar usando placa de vídeo dedicada\", ou switcherooctl launch <app>.");
                    }
                    if let Some(m) = &v.gpu_switching.prime_mode {
                        widgets::note(ui, format!("NVIDIA PRIME no modo {m}. Troque com sudo prime-select on-demand|nvidia|intel e reinicie a sessão."));
                    }
                    widgets::note(ui, "Somar duas GPUs para a tela não é suportado pelos drivers. Para LLMs, llama.cpp e Ollama dividem camadas entre GPUs dedicadas (--tensor-split).");
                }
            });
        },
        |ui| {
            widgets::panel(ui, "Bateria", |ui| {
                if s.batteries.is_empty() {
                    ui.label(widgets::muted(ui, "Sem bateria (desktop ou não detectada)."));
                }
                for b in &s.batteries {
                    if let Some(h) = b.health_pct {
                        let frac = (h / 100.0) as f32;
                        let color = if h < 60.0 {
                            k.crit
                        } else if h < 80.0 {
                            k.warn
                        } else {
                            k.ok
                        };
                        widgets::meter_row(ui, "Saúde", &percent(h), frac, color);
                    }
                    let mut rows = vec![("Estado", traduz_status(&b.status).to_string())];
                    if let Some(c) = b.capacity_pct {
                        rows.push(("Carga", format!("{c}%")));
                    }
                    if let Some(c) = b.cycles {
                        rows.push(("Ciclos", c.to_string()));
                    }
                    if let Some(w) = b.power_w {
                        rows.push(("Potência agora", format!("{} W", decimal(w, 1))));
                    }
                    widgets::kv(ui, &rows);
                }
                if !s.batteries.is_empty() {
                    ui.add_space(4.0);
                    widgets::note(ui, "Saúde = capacidade atual ÷ capacidade de fábrica.");
                }
            });
        },
    );

    widgets::panel_with(
        ui,
        "Memória RAM e saúde do SSD",
        |ui| {
            if ui
                .add(Btn::secondary("Ler detalhes…").small().enabled(v.busy.is_none()))
                .clicked()
            {
                app.app.helper(
                    "Lendo RAM e SSD (o sistema vai pedir a senha)…",
                    vec!["hw-report".into()],
                    Some(store_hw_report),
                );
            }
        },
        |ui| {
            match &v.hw_report {
            None => widgets::note(
                ui,
                "Fabricante, velocidade e slots dos pentes de RAM e o SMART do NVMe exigem root: o sistema pede a senha.",
            ),
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(k.crit));
            }
            Some(Ok(r)) => {
                if let Some(e) = &r.memory_error {
                    ui.label(RichText::new(format!("RAM: {e}")).color(k.warn));
                }
                const COLS: [Col; 6] = [
                    col("Slot", 0.0, false),
                    col("Tamanho", 90.0, true),
                    col("Tipo", 90.0, false),
                    col("Velocidade", 170.0, true),
                    col("Fabricante", 130.0, false),
                    col("Modelo", 150.0, false),
                ];
                widgets::table_head(ui, &COLS, None, false);
                for m in &r.memory_modules {
                    if m.is_empty_slot() {
                        widgets::table_row(
                            ui,
                            &COLS,
                            vec![Cell::strong(&m.locator), Cell::muted("vazio"), Cell::Empty, Cell::Empty, Cell::Empty, Cell::Empty],
                        );
                        continue;
                    }
                    let speed = if m.configured_speed_mts > 0 && m.configured_speed_mts != m.speed_mts {
                        format!("{} MT/s (aceita {})", m.configured_speed_mts, m.speed_mts)
                    } else {
                        format!("{} MT/s", m.speed_mts)
                    };
                    widgets::table_row(
                        ui,
                        &COLS,
                        vec![
                            Cell::strong(&m.locator),
                            Cell::t(bytes(m.size_mib * 1024 * 1024)),
                            Cell::t(format!("{}{}", m.mem_type, if m.ecc() { " ECC" } else { "" })),
                            Cell::t(speed),
                            Cell::t(&m.manufacturer),
                            Cell::muted(&m.part_number),
                        ],
                    );
                }
                let empty = r.memory_modules.iter().filter(|m| m.is_empty_slot()).count();
                if empty > 0 {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("{empty} slot(s) livre(s): dá para colocar mais RAM.")).color(k.ok));
                }
                for h in &r.nvme {
                    ui.add_space(14.0);
                    ui.label(widgets::semi(format!("{} · {}", h.device, h.model), 13.5).color(k.text));
                    ui.add_space(4.0);
                    let wear = h.percentage_used as f32 / 100.0;
                    widgets::meter_row(ui, "Desgaste estimado pelo fabricante", &format!("{}%", h.percentage_used), wear, widgets::level(&k, wear, k.disk));
                    widgets::kv(
                        ui,
                        &[
                            ("Reserva de blocos", format!("{}% (limite {}%)", h.available_spare_pct, h.spare_threshold_pct)),
                            ("Total gravado na vida", bytes(h.data_written)),
                            ("Horas ligado", h.power_on_hours.to_string()),
                            ("Desligamentos inesperados", h.unsafe_shutdowns.to_string()),
                            ("Erros de mídia", h.media_errors.to_string()),
                            ("Temperatura", format!("{:.0} °C", h.temp_c)),
                        ],
                    );
                    let warn = h.warnings();
                    ui.add_space(6.0);
                    if warn.is_empty() {
                        widgets::empty_state(ui, Icon::Ok, "O SSD não reporta alertas críticos", "", k.ok);
                    } else {
                        widgets::empty_state(ui, Icon::Crit, "Alertas do SSD", &warn.join(", "), k.crit);
                    }
                }
                for e in &r.nvme_errors {
                    ui.label(RichText::new(e).color(k.warn));
                }
            }
        }
        },
    );

    widgets::panel_with(
        ui,
        "Falhas de hardware nos últimos 7 dias",
        |ui| {
            if ui.add(Btn::ghost("Atualizar").small()).clicked() {
                app.app.refresh_faults();
            }
        },
        |ui| {
            match &v.faults {
                None => widgets::loading(ui, "Lendo o log do kernel…"),
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(k.warn));
                }
                Some(Ok(list)) => {
                    if list.is_empty() {
                        widgets::empty_state(
                            ui,
                            Icon::Ok,
                            "Nenhuma falha registrada",
                            "O kernel não reportou erros de hardware nem apps mortos por falta de memória.",
                            k.ok,
                        );
                    }
                    let mut by_kind: BTreeMap<FaultKind, Vec<&hardware::FaultEvent>> = BTreeMap::new();
                    for f in list {
                        by_kind.entry(f.kind).or_default().push(f);
                    }
                    for (i, (kind, evs)) in by_kind.into_iter().enumerate() {
                        if i > 0 {
                            widgets::divider(ui);
                        }
                        let (icon, color) = if kind.is_hardware() {
                            (Icon::Crit, k.crit)
                        } else {
                            (Icon::Warn, k.warn)
                        };
                        ui.add_space(8.0);
                        egui::CollapsingHeader::new(
                            widgets::semi(format!("{} · {}×", kind.label(), evs.len()), 13.5).color(k.text),
                        )
                        .id_salt(format!("fault-{kind:?}"))
                        .icon(move |ui, openness, resp| {
                            let r = egui::Rect::from_center_size(resp.rect.center(), vec2(16.0, 16.0));
                            super::icons::paint(ui.painter(), r, icon, color.gamma_multiply(0.6 + 0.4 * openness));
                        })
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(kind.advice()).font(font(13.0)).color(k.muted)).wrap(),
                            );
                            ui.add_space(4.0);
                            for e in evs.iter().rev().take(15) {
                                let when = e.when.get(..16).unwrap_or(&e.when).replace('T', " ");
                                ui.label(
                                    RichText::new(format!("{when}  {}", e.message))
                                        .monospace()
                                        .size(12.0)
                                        .color(k.text),
                                );
                            }
                        });
                        ui.add_space(4.0);
                    }
                }
            }
            for (dev, cor, fatal) in &v.counters.pcie_aer {
                ui.label(format!("PCIe {dev}: {cor} erros corrigidos, {fatal} graves"));
            }
            for (mc, ce, ue) in &v.counters.edac {
                ui.label(format!("Memória {mc}: {ce} erros corrigidos, {ue} não corrigidos"));
            }
            ui.add_space(6.0);
            widgets::note(
                ui,
                "Para testar a RAM a fundo: instale o memtest86+ e escolha-o no menu de boot (GRUB).",
            );
        },
    );
}

fn traduz_status(s: &str) -> &str {
    match s {
        "Charging" => "carregando",
        "Discharging" => "descarregando",
        "Full" => "cheia",
        "Not charging" => "na tomada, sem carregar",
        _ => s,
    }
}
