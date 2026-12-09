use super::theme::{font, t};
use super::widgets::{self, col, Btn, Cell, Col};
use super::{Confirm, FolegoApp, View};
use crate::state;
use eframe::egui::{self, RichText};
use folego_core::collector::Snapshot;
use folego_core::format::bytes;
use folego_core::procfs::SwapKind;
use folego_core::tuning::{self, ApplyRequest, Preset, SwapfileConfig, ZramConfig};

pub struct TuningState {
    pub loaded: bool,
    pub zram_on: bool,
    pub zram: ZramConfig,
    pub swap_on: bool,
    pub swapfile: SwapfileConfig,
    pub sysctl_on: bool,
    pub swappiness: i64,
    pub page_cluster: i64,
    pub boost: i64,
    pub live: bool,
}

impl Default for TuningState {
    fn default() -> Self {
        TuningState {
            loaded: false,
            zram_on: true,
            zram: ZramConfig {
                size_mib: 4096,
                algo: "zstd".into(),
                priority: 100,
            },
            swap_on: true,
            swapfile: SwapfileConfig {
                size_mib: 4096,
                priority: 10,
            },
            sysctl_on: true,
            swappiness: 150,
            page_cluster: 0,
            boost: 0,
            live: true,
        }
    }
}

fn sysctl_now(s: &Snapshot, k: &str) -> Option<i64> {
    s.sysctl.iter().find(|(kk, _)| kk == k).and_then(|(_, v)| *v)
}

/// Lista legível do que um pedido vai mudar em relação ao estado atual.
/// Itens iguais ao estado atual terminam em "(sem mudança)".
pub fn describe_changes(req: &ApplyRequest, s: &Snapshot) -> Vec<String> {
    let same = |changed: bool, text: String| {
        if changed {
            text
        } else {
            format!("{text} (sem mudança)")
        }
    };
    let mut out = Vec::new();
    if let Some(z) = &req.zram {
        let cur = s.zram.first();
        let cur_size = cur.map(|c| c.disksize / 1024 / 1024);
        let cur_algo = cur.and_then(|c| c.algorithm.clone());
        let cur_prio = s.swaps.iter().find(|w| w.kind == SwapKind::Zram).map(|w| w.priority);
        let changed = cur_size.map(|c| c.abs_diff(z.size_mib) > 1).unwrap_or(true)
            || cur_algo.as_deref() != Some(z.algo.as_str())
            || cur_prio != Some(z.priority);
        out.push(same(
            changed,
            if changed {
                format!(
                    "zram: {} → {} MiB, {} → {}, prioridade {} → {}",
                    cur_size.map(|c| c.to_string()).unwrap_or_else(|| "desligada".into()),
                    z.size_mib,
                    cur_algo.unwrap_or_else(|| "—".into()),
                    z.algo,
                    cur_prio.map(|p| p.to_string()).unwrap_or_else(|| "—".into()),
                    z.priority
                )
            } else {
                format!("zram: {} MiB, {}, prioridade {}", z.size_mib, z.algo, z.priority)
            },
        ));
    }
    if let Some(sw) = &req.swapfile {
        let cur = s.swaps.iter().find(|w| w.kind == SwapKind::File);
        let changed = match cur {
            Some(c) => (c.size / 1024 / 1024).abs_diff(sw.size_mib) > 1 || c.priority != sw.priority,
            None => sw.size_mib > 0,
        };
        let target = if sw.size_mib == 0 {
            "remover".to_string()
        } else {
            format!("{} MiB", sw.size_mib)
        };
        out.push(same(
            changed,
            if changed {
                format!(
                    "swapfile: {} → {}, prioridade {} → {}",
                    cur.map(|c| bytes(c.size)).unwrap_or_else(|| "nenhum".into()),
                    target,
                    cur.map(|c| c.priority.to_string()).unwrap_or_else(|| "—".into()),
                    sw.priority
                )
            } else {
                format!("swapfile: {target}, prioridade {}", sw.priority)
            },
        ));
    }
    for (k, v) in &req.sysctl {
        let cur = sysctl_now(s, k);
        out.push(match cur {
            Some(c) if c == *v => format!("{k} = {v} (sem mudança)"),
            Some(c) => format!("{k}: {c} → {v}"),
            None => format!("{k}: ? → {v}"),
        });
    }
    out
}

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    let helper = state::helper_path();
    widgets::page_header(
        ui,
        "Ajustes",
        "zram, swapfile e kernel. Cada mudança faz backup antes e pode ser revertida.",
        |_| {},
    );
    if helper.is_none() {
        widgets::panel(ui, "", |ui| {
            widgets::empty_state(
                ui,
                super::icons::Icon::Warn,
                "Helper não instalado",
                "Os ajustes precisam do helper privilegiado, que vem no pacote .deb ou no install.sh.",
                k.warn,
            );
        });
    } else if !state::helper_is_installed() {
        widgets::note(ui, "Modo desenvolvimento: usando o helper ao lado do executável.");
        ui.add_space(8.0);
    }

    let st = &mut app.tuning;
    if !st.loaded && s.mem.total > 0 {
        st.loaded = true;
        if let Some(z) = s.zram.first() {
            st.zram.size_mib = z.disksize / 1024 / 1024;
            st.zram.algo = z.algorithm.clone().unwrap_or_else(|| "zstd".into());
        }
        if let Some(p) = s.swaps.iter().find(|w| w.kind == SwapKind::Zram) {
            st.zram.priority = p.priority;
        }
        if let Some(f) = s.swaps.iter().find(|w| w.kind == SwapKind::File) {
            st.swapfile.size_mib = f.size / 1024 / 1024;
            st.swapfile.priority = f.priority;
        }
        st.swappiness = sysctl_now(s, "vm.swappiness").unwrap_or(60);
        st.page_cluster = sysctl_now(s, "vm.page-cluster").unwrap_or(3);
        st.boost = sysctl_now(s, "vm.watermark_boost_factor").unwrap_or(15000);
    }
    let can = helper.is_some() && v.busy.is_none();

    // ------------------------------------------------ presets
    let presets: Vec<_> = Preset::ALL.iter().map(|p| (*p, p.request(s.mem.total))).collect();
    let w = ui.available_width();
    let side_by_side = w >= 820.0;
    let pw = if side_by_side { ((w - 12.0) / 2.0).floor() } else { w };
    // Cartões lado a lado com a mesma altura: o corpo de cada um ganha espaço até a
    // altura do maior (medida no quadro anterior), e o botão fica sempre na base.
    let body_id = egui::Id::unique("tuning-preset-body-h");
    let body_max: f32 = if side_by_side {
        ui.ctx().data(|d| d.get_temp(body_id)).unwrap_or(0.0)
    } else {
        0.0
    };
    let mut measured: f32 = 0.0;
    for row in presets.chunks(if side_by_side { 2 } else { 1 }) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (p, req) in row {
                let changes = describe_changes(req, s);
                let pending: Vec<&String> = changes.iter().filter(|c| !is_noop(c)).collect();
                ui.allocate_ui_with_layout(egui::vec2(pw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(pw);
                    widgets::panel(ui, p.name(), |ui| {
                        let top = ui.cursor().top();
                        ui.add(egui::Label::new(RichText::new(p.description()).font(font(13.0)).color(k.muted)).wrap());
                        ui.add_space(8.0);
                        for c in &changes {
                            let color = if is_noop(c) { k.faint } else { k.text };
                            ui.add(egui::Label::new(RichText::new(c).font(font(12.5)).color(color)).wrap());
                        }
                        let body = ui.cursor().top() - top;
                        measured = measured.max(body);
                        ui.add_space(10.0 + (body_max - body).max(0.0));
                        ui.horizontal(|ui| {
                            if pending.is_empty() {
                                widgets::pill(ui, Some(super::icons::Icon::Ok), "Já aplicado", k.ok);
                            } else if ui.add(Btn::primary("Aplicar…").enabled(can)).clicked() {
                                app.confirm = Some(Confirm::Apply(req.clone(), changes.clone()));
                            }
                        });
                    });
                });
            }
        });
    }
    if (measured - body_max).abs() > 0.5 {
        ui.ctx().data_mut(|d| d.insert_temp(body_id, measured));
        ui.ctx().request_repaint();
    }
    ui.add_space(4.0);

    // ------------------------------------------------ manual
    let st = &mut app.tuning;
    let ram_mib = s.mem.total / 1024 / 1024;
    widgets::panel(ui, "Ajuste manual", |ui| {
        ui.checkbox(&mut st.zram_on, widgets::semi("zram: swap comprimido na RAM", 13.5));
        ui.add_enabled_ui(st.zram_on, |ui| {
            egui::Grid::new("zram-form")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label(widgets::muted(ui, "Tamanho"));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Slider::new(&mut st.zram.size_mib, 512..=(ram_mib * 2).max(1024))
                                .step_by(256.0)
                                .suffix(" MiB"),
                        );
                        ui.label(widgets::muted(
                            ui,
                            format!("{}% da RAM", st.zram.size_mib * 100 / ram_mib.max(1)),
                        ));
                    });
                    ui.end_row();
                    ui.label(widgets::muted(ui, "Algoritmo"));
                    let algos = s
                        .zram
                        .first()
                        .map(|z| z.algorithms.clone())
                        .filter(|a| !a.is_empty())
                        .unwrap_or_else(|| tuning::ZRAM_ALGOS.iter().map(|a| a.to_string()).collect());
                    let algos: Vec<&str> = algos
                        .iter()
                        .map(|a| a.as_str())
                        .filter(|a| tuning::ZRAM_ALGOS.contains(a))
                        .collect();
                    ui.horizontal(|ui| {
                        let sel = algos.iter().position(|a| *a == st.zram.algo);
                        if let Some(i) = widgets::segmented(ui, &algos, sel, st.zram_on) {
                            st.zram.algo = algos[i].to_string();
                        }
                        ui.label(widgets::muted(ui, "zstd comprime mais; lz4 é mais rápido"));
                    });
                    ui.end_row();
                    ui.label(widgets::muted(ui, "Prioridade"));
                    ui.add(egui::DragValue::new(&mut st.zram.priority).range(-1..=32767));
                    ui.end_row();
                });
        });
        ui.add_space(8.0);
        widgets::divider(ui);
        ui.add_space(8.0);
        ui.checkbox(&mut st.swap_on, widgets::semi("swapfile: reserva no SSD", 13.5));
        ui.add_enabled_ui(st.swap_on, |ui| {
            egui::Grid::new("swap-form")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label(widgets::muted(ui, "Tamanho"));
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Slider::new(&mut st.swapfile.size_mib, 0..=16384)
                                .step_by(512.0)
                                .suffix(" MiB"),
                        );
                        ui.label(widgets::muted(ui, "0 = remover"));
                    });
                    ui.end_row();
                    ui.label(widgets::muted(ui, "Prioridade"));
                    ui.add(egui::DragValue::new(&mut st.swapfile.priority).range(-1..=32767));
                    ui.end_row();
                });
        });
        ui.add_space(8.0);
        widgets::divider(ui);
        ui.add_space(8.0);
        ui.checkbox(&mut st.sysctl_on, widgets::semi("Parâmetros do kernel", 13.5));
        ui.add_enabled_ui(st.sysctl_on, |ui| {
            egui::Grid::new("sysctl-form")
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("vm.swappiness").monospace().color(k.muted));
                    ui.add(egui::Slider::new(&mut st.swappiness, 0..=200));
                    ui.end_row();
                    ui.label(RichText::new("vm.page-cluster").monospace().color(k.muted));
                    ui.add(egui::Slider::new(&mut st.page_cluster, 0..=3));
                    ui.end_row();
                    ui.label(RichText::new("vm.watermark_boost_factor").monospace().color(k.muted));
                    ui.add(egui::Slider::new(&mut st.boost, 0..=15000));
                    ui.end_row();
                });
        });
        ui.add_space(8.0);
        widgets::divider(ui);
        ui.add_space(8.0);
        ui.checkbox(&mut st.live, "Aplicar agora (desmarcado: só vale no próximo boot)");

        let mut req = ApplyRequest {
            label: "Ajuste manual".into(),
            live: st.live,
            ..Default::default()
        };
        if st.zram_on {
            req.zram = Some(st.zram.clone());
        }
        if st.swap_on {
            req.swapfile = Some(st.swapfile.clone());
        }
        if st.sysctl_on {
            req.sysctl.insert("vm.swappiness".into(), st.swappiness);
            req.sysctl.insert("vm.page-cluster".into(), st.page_cluster);
            req.sysctl.insert("vm.watermark_boost_factor".into(), st.boost);
        }
        let valid = tuning::validate(&req, s.mem.total, &[]);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let any = st.zram_on || st.swap_on || st.sysctl_on;
            if ui
                .add(Btn::primary("Revisar e aplicar…").enabled(can && valid.is_ok() && any))
                .clicked()
            {
                let changes = describe_changes(&req, s);
                app.confirm = Some(Confirm::Apply(req.clone(), changes));
            }
            if let Err(e) = &valid {
                ui.label(RichText::new(e).font(font(13.0)).color(k.warn));
            }
        });
    });

    // ------------------------------------------------ histórico
    widgets::panel(ui, "Histórico e reversão", |ui| {
        if v.backups.is_empty() {
            widgets::empty_state(
                ui,
                super::icons::Icon::Info,
                "Nenhum ajuste feito ainda",
                "Cada ajuste aplicado aparece aqui com um botão para reverter.",
                k.muted,
            );
        } else {
            const COLS: [Col; 3] = [
                col("Quando", 170.0, false),
                col("Ajuste", 0.0, false),
                col("", 120.0, true),
            ];
            widgets::table_head(ui, &COLS, None, false);
            for b in v.backups.iter().take(20) {
                let action = if b.reverted {
                    Cell::muted("revertido")
                } else {
                    Cell::button("Reverter…", can)
                };
                let (_, clicked) = widgets::table_row(ui, &COLS, vec![Cell::mono(&b.id), Cell::t(&b.label), action]);
                if clicked.is_some() {
                    app.confirm = Some(Confirm::Revert(b.id.clone(), b.label.clone()));
                }
            }
        }
        ui.add_space(6.0);
        widgets::note(ui, format!("Backups ficam em {}", state::BACKUPS_DIR));
    });
}

fn is_noop(change: &str) -> bool {
    change.ends_with("(sem mudança)")
}
