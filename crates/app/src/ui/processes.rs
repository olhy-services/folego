//! Processos agrupados por app, com ordenação por qualquer coluna.

use super::theme::{font, t};
use super::widgets::{self, col, Btn, Cell, Col};
use super::{Confirm, FolegoApp, View};
use eframe::egui::{self, RichText};
use folego_core::format::{bytes, duration, rate};
use folego_core::net::Conn;
use folego_core::procs::{self, AppGroup, ProcDetails};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Name,
    Count,
    Memory,
    Swap,
    Cpu,
    WriteRate,
    WrittenLifetime,
    None,
}

const ORDER: [SortBy; 8] = [
    SortBy::Name,
    SortBy::Count,
    SortBy::Memory,
    SortBy::Swap,
    SortBy::Cpu,
    SortBy::WriteRate,
    SortBy::WrittenLifetime,
    SortBy::None,
];

const COLS: [Col; 8] = [
    col("App", 0.0, false),
    col("Proc.", 56.0, true),
    col("Memória", 92.0, true),
    col("Swap", 86.0, true),
    col("CPU", 66.0, true),
    col("Gravando", 96.0, true),
    col("Gravado", 96.0, true),
    col("", 104.0, true),
];

/// Painel de detalhes de um processo.
pub struct Details {
    pub pid: u32,
    pub app: String,
    data: Option<ProcDetails>,
    conns: Vec<Conn>,
    at: Option<Instant>,
}

impl Details {
    pub fn new(pid: u32, app: &str) -> Self {
        Details {
            pid,
            app: app.to_string(),
            data: None,
            conns: Vec::new(),
            at: None,
        }
    }
}

pub struct ProcState {
    pub sort: SortBy,
    pub desc: bool,
    pub filter: String,
    pub hide_kernel: bool,
    /// App aberto (mostra os processos dele).
    pub expanded: Option<String>,
}

impl Default for ProcState {
    fn default() -> Self {
        ProcState {
            sort: SortBy::Memory,
            desc: true,
            filter: String::new(),
            hide_kernel: true,
            expanded: None,
        }
    }
}

fn key(a: &AppGroup, s: SortBy) -> f64 {
    match s {
        SortBy::Name => 0.0,
        SortBy::Count => a.count as f64,
        SortBy::Memory => (a.rss_anon + a.swap) as f64,
        SortBy::Swap => a.swap as f64,
        SortBy::Cpu => a.cpu,
        SortBy::WriteRate => a.write_rate,
        SortBy::WrittenLifetime => a.written_lifetime as f64,
        SortBy::None => 0.0,
    }
}

pub fn show(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    let st = &mut app.procs;
    let _ = &st;
    let s = &v.snap;
    widgets::page_header(
        ui,
        "Processos",
        "Somados por app. Clique num app para ver os processos dele; clique num processo para ver os detalhes.",
        |_| {},
    );

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut st.filter)
                .hint_text("Filtrar por nome: brave, node, docker…")
                .desired_width(300.0)
                .margin(egui::Margin::symmetric(10, 7)),
        );
        ui.add_space(8.0);
        ui.checkbox(&mut st.hide_kernel, "Ocultar threads do kernel");
    });
    ui.add_space(10.0);

    let filter = st.filter.to_lowercase();
    let mut rows: Vec<&AppGroup> = s
        .apps
        .iter()
        .filter(|a| !(st.hide_kernel && a.key == "kernel"))
        .filter(|a| {
            filter.is_empty() || a.key.to_lowercase().contains(&filter) || a.top_name.to_lowercase().contains(&filter)
        })
        .collect();
    if st.sort == SortBy::Name {
        rows.sort_by_key(|a| a.key.to_lowercase());
        if st.desc {
            rows.reverse();
        }
    } else {
        rows.sort_by(|a, b| {
            key(b, st.sort)
                .partial_cmp(&key(a, st.sort))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if !st.desc {
            rows.reverse();
        }
    }

    let my_uid = unsafe { libc::getuid() };
    let busy = v.busy.is_some();
    let mut confirm = None;
    let mut open_details = None;
    widgets::panel(ui, "", |ui| {
        let sel = ORDER.iter().position(|o| *o == st.sort).unwrap_or(2);
        if let Some(i) = widgets::table_head(ui, &COLS, Some((sel, st.desc)), true) {
            if ORDER[i] != SortBy::None {
                if i == sel {
                    st.desc = !st.desc;
                } else {
                    st.sort = ORDER[i];
                    st.desc = ORDER[i] != SortBy::Name;
                }
            }
        }
        if rows.is_empty() {
            ui.add_space(12.0);
            ui.label(widgets::muted(ui, "Nenhum app com esse nome."));
        }
        for a in rows.iter().take(200) {
            let open = st.expanded.as_deref() == Some(a.key.as_str());
            let name = if a.top_name != a.key && a.count == 1 {
                format!("{} ({})", a.key, a.top_name)
            } else {
                a.key.clone()
            };
            let hidden = a.io_hidden && a.written_lifetime == 0;
            let dash = || Cell::muted("—");
            let protected = procs::is_protected(&a.key) || a.members.iter().all(|m| procs::is_protected(&m.name));
            let action = if protected || a.members.is_empty() {
                Cell::muted(if protected { "protegido" } else { "" })
            } else {
                Cell::button("Finalizar…", !busy)
            };
            let (resp, clicked) = widgets::table_row(
                ui,
                &COLS,
                vec![
                    Cell::app(app.icons.get(ui.ctx(), &a.key), name),
                    Cell::muted(a.count.to_string()),
                    Cell::t(bytes(a.rss_anon)),
                    if a.swap > 0 {
                        Cell::colored(bytes(a.swap), k.swap)
                    } else {
                        dash()
                    },
                    Cell::t(format!("{:.1}%", a.cpu)),
                    if hidden {
                        dash()
                    } else if a.write_rate >= 1.0 {
                        Cell::t(rate(a.write_rate))
                    } else {
                        Cell::muted("0 B/s")
                    },
                    if hidden {
                        dash()
                    } else {
                        Cell::t(bytes(a.written_lifetime))
                    },
                    action,
                ],
            );
            if clicked.is_some() {
                let pids: Vec<u32> = a
                    .members
                    .iter()
                    .filter(|m| !procs::is_protected(&m.name))
                    .map(|m| m.pid)
                    .collect();
                confirm = Some(Confirm::Kill {
                    label: a.key.clone(),
                    ram: a.rss_anon,
                    swap: a.swap,
                    others: a.members.iter().any(|m| m.uid != my_uid),
                    pids,
                });
            } else if resp.clicked() {
                if a.count == 1 {
                    if let Some(m) = a.members.first() {
                        open_details = Some((m.pid, a.key.clone()));
                    }
                } else {
                    st.expanded = if open { None } else { Some(a.key.clone()) };
                }
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if open {
                let mut members: Vec<_> = a.members.iter().collect();
                members.sort_by_key(|m| std::cmp::Reverse(m.rss_anon + m.swap));
                for m in members.iter().take(60) {
                    let selected = app.details.as_ref().map(|d| d.pid == m.pid).unwrap_or(false);
                    let mprot = procs::is_protected(&m.name);
                    let (r, c) = widgets::table_row(
                        ui,
                        &COLS,
                        vec![
                            // Sem ícone: o nome do processo alinha com o nome do app, logo abaixo.
                            Cell::App {
                                icon: None,
                                text: format!("{}  ·  {}", m.name, m.pid),
                                color: Some(if selected { k.accent } else { k.muted }),
                            },
                            Cell::Empty,
                            Cell::t(bytes(m.rss_anon)),
                            if m.swap > 0 {
                                Cell::colored(bytes(m.swap), k.swap)
                            } else {
                                Cell::muted("—")
                            },
                            Cell::t(format!("{:.1}%", m.cpu)),
                            Cell::Empty,
                            Cell::Empty,
                            if mprot {
                                Cell::muted("protegido")
                            } else {
                                Cell::button("Finalizar…", !busy)
                            },
                        ],
                    );
                    if c.is_some() {
                        confirm = Some(Confirm::Kill {
                            label: m.name.clone(),
                            pids: vec![m.pid],
                            ram: m.rss_anon,
                            swap: m.swap,
                            others: m.uid != my_uid,
                        });
                    } else if r.clicked() {
                        open_details = Some((m.pid, a.key.clone()));
                    }
                    if r.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                if a.members.len() > 60 {
                    ui.label(widgets::muted(
                        ui,
                        format!("      e mais {} processos menores", a.members.len() - 60),
                    ));
                }
            }
        }
    });
    if let Some(c) = confirm {
        app.confirm = Some(c);
    }
    if let Some((pid, key)) = open_details {
        app.details = Some(Details::new(pid, &key));
    }
    widgets::note(
        ui,
        "Memória = memória privada (sem cache de arquivos). \"—\" na gravação = processo de outro usuário: o Linux não deixa ler o I/O dele sem root.",
    );
    if s.unattributed_write_rate > 64.0 * 1024.0 {
        ui.label(
            RichText::new(format!(
                "Gravação sem dono agora: {} (kernel, journal, swap ou processos de outros usuários).",
                rate(s.unattributed_write_rate)
            ))
            .color(k.muted),
        );
    }
}

// ---------------------------------------------------------------- detalhes

fn section_title(ui: &mut egui::Ui, title: &str) {
    let k = t(ui);
    ui.add_space(14.0);
    ui.label(widgets::semi(title, 13.0).color(k.muted));
    ui.add_space(2.0);
}

pub fn details_panel(app: &mut FolegoApp, ui: &mut egui::Ui, v: &View) {
    let k = t(ui);
    if app.details.is_none() {
        return;
    }
    if let Some(d) = app.details.as_mut() {
        if d.at.map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(true) {
            d.data = procs::read_details(d.pid);
            d.conns = folego_core::net::pid_connections(d.pid);
            d.at = Some(Instant::now());
            ui.ctx().request_repaint_after(Duration::from_secs(2));
        }
    }
    let mut close = false;
    let mut confirm = None;
    let my_uid = unsafe { libc::getuid() };
    // Screenshots para o README não mostram usuário nem pastas pessoais.
    let redact = app.redacting();
    let home = folego_core::util::home_dir()
        .map(|h| h.display().to_string())
        .unwrap_or_default();
    let _ = (redact, &home);
    let r = |s: &str| -> String { super::anon_text(s, redact) };
    let Some(d) = app.details.as_mut() else { return };
    // Cabeçalho fixo: o título e o "Fechar" não rolam junto com os detalhes.
    ui.horizontal(|ui| {
        let title = d
            .data
            .as_ref()
            .map(|x| x.name.clone())
            .unwrap_or_else(|| format!("PID {}", d.pid));
        ui.add(egui::Label::new(widgets::semi(title, 18.0).color(k.text)).truncate());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Btn::ghost("Fechar").small()).on_hover_text("Esc").clicked() {
                close = true;
            }
        });
    });
    if let Some(x) = &d.data {
        ui.label(widgets::muted(
            ui,
            format!("PID {} · {} · app {}", x.pid, r(&x.user), d.app),
        ));
    }
    ui.add_space(8.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let Some(x) = &d.data else {
            ui.add_space(8.0);
            widgets::empty_state(
                ui,
                super::icons::Icon::Info,
                "Este processo terminou",
                "Ele não existe mais.",
                k.muted,
            );
            return;
        };
        ui.horizontal(|ui| {
            let color = if x.state.starts_with("esperando o disco") || x.state.starts_with("zumbi") {
                k.warn
            } else {
                k.ok
            };
            widgets::pill(ui, None, &x.state, color);
        });

        section_title(ui, "Memória");
        widgets::kv(
            ui,
            &[
                ("Privada (pressiona a RAM)", bytes(x.rss_anon)),
                ("Arquivos mapeados", bytes(x.rss_file)),
                ("Compartilhada", bytes(x.rss_shmem)),
                ("No swap", bytes(x.swap)),
            ],
        );
        section_title(ui, "Execução");
        let mut rows = vec![
            ("Rodando há", duration(x.running_secs)),
            ("Threads", x.threads.to_string()),
            ("Pai", format!("{} ({})", x.parent_name, x.ppid)),
        ];
        if let Some(n) = x.open_files {
            rows.push(("Arquivos abertos", n.to_string()));
        }
        if let Some(o) = x.oom_score {
            rows.push(("Chance de o kernel matar (OOM)", format!("{o} de 2000")));
        }
        if let Some(io) = x.io {
            rows.push(("Lido do disco", bytes(io.read_bytes)));
            rows.push(("Gravado no disco", bytes(io.written())));
        }
        widgets::kv(ui, &rows);

        section_title(ui, "Comando");
        egui::Frame::new()
            .fill(k.raised)
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(r(&x.cmdline)).monospace().size(12.0).color(k.text)).wrap());
            });
        if let Some(e) = &x.exe {
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Executável: {}", r(e)))
                        .font(font(12.5))
                        .color(k.muted),
                )
                .wrap(),
            );
        }
        if let Some(c) = &x.cwd {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Pasta: {}", r(c)))
                        .font(font(12.5))
                        .color(k.muted),
                )
                .wrap(),
            );
        }

        section_title(
            ui,
            &format!("Rede ({} conexões)", d.conns.iter().filter(|c| !c.listen).count()),
        );
        if d.conns.is_empty() {
            ui.label(widgets::muted(
                ui,
                if x.uid == my_uid {
                    "Nenhuma conexão TCP aberta."
                } else {
                    "Processo de outro usuário: sem permissão para ver."
                },
            ));
        }
        for c in d.conns.iter().take(25) {
            let txt = if c.listen {
                format!("escutando em {}", c.local)
            } else {
                let pn = folego_core::net::port_name(c.remote_port);
                format!(
                    "{}:{}{}",
                    c.remote,
                    c.remote_port,
                    if pn.is_empty() {
                        String::new()
                    } else {
                        format!(" ({pn})")
                    }
                )
            };
            ui.label(RichText::new(txt).font(font(12.5)).color(k.text));
        }

        if !x.children.is_empty() {
            section_title(ui, &format!("Processos filhos ({})", x.children.len()));
            for (pid, name) in x.children.iter().take(20) {
                let r = ui.add(
                    egui::Label::new(
                        RichText::new(format!("{name}  ·  {pid}"))
                            .font(font(12.5))
                            .color(k.accent),
                    )
                    .sense(egui::Sense::click()),
                );
                if r.clicked() {
                    let key = d.app.clone();
                    *d = Details::new(*pid, &key);
                    return;
                }
                r.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        }

        ui.add_space(18.0);
        if procs::is_protected(&x.name) {
            widgets::note(ui, "Processo protegido: finalizar derrubaria a sessão ou o sistema.");
        } else if ui
            .add(Btn::new("Finalizar processo…", widgets::Kind::Danger).enabled(v.busy.is_none()))
            .clicked()
        {
            confirm = Some(Confirm::Kill {
                label: x.name.clone(),
                pids: vec![x.pid],
                ram: x.rss_anon,
                swap: x.swap,
                others: x.uid != my_uid,
            });
        }
    });
    if close {
        app.details = None;
    }
    if let Some(c) = confirm {
        app.confirm = Some(c);
    }
}
