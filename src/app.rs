use crate::canvas::{Mercator, PosterCanvas};
use crate::geocode::{Geocoder, Place, parse_coordinates};
use crate::overlay;
use eframe::egui;
use walkers::{
    HttpOptions, HttpTiles, Map, MapMemory, Position, Projector, lat_lon, sources::OpenStreetMap,
};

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
    geocoder: Geocoder,
    query: String,
    results: Vec<Place>,
    message: Option<String>,
    canvas: PosterCanvas,
    /// Recenter the canvas on the view and fit it on the next frame.
    fit_canvas: bool,
    /// The canvas frame on screen, from the previous frame.
    frame_rect: Option<egui::Rect>,
    dragging_canvas: bool,
}

impl ArtMapperApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut map_memory = MapMemory::default();
        map_memory.center_at(start_position());
        let _ = map_memory.set_zoom(START_ZOOM);

        Self {
            tiles: HttpTiles::with_options(OpenStreetMap, http_options(), cc.egui_ctx.clone()),
            map_memory,
            geocoder: Geocoder::new(USER_AGENT),
            query: String::new(),
            results: Vec::new(),
            message: None,
            canvas: PosterCanvas::new(START.0, START.1),
            fit_canvas: true,
            frame_rect: None,
            dragging_canvas: false,
        }
    }

    fn go_to(&mut self, lat: f64, lon: f64, zoom: f64) {
        self.map_memory.center_at(lat_lon(lat, lon));
        let _ = self.map_memory.set_zoom(zoom);
    }

    fn submit_query(&mut self, ctx: &egui::Context) {
        let query = self.query.trim().to_owned();
        if query.is_empty() {
            return;
        }
        if let Some((lat, lon)) = parse_coordinates(&query) {
            self.results.clear();
            self.message = None;
            self.go_to(lat, lon, self.map_memory.zoom());
        } else {
            self.message = None;
            self.geocoder.search(query, ctx.clone());
        }
    }

    fn receive_results(&mut self) {
        while let Some(result) = self.geocoder.poll() {
            match result {
                Ok(places) if places.is_empty() => {
                    self.results.clear();
                    self.message = Some("No places found.".to_owned());
                }
                Ok(places) => {
                    let first = &places[0];
                    self.go_to(first.lat, first.lon, first.zoom);
                    self.results = places;
                    self.message = None;
                }
                Err(err) => self.message = Some(err),
            }
        }
    }

    fn search_ui(&mut self, ui: &mut egui::Ui) {
        ui.label("Find a place or enter \"lat, lon\"");
        let response = ui.add(
            egui::TextEdit::singleline(&mut self.query)
                .hint_text("Minneapolis, MN")
                .desired_width(f32::INFINITY),
        );
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            let clicked = ui
                .add_enabled(!self.geocoder.is_busy(), egui::Button::new("Search"))
                .clicked();
            if self.geocoder.is_busy() {
                ui.spinner();
            }
            if (entered || clicked) && !self.geocoder.is_busy() {
                self.submit_query(ui.ctx());
            }
        });

        if let Some(message) = &self.message {
            ui.colored_label(ui.visuals().warn_fg_color, message);
        }

        let mut chosen = None;
        for (index, place) in self.results.iter().enumerate() {
            if ui
                .add(egui::Button::new(&place.name).wrap().frame(false))
                .on_hover_text(format!("{:.5}, {:.5}", place.lat, place.lon))
                .clicked()
            {
                chosen = Some(index);
            }
        }
        if let Some(place) = chosen.map(|i| self.results[i].clone()) {
            self.go_to(place.lat, place.lon, place.zoom);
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
        self.receive_results();
        let center = self.center();
        let zoom = self.map_memory.zoom();

        egui::Panel::left("controls")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                ui.heading("ArtMapper");
                ui.separator();
                self.search_ui(ui);
                ui.separator();
                ui.label(format!("Center: {:.5}, {:.5}", center.y(), center.x()));
                ui.label(format!("Zoom: {zoom:.1}"));
            });

        // Dragging inside the frame moves the canvas; dragging outside pans the map.
        let hover = ui.input(|i| i.pointer.hover_pos());
        let over_frame = matches!((self.frame_rect, hover), (Some(r), Some(p)) if r.contains(p));
        let panning = !(over_frame || self.dragging_canvas);

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                Map::new(
                    Some(&mut self.tiles),
                    &mut self.map_memory,
                    start_position(),
                )
                .panning(panning)
                .show(ui, |ui, response, projector, _memory| {
                    if std::mem::take(&mut self.fit_canvas) {
                        fit_canvas_to_view(&mut self.canvas, projector);
                    }

                    if response.drag_started() && over_frame {
                        self.dragging_canvas = true;
                    }
                    if self.dragging_canvas {
                        if response.dragged() {
                            move_canvas_by_pixels(
                                &mut self.canvas,
                                projector,
                                response.drag_delta(),
                            );
                        }
                        if !response.dragged() || response.drag_stopped() {
                            self.dragging_canvas = false;
                        }
                    }
                    if self.dragging_canvas {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    } else if over_frame {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }

                    let frame = overlay::canvas_screen_rect(projector, &self.canvas);
                    self.frame_rect = Some(frame);
                    overlay::paint_frame(
                        ui,
                        response.rect,
                        frame,
                        &canvas_label(&self.canvas),
                        over_frame || self.dragging_canvas,
                    );
                    draw_attribution(ui, response.rect);
                });
            });
    }
}

/// Centers the canvas on the view and scales it to fill most of it.
fn fit_canvas_to_view(canvas: &mut PosterCanvas, projector: &Projector) {
    let rect = projector.map_rect();
    let center = projector.unproject(rect.center().to_vec2());
    let north_west = projector.unproject(rect.left_top().to_vec2());
    let south_east = projector.unproject(rect.right_bottom().to_vec2());
    let nw = Mercator::from_lat_lon(north_west.y(), north_west.x());
    let se = Mercator::from_lat_lon(south_east.y(), south_east.x());
    canvas.center_lat = center.y();
    canvas.center_lon = center.x();
    canvas.fit_to_view((se.x - nw.x).abs(), (nw.y - se.y).abs(), 0.85);
}

/// Moves the canvas by a screen offset, following the pointer.
fn move_canvas_by_pixels(canvas: &mut PosterCanvas, projector: &Projector, delta: egui::Vec2) {
    let center = projector.project(lat_lon(canvas.center_lat, canvas.center_lon));
    let moved = projector.unproject(center + delta);
    canvas.center_lat = moved.y();
    canvas.center_lon = moved.x();
}

fn canvas_label(canvas: &PosterCanvas) -> String {
    format!(
        "{} × {} cm · 1:{}",
        format_number(canvas.width_mm / 10.0),
        format_number(canvas.height_mm / 10.0),
        format_number(canvas.scale_denominator()),
    )
}

/// Rounds to a whole number and groups thousands: 41234.6 → "41 235".
pub fn format_number(value: f64) -> String {
    let digits = format!("{:.0}", value.abs());
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    if value < -0.5 {
        out.insert(0, '-');
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers_with_thin_space_groups() {
        assert_eq!(format_number(41234.6), "41\u{2009}235");
        assert_eq!(format_number(950.0), "950");
        assert_eq!(format_number(1_000_000.0), "1\u{2009}000\u{2009}000");
    }
}
