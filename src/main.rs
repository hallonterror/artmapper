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
#[cfg(test)]
mod icon;
mod loader;
#[cfg(target_os = "macos")]
mod macos;
mod open_requests;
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
    // `artmapper poster.artmap`, and how Windows and Linux pass a
    // double-clicked file.
    open_requests::push(std::env::args_os().skip(1).map(Into::into));
    #[cfg(target_os = "macos")]
    macos::install();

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
