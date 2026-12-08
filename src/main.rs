mod app;
mod autofill;
mod canvas;
mod data_ui;
mod export;
mod export_ui;
mod finish;
mod finish_ui;
mod geocode;
mod geom;
mod loader;
mod osm;
mod overlay;
mod project;
mod render;
mod scene;
mod style;
mod style_ui;
mod text;
mod ui_kit;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("ArtMapper")
            .with_inner_size([1280.0, 860.0]),
        ..Default::default()
    };

    eframe::run_native(
        "ArtMapper",
        options,
        Box::new(|cc| Ok(Box::new(app::ArtMapperApp::new(cc)))),
    )
}
