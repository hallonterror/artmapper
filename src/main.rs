// A release build on Windows opens no console window next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas;
mod export;
mod finish;
#[cfg(test)]
mod gallery;
mod geocode;
mod geom;
#[cfg(test)]
mod icon;
mod loader;
#[cfg(target_os = "macos")]
mod macos;
mod net;
mod open_requests;
mod osm;
mod project;
mod render;
mod scene;
mod style;
mod text;
mod ui;
mod units;

fn main() -> eframe::Result {
    // `artmapper poster.artmap`, and how Windows and Linux pass a
    // double-clicked file.
    open_requests::push(std::env::args_os().skip(1).map(Into::into));
    #[cfg(target_os = "macos")]
    macos::install();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("ArtMapper")
            .with_inner_size([1280.0, 860.0])
            // Asked for outright rather than left to the defaults: on
            // Windows, minimize and maximize have shown up greyed out.
            .with_resizable(true)
            .with_minimize_button(true)
            .with_maximize_button(true)
            .with_icon(window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "ArtMapper",
        options,
        Box::new(|cc| Ok(Box::new(app::ArtMapperApp::new(cc)))),
    )
}

/// The icon for the window and the taskbar. The Mac app takes its icon from
/// the bundle; this one shows when it runs without one (`cargo run`).
fn window_icon() -> eframe::egui::IconData {
    #[cfg(target_os = "macos")]
    let png = include_bytes!("../packaging/macos/icon.png");
    #[cfg(not(target_os = "macos"))]
    let png = include_bytes!("../packaging/windows/icon-256.png");
    eframe::icon_data::from_png_bytes(png).unwrap_or_default()
}
