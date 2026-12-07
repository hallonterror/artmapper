use eframe::egui;
use walkers::{HttpOptions, HttpTiles, Map, MapMemory, Position, lat_lon, sources::OpenStreetMap};

/// Downtown Minneapolis, the default starting point.
const START: (f64, f64) = (44.9778, -93.2650);
const START_ZOOM: f64 = 11.0;

/// Sent with every request to OpenStreetMap services, as their usage policies require.
pub const USER_AGENT: &str = concat!(
    "ArtMapper/",
    env!("CARGO_PKG_VERSION"),
    " (desktop map poster tool)"
);

pub struct ArtMapperApp {
    tiles: HttpTiles,
    map_memory: MapMemory,
}

impl ArtMapperApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut map_memory = MapMemory::default();
        map_memory.center_at(start_position());
        let _ = map_memory.set_zoom(START_ZOOM);

        Self {
            tiles: HttpTiles::with_options(OpenStreetMap, http_options(), cc.egui_ctx.clone()),
            map_memory,
        }
    }

    fn center(&self) -> Position {
        self.map_memory.detached().unwrap_or_else(start_position)
    }
}

fn start_position() -> Position {
    lat_lon(START.0, START.1)
}

fn http_options() -> HttpOptions {
    let cache = directories::ProjectDirs::from("", "", "ArtMapper")
        .map(|dirs| dirs.cache_dir().join("tiles"));
    HttpOptions {
        cache,
        user_agent: Some(walkers::HeaderValue::from_static(USER_AGENT)),
        ..Default::default()
    }
}

impl eframe::App for ArtMapperApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let center = self.center();
        let zoom = self.map_memory.zoom();

        egui::Panel::left("controls")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.heading("ArtMapper");
                ui.separator();
                ui.label(format!("Center: {:.5}, {:.5}", center.y(), center.x()));
                ui.label(format!("Zoom: {zoom:.1}"));
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                Map::new(Some(&mut self.tiles), &mut self.map_memory, start_position()).show(
                    ui,
                    |ui, response, _projector, _memory| {
                        draw_attribution(ui, response.rect);
                    },
                );
            });
    }
}

/// OpenStreetMap's tile policy requires visible attribution on the map.
fn draw_attribution(ui: &egui::Ui, rect: egui::Rect) {
    let text = "© OpenStreetMap contributors";
    let font = egui::FontId::proportional(11.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::BLACK);
    let pos = rect.right_bottom() - galley.size() - egui::vec2(6.0, 4.0);
    let bg = egui::Rect::from_min_size(pos, galley.size()).expand(3.0);
    ui.painter()
        .rect_filled(bg, 2.0, egui::Color32::from_white_alpha(200));
    ui.painter().galley(pos, galley, egui::Color32::BLACK);
}
