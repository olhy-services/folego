//! folego — monitor de sistema para notebooks que rodam IA local.

mod state;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("folego {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "folego {}\n\nUso: folego [--screenshots DIR]\n\n  --screenshots DIR  gera PNGs de cada aba em DIR e sai (para o README)",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let screenshots = args
        .iter()
        .position(|a| a == "--screenshots")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("folego")
            .with_app_id("io.github.olhy_services.folego")
            .with_inner_size(if screenshots.is_some() {
                [1280.0, 860.0]
            } else {
                [1180.0, 760.0]
            })
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "folego",
        options,
        Box::new(move |cc| {
            // FOLEGO_THEME=light|dark força o tema (screenshots); o padrão segue o sistema.
            match std::env::var("FOLEGO_THEME").as_deref() {
                Ok("light") => cc.egui_ctx.set_theme(egui::Theme::Light),
                Ok("dark") => cc.egui_ctx.set_theme(egui::Theme::Dark),
                _ => {}
            }
            Ok(Box::new(ui::FolegoApp::new(cc, screenshots)))
        }),
    )
}
