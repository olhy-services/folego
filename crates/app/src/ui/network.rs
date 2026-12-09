//! Rede: tráfego, Wi-Fi, interfaces, apps conectados e aparelhos na rede.

use super::icons::Icon;
use super::theme::{font, font_semi, t};
use super::widgets::{self, col, Btn, Cell, Col};
use super::{FolegoApp, View};
use eframe::egui::{self, vec2, RichText};
use folego_core::format::{bytes, rate};
use folego_core::net::{self, IfKind};

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let s = &v.snap;
    widgets::page_header(
        ui,
        "Rede",
        "Tráfego, Wi-Fi, quem usa a rede e quais aparelhos estão conectados.",
        |_| {},
    );
    if s.net.is_empty() {
        widgets::loading(ui, "Lendo as interfaces de rede…");
        return;
    }
    let rx: f64 = s.net_physical().map(|n| n.rx_rate).sum();
    let tx: f64 = s.net_physical().map(|n| n.tx_rate).sum();
    let route = net::default_route();

    widgets::two_cols(
        ui,
        0.58,
        |ui| {
            widgets::panel(ui, "Tráfego agora", |ui| {
                ui.horizontal(|ui| {
                    for (label, val, color) in [("Baixando", rx, k.net_rx), ("Enviando", tx, k.net_tx)] {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                                ui.painter().circle_filled(r.center(), 4.0, color);
                                ui.label(RichText::new(label).font(font(12.5)).color(k.muted));
                            });
                            ui.label(RichText::new(rate(val)).font(font_semi(22.0)).color(k.text));
                        });
                        ui.add_space(24.0);
                    }
                });
                ui.add_space(6.0);
                let rxs: Vec<f64> = v.hist.iter().map(|p| p.net_rx).collect();
                let txs: Vec<f64> = v.hist.iter().map(|p| p.net_tx).collect();
                let max = rxs.iter().chain(txs.iter()).cloned().fold(1024.0, f64::max) * 1.15;
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), egui::Sense::hover());
                widgets::paint_area(ui, r, &rxs, max, k.net_rx);
                widgets::paint_area(ui, r, &txs, max, k.net_tx);
                ui.add_space(4.0);
                widgets::note(
                    ui,
                    "Wi-Fi e cabo somados, últimos 5 minutos. Tráfego de containers fica de fora.",
                );
            });
        },
        |ui| {
            let main = route
                .as_ref()
                .and_then(|(i, _)| s.net.iter().find(|n| &n.iface.name == i));
            let title = match main.map(|m| m.iface.kind) {
                Some(IfKind::Wifi) => "Wi-Fi",
                Some(IfKind::Ethernet) => "Cabo (Ethernet)",
                _ => "Conexão",
            };
            widgets::panel(ui, title, |ui| {
                let Some(m) = main else {
                    widgets::empty_state(
                        ui,
                        Icon::Warn,
                        "Sem conexão",
                        "Nenhuma rota para fora deste computador.",
                        k.warn,
                    );
                    return;
                };
                let mut rows: Vec<(&str, String)> = Vec::new();
                if m.iface.kind == IfKind::Wifi {
                    match &v.wifi {
                        Some(w) => {
                            ui.label(widgets::semi(&w.ssid, 16.0).color(k.text));
                            ui.add_space(4.0);
                            if let Some(sig) = w.signal {
                                let color = if sig < 35 {
                                    k.crit
                                } else if sig < 55 {
                                    k.warn
                                } else {
                                    k.ok
                                };
                                let txt = match w.signal_dbm {
                                    Some(d) => format!("{sig}% · {d} dBm"),
                                    None => format!("{sig}%"),
                                };
                                widgets::meter_row(ui, "Sinal", &txt, sig as f32 / 100.0, color);
                            }
                            if let Some(f) = w.freq_mhz {
                                rows.push(("Banda", format!("{} ({f} MHz)", net::wifi_band(f))));
                            }
                            if !w.rate.is_empty() {
                                rows.push(("Velocidade do link", w.rate.replace("Mbit/s", "Mb/s")));
                            }
                            if !w.security.is_empty() {
                                rows.push(("Segurança", w.security.clone()));
                            }
                        }
                        None => widgets::loading(ui, "Perguntando ao NetworkManager…"),
                    }
                } else if let Some(sp) = m.iface.speed_mbps {
                    rows.push(("Velocidade do link", format!("{sp} Mb/s")));
                }
                rows.push(("Interface", m.iface.name.clone()));
                if let Some(ip) = m.iface.ipv4.first() {
                    rows.push(("Meu IP", ip.clone()));
                }
                if let Some((_, gw)) = &route {
                    rows.push(("Roteador", app.anon(&gw.to_string())));
                }
                widgets::kv(ui, &rows);
            });
        },
    );

    // ------------------------------------------------ aparelhos
    widgets::panel_with(
        ui,
        "Aparelhos na rede",
        |ui| {
            if v.lan_scanning {
                ui.add(egui::Spinner::new().size(14.0).color(k.muted));
                ui.label(widgets::muted(ui, "Procurando…"));
            } else {
                let label = if v.lan.is_some() {
                    "Procurar de novo"
                } else {
                    "Procurar aparelhos"
                };
                if ui.add(Btn::primary(label).small()).clicked() {
                    app.app.scan_lan();
                }
            }
        },
        |ui| {
            match &v.lan {
            None => widgets::note(
                ui,
                "Descobre quem está conectado na mesma rede (Wi-Fi ou cabo): celulares, TVs, outros computadores. Para isso o fôlego manda um pacote vazio para cada endereço da rede local; nada sai para a internet. Leva uns 5 segundos.",
            ),
            Some(Err(e)) => widgets::empty_state(ui, Icon::Warn, "Não deu para procurar", e, k.warn),
            Some(Ok(list)) => {
                const COLS: [Col; 4] =
                    [col("Aparelho", 0.0, false), col("IP", 130.0, false), col("MAC", 150.0, false), col("Fabricante", 190.0, false)];
                widgets::table_head(ui, &COLS, None, false);
                for n in list {
                    let name = n
                        .hostname
                        .clone()
                        .or_else(|| n.is_gateway.then(|| "Roteador".to_string()))
                        .or_else(|| n.vendor.clone())
                        .unwrap_or_else(|| if n.random_mac { "Celular ou notebook".into() } else { "Desconhecido".into() });
                    let tag = if n.is_me {
                        " · este computador"
                    } else if n.is_gateway && n.hostname.is_some() {
                        " · roteador"
                    } else {
                        ""
                    };
                    widgets::table_row(
                        ui,
                        &COLS,
                        vec![
                            Cell::strong(format!("{name}{tag}")),
                            Cell::t(n.ip.to_string()),
                            Cell::mono(&n.mac),
                            match (&n.vendor, n.random_mac) {
                                (Some(v), _) => Cell::t(v),
                                (None, true) => Cell::muted("MAC aleatório (privacidade)"),
                                (None, false) => Cell::muted("—"),
                            },
                        ],
                    );
                }
                ui.add_space(6.0);
                widgets::note(
                    ui,
                    format!(
                        "{} aparelho(s). Celulares dormindo podem não responder, e alguns roteadores isolam os aparelhos do Wi-Fi uns dos outros. MAC aleatório = aparelho com o recurso de privacidade do Wi-Fi ligado (comum em celulares).",
                        list.len()
                    ),
                );
            }
        }
        },
    );

    // ------------------------------------------------ apps e interfaces
    widgets::two_cols(
        ui,
        0.42,
        |ui| {
            widgets::panel(ui, "Apps com conexões abertas", |ui| {
                if v.app_conns.is_empty() {
                    widgets::loading(ui, "Contando conexões…");
                    return;
                }
                const COLS: [Col; 2] = [col("App", 0.0, false), col("Conexões", 90.0, true)];
                widgets::table_head(ui, &COLS, None, false);
                for (key, n) in v.app_conns.iter().take(12) {
                    widgets::table_row(ui, &COLS, vec![Cell::strong(key), Cell::t(n.to_string())]);
                }
                ui.add_space(6.0);
                widgets::note(ui, "Sem root o Linux não diz quanto cada app baixa; aqui aparece quantas conexões cada um mantém abertas.");
            });
        },
        |ui| {
            widgets::panel(ui, "Interfaces", |ui| {
                const COLS: [Col; 4] = [
                    col("Interface", 0.0, false),
                    col("Agora", 150.0, true),
                    col("Recebido", 90.0, true),
                    col("Enviado", 90.0, true),
                ];
                widgets::table_head(ui, &COLS, None, false);
                let mut hidden = 0;
                for n in &s.net {
                    if n.iface.name.starts_with("veth") || n.iface.kind == IfKind::Loopback {
                        hidden += 1;
                        continue;
                    }
                    let kind = match n.iface.kind {
                        IfKind::Wifi => "Wi-Fi",
                        IfKind::Ethernet => "cabo",
                        IfKind::Loopback => "local",
                        IfKind::Virtual if n.iface.name.starts_with("docker") || n.iface.name.starts_with("br-") => {
                            "Docker"
                        }
                        IfKind::Virtual => "virtual",
                    };
                    let c = n.iface.counters;
                    let errs = c.rx_errs + c.tx_errs;
                    let now = format!("{} / {}", rate(n.rx_rate), rate(n.tx_rate));
                    let (resp, _) = widgets::table_row(
                        ui,
                        &COLS,
                        vec![
                            Cell::strong(format!("{} · {kind}", n.iface.name)),
                            if n.rx_rate + n.tx_rate >= 1.0 {
                                Cell::t(now)
                            } else {
                                Cell::muted("parada")
                            },
                            Cell::t(bytes(c.rx_bytes)),
                            Cell::t(bytes(c.tx_bytes)),
                        ],
                    );
                    resp.on_hover_text(format!(
                        "IP: {}\nMAC: {}\nErros: {errs} · descartados: {}",
                        if n.iface.ipv4.is_empty() {
                            "—".into()
                        } else {
                            n.iface.ipv4.join(", ")
                        },
                        n.iface.mac,
                        c.rx_drop + c.tx_drop
                    ));
                }
                if hidden > 0 {
                    ui.add_space(6.0);
                    widgets::note(
                        ui,
                        format!("{hidden} interfaces internas ocultas (loopback e pontes de containers)."),
                    );
                }
            });
        },
    );
}
