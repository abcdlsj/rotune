mod api;
mod app;
mod player;
mod storage;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Coda")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Coda",
        options,
        Box::new(|creation_context| {
            Ok(Box::new(app::App::new(creation_context).map_err(
                Box::<dyn std::error::Error + Send + Sync>::from,
            )?))
        }),
    )
}
