use crate::canvas::PosterCanvas;
use crate::finish::Finish;
use crate::geocode::{Geocoder, Place, parse_coordinates};
use crate::loader::{PreviewKey, PreviewRenderer, TileStatus, TileStore};
use crate::osm::tile::tiles_covering;
use crate::project::{self, Project};
use crate::style::Style;
use crate::ui::autofill::AutoFill;
use crate::ui::data::{MapDataPanel, Needs};
use crate::ui::export::ExportPanel;
use crate::ui::finish::{attribution_ui, border_ui, caption_ui, fade_ui, title_from_place};
use crate::ui::style::{layer_toggle_menu, style_ui};
use crate::ui::{kit, overlay};
use crate::units::{Settings, Units};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use walkers::{
    HttpOptions, HttpTiles, Map, MapMemory, Position, Projector, lat_lon, sources::OpenStreetMap,
};

/// Downtown Minneapolis, the default starting point.
const START: (f64, f64) = (44.9778, -93.2650);
const START_ZOOM: f64 = 11.0;

const SAVE: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);
const SAVE_AS: egui::KeyboardShortcut = egui::KeyboardShortcut::new(
    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
    egui::Key::S,
);
/// The side panel's narrowest width: room for Open, Save and Save as beside
/// the name.
const PANEL_MIN: f32 = 300.0;

const OPEN: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);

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
    /// The poster. Its center and scale follow the map view every frame.
    canvas: PosterCanvas,
    mode: Mode,
    style: Style,
    tile_store: TileStore,
    /// Map-data status from the latest preview frame, shown in the side panel.
    tile_status: Option<TileStatus>,
    preview: PreviewRenderer,
    /// Screen pixels per ground metre of the map view, kept while previewing
    /// so paper changes there behave like on the map (same area, new scale).
    view_pixels_per_meter: Option<f64>,
    /// Scale (metres per mm) to zoom the map to on the next frame, after
    /// opening a project.
    pending_scale: Option<f64>,
    /// Size of the map or preview area last frame, to notice the window or
    /// side panel resizing.
    view_size: Option<egui::Vec2>,
    /// App settings, such as the units, kept between runs.
    settings: Settings,
    project_path: Option<PathBuf>,
    project_message: Option<String>,
    data_panel: MapDataPanel,
    export_panel: ExportPanel,
    finish: Finish,
    frame_overlay: overlay::FrameOverlay,
    autofill: AutoFill,
    /// The poster as last saved or opened (or as first shown), to tell
    /// whether there are changes worth asking about before closing.
    saved: Option<Project>,
    frames: u64,
    /// Waiting for an answer to "Save changes?" before doing this.
    pending: Option<Pending>,
    /// The person chose to close; let the next close request through.
    allow_close: bool,
    window_title: String,
}

/// What to do once unsaved changes are dealt with.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pending {
    Close,
    /// Pick a project to open.
    Open,
    /// Open this project (from Finder, a drop or the command line).
    OpenFile(PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Placing the poster: pan and zoom the map under the frame.
    Place,
    /// Looking at the rendered poster.
    Preview,
}

impl ArtMapperApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::text::preload();
        crate::ui::kit::apply(&cc.egui_ctx);
        crate::open_requests::set_context(&cc.egui_ctx);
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
            mode: Mode::Place,
            style: Style::classic(),
            tile_store: TileStore::new(cache_dir()),
            tile_status: None,
            preview: PreviewRenderer::default(),
            view_pixels_per_meter: None,
            pending_scale: None,
            view_size: None,
            settings: Settings::load(),
            project_path: None,
            project_message: None,
            data_panel: MapDataPanel::new(cache_dir(), USER_AGENT),
            export_panel: ExportPanel::default(),
            finish: Finish::default(),
            frame_overlay: overlay::FrameOverlay::default(),
            autofill: AutoFill::default(),
            saved: None,
            frames: 0,
            pending: None,
            allow_close: false,
            window_title: String::new(),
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

    /// Names the poster after a place found by search, unless the user has
    /// typed a title of their own.
    fn suggest_title(&mut self, place: &Place) {
        self.autofill.place_chosen(
            title_from_place(&place.name),
            place.lat,
            place.lon,
            &mut self.finish.caption,
        );
    }

    fn receive_results(&mut self) {
        while let Some(result) = self.geocoder.poll() {
            match result {
                Ok(places) if places.is_empty() => {
                    self.results.clear();
                    self.message = Some("No places found.".to_owned());
                }
                Ok(places) => {
                    let first = places[0].clone();
                    self.go_to(first.lat, first.lon, first.zoom);
                    self.suggest_title(&first);
                    self.results = places;
                    self.message = None;
                }
                Err(err) => self.message = Some(err),
            }
        }
    }

    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        let canvas = &mut self.canvas;

        let mut units = self.settings.units;
        kit::row(ui, "Units", |ui| {
            if kit::segmented(ui, &mut units, &Units::ALL).changed() {
                self.settings.units = units;
                self.settings.save();
                units.publish(ui.ctx());
            }
        });

        let presets = units.paper_presets();
        let preset = canvas.preset_index(units);
        let selected = preset.map_or("Custom", |i| presets[i].0);
        kit::row(ui, "Paper", |ui| {
            kit::combo("paper", ui, selected).show_ui(ui, |ui| {
                for (index, &(name, short, long)) in presets.iter().enumerate() {
                    if ui.selectable_label(preset == Some(index), name).clicked() {
                        canvas.set_paper(short, long);
                    }
                }
            });
        });

        kit::row(ui, "Size", |ui| {
            let unit = units.paper();
            // 5 cm to 3 m, in steps of 5 mm.
            let (range, speed) = (50.0 / unit.mm..=3000.0 / unit.mm, 5.0 / unit.mm);
            let field = egui::vec2(
                (ui.available_width() - 2.0 * ui.spacing().item_spacing.x - 10.0) / 2.0,
                kit::ROW_HEIGHT - 4.0,
            );
            ui.add_sized(
                field,
                unit.drag_value(&mut canvas.width_mm, range.clone(), speed),
            );
            ui.label("×");
            ui.add_sized(field, unit.drag_value(&mut canvas.height_mm, range, speed));
        });

        kit::row(ui, "Orientation", |ui| {
            let mut landscape = canvas.is_landscape();
            if kit::segmented(
                ui,
                &mut landscape,
                &[(false, "Portrait"), (true, "Landscape")],
            )
            .changed()
            {
                canvas.rotate_paper();
            }
        });

        let mut meters_per_mm = canvas.meters_per_mm;
        let placing = self.mode == Mode::Place;
        let changed = kit::row(ui, "Scale", |ui| {
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add_enabled(
                placing,
                egui::Slider::new(&mut meters_per_mm, 1.0..=2000.0)
                    .logarithmic(true)
                    .show_value(false),
            )
            .on_hover_text("Same as zooming the map")
            .on_disabled_hover_text("Go back to the map to change the scale")
            .changed()
        });
        if changed {
            // Halving metres per millimetre means zooming in one level.
            let zoom = self.map_memory.zoom() + (canvas.meters_per_mm / meters_per_mm).log2();
            let _ = self.map_memory.set_zoom(zoom);
        }
        let map = canvas.map_rect_mm();
        let ground_w = (map.max.x - map.min.x) * canvas.meters_per_mm;
        let ground_h = (map.max.y - map.min.y) * canvas.meters_per_mm;
        kit::note(
            ui,
            format!(
                "{}  ·  1:{}\n{} × {}  ·  {:.4}, {:.4}",
                units.scale_line(canvas.meters_per_mm),
                format_number(canvas.scale_denominator()),
                units.ground(ground_w),
                units.ground(ground_h),
                canvas.center_lat,
                canvas.center_lon
            ),
        );
    }

    fn project_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.set_min_height(kit::ROW_HEIGHT + 4.0);
            ui.label(egui::RichText::new("ArtMapper").font(kit::semibold(15.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Save as…")
                    .on_hover_text(format!(
                        "Save to a new file, keeping the old one ({})",
                        ui.ctx().format_shortcut(&SAVE_AS)
                    ))
                    .clicked()
                {
                    self.save_project(true);
                }
                if ui
                    .button("Save")
                    .on_hover_text(format!(
                        "Save the project ({})",
                        ui.ctx().format_shortcut(&SAVE)
                    ))
                    .clicked()
                {
                    self.save_project(false);
                }
                if ui
                    .button("Open…")
                    .on_hover_text(format!(
                        "Open a project ({})",
                        ui.ctx().format_shortcut(&OPEN)
                    ))
                    .clicked()
                {
                    self.request_open();
                }
            });
        });
        // An error if the last open or save failed, else the file name.
        let line = self.project_message.clone().or_else(|| {
            let name = self.project_path.as_deref().and_then(file_name);
            match (name, self.has_changes()) {
                (Some(name), true) => Some(format!("{name} · edited")),
                (Some(name), false) => Some(name),
                (None, true) => Some("Not saved".into()),
                (None, false) => None,
            }
        });
        if let Some(line) = line {
            ui.label(egui::RichText::new(line).size(11.0).color(kit::FAINT));
        }
    }

    fn current_project(&self) -> Project {
        Project::new(self.canvas.clone(), self.style.clone(), self.finish.clone())
    }

    /// Whether the poster differs from the saved (or first shown) one.
    fn has_changes(&self) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|saved| !saved.same_poster(&self.current_project()))
    }

    fn request_open(&mut self) {
        if self.has_changes() {
            self.pending = Some(Pending::Open);
        } else {
            self.open_project();
        }
    }

    /// Asks whether to save changes before closing or opening another
    /// project.
    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        let name = self
            .project_path
            .as_deref()
            .and_then(file_name)
            .map_or("this poster".to_owned(), |n| format!("“{n}”"));
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("unsaved-changes")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.label(
                egui::RichText::new(format!("Save changes to {name}?")).font(kit::semibold(14.0)),
            );
            ui.add_space(2.0);
            kit::hint(
                ui,
                match pending {
                    Pending::Close => "Your changes are lost if you close without saving.",
                    Pending::Open | Pending::OpenFile(_) => {
                        "Your changes are lost if you open another project without saving."
                    }
                },
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = egui::Button::new(
                        egui::RichText::new(if self.project_path.is_some() {
                            "Save"
                        } else {
                            "Save…"
                        })
                        .font(kit::semibold(12.5))
                        .color(egui::Color32::from_gray(0x16)),
                    )
                    .fill(kit::ACCENT)
                    .min_size(egui::vec2(80.0, kit::ROW_HEIGHT));
                    if ui.add(save).clicked() {
                        choice = Some(true);
                    }
                    let wide = egui::vec2(80.0, kit::ROW_HEIGHT);
                    if ui
                        .add(egui::Button::new("Don't save").min_size(wide))
                        .clicked()
                    {
                        choice = Some(false);
                    }
                    if ui.add(egui::Button::new("Cancel").min_size(wide)).clicked() {
                        self.pending = None;
                    }
                });
            });
        });
        if modal.should_close() && choice.is_none() {
            self.pending = None;
        }
        let proceed = match choice {
            // Staying put if the save dialog was cancelled.
            Some(true) => self.save_project(false),
            Some(false) => true,
            None => false,
        };
        if proceed {
            self.pending = None;
            match pending {
                Pending::Close => {
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Pending::Open => self.open_project(),
                Pending::OpenFile(path) => self.open_path(path),
            }
        }
    }

    /// Keyboard shortcuts, the close button and the window title.
    fn handle_window(&mut self, ctx: &egui::Context) {
        let (save_as, save, open) = ctx.input_mut(|i| {
            (
                i.consume_shortcut(&SAVE_AS),
                i.consume_shortcut(&SAVE),
                i.consume_shortcut(&OPEN),
            )
        });
        if save_as {
            self.save_project(true);
        } else if save {
            self.save_project(false);
        }
        if open {
            self.request_open();
        }
        // Projects from Finder, the command line or dropped on the window;
        // the last one wins.
        let mut files = crate::open_requests::take();
        ctx.input(|i| files.extend(i.raw.dropped_files.iter().map(|f| f.path().to_owned())));
        if let Some(path) = files
            .into_iter()
            .rfind(|p| p.extension().is_some_and(|e| e == project::EXTENSION))
        {
            self.request_open_file(path);
        }

        // The first frames settle the map view; what is shown then is the
        // starting point for "changes".
        self.frames += 1;
        if self.saved.is_none() && self.frames > 3 {
            self.saved = Some(self.current_project());
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.has_changes()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Close);
        }

        let name = self
            .project_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned());
        let title = match (name, self.has_changes()) {
            (Some(name), true) => format!("{name} — edited — ArtMapper"),
            (Some(name), false) => format!("{name} — ArtMapper"),
            (None, _) => "ArtMapper".to_owned(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn open_project(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("ArtMapper project", &[project::EXTENSION])
            .pick_file()
        {
            self.open_path(path);
        }
    }

    /// Opens `path` now, or after asking about unsaved changes.
    fn request_open_file(&mut self, path: PathBuf) {
        if self.has_changes() {
            self.pending = Some(Pending::OpenFile(path));
        } else {
            self.open_path(path);
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        match Project::load(&path) {
            Ok(project) => {
                self.map_memory.center_at(lat_lon(
                    project.canvas.center_lat,
                    project.canvas.center_lon,
                ));
                self.pending_scale = Some(project.canvas.meters_per_mm);
                self.canvas = project.canvas.clone();
                self.style = project.style.clone();
                self.finish = project.finish.clone();
                self.mode = Mode::Place;
                self.project_message = None;
                self.project_path = Some(path);
                self.saved = Some(project);
            }
            Err(err) => self.project_message = Some(err),
        }
    }

    /// Saves to the project's file, asking for one when there is none yet
    /// or when `choose` is set (Save as). Returns whether it was saved.
    fn save_project(&mut self, choose: bool) -> bool {
        let path = match self.project_path.clone() {
            Some(path) if !choose => path,
            _ => {
                // Named after the caption, so a poster of another place
                // gets its own file, next to the current one.
                let stem = crate::ui::export::caption_stem(&self.finish).unwrap_or("poster".into());
                let suggested = format!("{stem}.{}", project::EXTENSION);
                let mut dialog = rfd::FileDialog::new();
                if let Some(dir) = self.project_path.as_deref().and_then(Path::parent) {
                    dialog = dialog.set_directory(dir);
                }
                let Some(path) = dialog
                    .add_filter("ArtMapper project", &[project::EXTENSION])
                    .set_file_name(suggested)
                    .save_file()
                else {
                    return false;
                };
                path
            }
        };
        let project = self.current_project();
        match project.save(&path) {
            Ok(()) => {
                self.project_message = None;
                self.project_path = Some(path);
                self.saved = Some(project);
                true
            }
            Err(err) => {
                self.project_message = Some(err);
                false
            }
        }
    }

    fn mode_ui(&mut self, ui: &mut egui::Ui, status: Option<&TileStatus>, needs: &Needs) {
        ui.add_space(8.0);
        self.data_panel.downloads_ui(ui, needs);
        match self.mode {
            Mode::Place => {
                let ready = needs.is_ready();
                let button = if ready {
                    kit::primary_button(ui, true, "Preview poster")
                } else {
                    kit::wide_button(ui, false, "Preview poster")
                };
                if button
                    .on_hover_text("Draw the poster from the downloaded map data")
                    .on_disabled_hover_text("Download the map data for this area first")
                    .clicked()
                {
                    self.tile_store.retry();
                    self.mode = Mode::Preview;
                }
            }
            Mode::Preview => {
                // The drawing spinner sits inside the button, so nothing
                // below moves while the preview redraws (every keystroke in
                // a caption field).
                let drawing =
                    matches!(status, Some(TileStatus::Ready(_))) && self.preview.is_rendering();
                let button = kit::primary_button(ui, true, "Back to map");
                if drawing {
                    kit::spinner_in(ui, button.rect, egui::Color32::from_gray(0x40));
                }
                if button.clicked() {
                    self.mode = Mode::Place;
                }
            }
        }

        match status {
            Some(TileStatus::Loading { done, total }) => {
                ui.add(
                    egui::ProgressBar::new(*done as f32 / (*total).max(1) as f32)
                        .text(format!("Reading map data: {done} of {total} tiles")),
                );
            }
            Some(TileStatus::Failed) => {
                for error in self.tile_store.errors() {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                if kit::wide_button(ui, true, "Try again").clicked() {
                    self.tile_store.retry();
                }
            }
            _ => {}
        }
    }

    fn search_ui(&mut self, ui: &mut egui::Ui) {
        // Button first, from the right, so the field takes what is left.
        let (entered, clicked) = ui
            .horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let busy = self.geocoder.is_busy();
                    let clicked = ui.add_enabled(!busy, egui::Button::new("Search")).clicked();
                    if busy {
                        ui.spinner();
                    }
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .id(egui::Id::unique("place-search"))
                            .hint_text("Find a place, or lat, lon")
                            .desired_width(ui.available_width()),
                    );
                    let entered =
                        response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    (entered, clicked)
                })
                .inner
            })
            .inner;
        if (entered || clicked) && !self.geocoder.is_busy() {
            self.submit_query(ui.ctx());
        }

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
            self.suggest_title(&place);
        }
    }
}

fn start_position() -> Position {
    lat_lon(START.0, START.1)
}

fn file_name(path: &std::path::Path) -> Option<String> {
    Some(path.file_name()?.to_string_lossy().into_owned())
}

pub fn cache_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", "ArtMapper")
        .map(|dirs| dirs.cache_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("ArtMapper"))
}

fn http_options() -> HttpOptions {
    HttpOptions {
        cache: Some(cache_dir().join("tiles")),
        user_agent: Some(walkers::HeaderValue::from_static(USER_AGENT)),
        ..Default::default()
    }
}

impl eframe::App for ArtMapperApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.settings.units.publish(ui.ctx());
        self.handle_window(ui.ctx());
        self.confirm_ui(ui.ctx());
        self.receive_results();
        self.autofill.update(
            &self.canvas,
            &mut self.finish.caption,
            &mut self.geocoder,
            ui.ctx(),
        );

        if self.mode == Mode::Place {
            self.tile_status = None;
        }
        let status = self.tile_status.clone();
        let needs = {
            let b = self.canvas.bounds();
            let tiles = tiles_covering(b.south, b.west, b.north, b.east);
            self.data_panel
                .needs(ui.ctx(), &mut self.tile_store, &tiles)
        };

        egui::Panel::left("controls")
            .resizable(true)
            // Narrower than this, the layer rows no longer fit; at the
            // default width every layer name shows in full.
            .size_range(PANEL_MIN..=640.0)
            .default_size(340.0)
            .frame(
                egui::Frame::new()
                    .fill(kit::PANEL)
                    .inner_margin(egui::Margin::symmetric(12, 8)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.project_ui(ui);
                    kit::section(ui, "Place", |ui| {
                        ui.add_enabled_ui(self.mode == Mode::Place, |ui| self.search_ui(ui));
                    });
                    kit::section(ui, "Poster", |ui| self.canvas_ui(ui));
                    self.mode_ui(ui, status.as_ref(), &needs);
                    kit::section(ui, "Style", |ui| style_ui(ui, &mut self.style));
                    kit::section(ui, "Caption", |ui| {
                        caption_ui(ui, &mut self.canvas, &mut self.finish);
                    });
                    kit::section(ui, "Border", |ui| {
                        border_ui(ui, &mut self.canvas);
                        attribution_ui(ui, &mut self.finish);
                    });
                    kit::section(ui, "Fade", |ui| fade_ui(ui, &mut self.finish));
                    kit::section(ui, "Export", |ui| {
                        let data = match &status {
                            Some(TileStatus::Ready(data)) => Some(Arc::clone(data)),
                            _ => None,
                        };
                        self.export_panel.ui(
                            ui,
                            &self.canvas,
                            &self.style,
                            &self.finish,
                            self.project_path.as_deref(),
                            data,
                        );
                    });
                    kit::section(ui, "Map data", |ui| {
                        self.data_panel.ui(ui, &self.tile_store, &needs);
                    });
                    ui.add_space(12.0);
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| match self.mode {
                Mode::Place => self.place_view(ui),
                Mode::Preview => self.preview_view(ui),
            });
    }
}

impl ArtMapperApp {
    /// When the map area changes size (the window is resized or maximized,
    /// or the side panel dragged), the frame grows or shrinks with it.
    /// Zooming the map by as much keeps the poster on exactly the same
    /// area and scale.
    fn keep_area_on_resize(&mut self, rect: egui::Rect) {
        let size = rect.size();
        let Some(old) = self.view_size.replace(size) else {
            return;
        };
        if old == size {
            return;
        }
        let (w, h) = (self.canvas.width_mm, self.canvas.height_mm);
        let before = overlay::frame_layout(egui::Rect::from_min_size(rect.min, old), w, h);
        let after = overlay::frame_layout(rect, w, h);
        if before.width() < 1.0 || after.width() < 1.0 {
            return;
        }
        let ratio = f64::from(after.width() / before.width());
        let _ = self
            .map_memory
            .set_zoom(self.map_memory.zoom() + ratio.log2());
        self.map_memory
            .center_at(lat_lon(self.canvas.center_lat, self.canvas.center_lon));
        if let Some(pixels_per_meter) = &mut self.view_pixels_per_meter {
            *pixels_per_meter *= ratio;
        }
    }

    fn place_view(&mut self, ui: &mut egui::Ui) {
        self.keep_area_on_resize(ui.max_rect());
        let mut zoom_change = None;
        Map::new(
            Some(&mut self.tiles),
            &mut self.map_memory,
            start_position(),
        )
        .show(ui, |ui, response, projector, _memory| {
            let frame =
                overlay::frame_layout(response.rect, self.canvas.width_mm, self.canvas.height_mm);
            self.view_pixels_per_meter =
                Some(sync_canvas_with_view(&mut self.canvas, projector, frame));
            if let Some(target) = self.pending_scale.take() {
                // Zooming in one level halves the metres per millimetre.
                zoom_change = Some((self.canvas.meters_per_mm / target).log2());
                ui.ctx().request_repaint();
            }
            self.frame_overlay
                .paint(ui, frame, &self.canvas, &self.style, &self.finish);
            overlay::paint_frame(
                ui,
                response.rect,
                frame,
                &canvas_label(&self.canvas, self.settings.units),
            );
            draw_attribution(ui, response.rect);
            response.context_menu(|ui| layer_toggle_menu(ui, &mut self.style));
        });
        if let Some(change) = zoom_change {
            let _ = self.map_memory.set_zoom(self.map_memory.zoom() + change);
        }
    }

    fn preview_view(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        self.keep_area_on_resize(rect);
        ui.painter()
            .rect_filled(rect, 0.0, egui::Color32::from_gray(60));
        let frame = overlay::frame_layout(rect, self.canvas.width_mm, self.canvas.height_mm);
        ui.painter().rect_filled(frame, 0.0, egui::Color32::WHITE);

        // Same rule as on the map: the frame covers the same ground, so a
        // paper change alters the scale, not the area.
        if let Some(pixels_per_meter) = self.view_pixels_per_meter {
            self.canvas.meters_per_mm = scale_for_frame(frame, pixels_per_meter, &self.canvas);
        }
        let b = self.canvas.bounds();
        let tiles = tiles_covering(b.south, b.west, b.north, b.east);
        let status = self.tile_store.request(tiles, ui.ctx());
        self.tile_status = Some(status.clone());

        if let TileStatus::Ready(data) = status {
            let pixels_per_point = ui.ctx().pixels_per_point();
            let key = PreviewKey {
                canvas: self.canvas.clone(),
                style: self.style.clone(),
                px_per_mm: frame.width() * pixels_per_point / self.canvas.width_mm as f32,
                data: Arc::as_ptr(&data) as usize,
            };
            self.preview.update(key, data, ui.ctx());
        }
        if let Some(texture) = &self.preview.texture {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter()
                .image(texture.id(), frame, uv, egui::Color32::WHITE);
            // Caption, border and fades on top, as on the map view: cheap
            // to redraw, so their controls respond at once.
            self.frame_overlay
                .paint(ui, frame, &self.canvas, &self.style, &self.finish);
        }

        overlay::paint_frame(
            ui,
            rect,
            frame,
            &canvas_label(&self.canvas, self.settings.units),
        );
        draw_attribution(ui, rect);
        ui.interact(
            rect,
            ui.scope_id().with("poster-preview"),
            egui::Sense::click(),
        )
        .on_hover_text("Right-click to show or hide layers")
        .context_menu(|ui| layer_toggle_menu(ui, &mut self.style));
    }
}

/// The frame is fixed on screen, so the poster's center and scale come from
/// the map view. Returns the view's pixels per ground metre.
fn sync_canvas_with_view(
    canvas: &mut PosterCanvas,
    projector: &Projector,
    frame: egui::Rect,
) -> f64 {
    let center = projector.unproject(frame.center().to_vec2());
    let pixels_per_meter = f64::from(projector.scale_pixel_per_meter(center));
    canvas.center_lat = center.y();
    canvas.center_lon = center.x();
    canvas.meters_per_mm = scale_for_frame(frame, pixels_per_meter, canvas);
    pixels_per_meter
}

/// Ground metres per paper millimetre when the frame shows the map at
/// `pixels_per_meter`.
fn scale_for_frame(frame: egui::Rect, pixels_per_meter: f64, canvas: &PosterCanvas) -> f64 {
    f64::from(frame.width()) / pixels_per_meter / canvas.width_mm
}

fn canvas_label(canvas: &PosterCanvas, units: Units) -> String {
    let unit = units.paper();
    let w = unit.format(canvas.width_mm);
    let number = w.trim_end_matches(unit.suffix).trim_end();
    format!(
        "{number} × {} · 1:{}",
        unit.format(canvas.height_mm),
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

#[cfg(test)]
mod focus_tests {
    use super::*;
    use egui::accesskit::Role;

    fn input(events: Vec<egui::Event>, height: f32) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, height),
            )),
            events,
            ..Default::default()
        }
    }

    /// Typing into the caption title keeps the field focused even when rows
    /// above it come and go between keystrokes, as "Drawing…" does while the
    /// preview renders.
    #[test]
    fn typing_keeps_focus_when_the_panel_changes() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = ArtMapperApp::new(&cc);
        let mut frame = eframe::Frame::_new_kittest();
        let mut run = |app: &mut ArtMapperApp, events, height| {
            let mut out = ctx.run_ui(input(events, height), |ui| {
                eframe::App::ui(app, ui, &mut frame)
            });
            out.textures_delta.clear();
            out
        };
        let out = run(&mut app, vec![], 3000.0);
        let update = out.platform_output.accesskit_update.expect("accesskit");
        let title = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == Role::TextInput && n.placeholder() == Some("MINNEAPOLIS"))
            .and_then(|(_, n)| n.bounds())
            .expect("title field");
        let at = egui::pos2(
            ((title.x0 + title.x1) / 2.0) as f32,
            ((title.y0 + title.y1) / 2.0) as f32,
        );
        let click = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut app,
            vec![egui::Event::PointerMoved(at), click(true)],
            3000.0,
        );
        run(&mut app, vec![click(false)], 3000.0);
        // No place lookups from tests.
        app.finish.caption.auto = Default::default();
        for (i, c) in ["S", "T", "P"].into_iter().enumerate() {
            // A status row above the caption appears and disappears.
            app.project_message = (i % 2 == 0).then(|| "Saved poster.artmap".to_owned());
            run(&mut app, vec![egui::Event::Text(c.into())], 3000.0);
            run(&mut app, vec![], 3000.0);
        }
        assert_eq!(app.finish.caption.title, "STP");
    }

    /// Starts the app and waits for the caption to fill itself in from the
    /// map (one Nominatim request): `cargo test -- --ignored fills_in_the_caption`.
    #[test]
    #[ignore = "needs the network"]
    fn fills_in_the_caption() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = ArtMapperApp::new(&cc);
        let mut frame = eframe::Frame::_new_kittest();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while app.finish.caption.detail.is_empty() {
            assert!(std::time::Instant::now() < deadline, "timed out");
            let mut out = ctx.run_ui(input(vec![], 900.0), |ui| {
                eframe::App::ui(&mut app, ui, &mut frame)
            });
            out.textures_delta.clear();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let caption = &app.finish.caption;
        eprintln!(
            "{} / {} / {}",
            caption.title, caption.subtitle, caption.detail
        );
        assert_eq!(caption.title, "MINNEAPOLIS");
        assert_eq!(caption.detail, "MINNESOTA");
        assert!(caption.subtitle.contains("° N"));
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    /// The side panel is resizable and grows to fit what it holds. A control
    /// that asks for a bit more than the width it has makes the panel grow
    /// on every frame, squeezing the map. Its width must settle.
    #[test]
    fn the_side_panel_keeps_its_width() {
        for (width, preview) in [(900.0, false), (1400.0, false), (1400.0, true)] {
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(width, 800.0))
                .with_pixels_per_point(2.0)
                .with_accessibility_check(false)
                .build_eframe(|cc| {
                    let mut app = ArtMapperApp::new(cc);
                    app.finish.caption.auto = Default::default();
                    app.finish.caption.title = "MINNEAPOLIS–SAINT PAUL METROPOLITAN".into();
                    app.finish.caption.subtitle = "44.9778° N · 93.2650° W".into();
                    app.query = "Minneapolis, Hennepin County, Minnesota, United States".into();
                    if preview {
                        app.mode = Mode::Preview;
                    }
                    app
                });
            harness.run_steps(3);
            let before = harness.get_by_label("Save").rect().right();
            harness.run_steps(30);
            let after = harness.get_by_label("Save").rect().right();
            assert!((after - before).abs() < 0.5, "{before} -> {after}");
        }
    }
    /// Open, Save and Save as fit beside the name in the narrowest panel.
    #[test]
    fn project_buttons_fit_the_narrowest_panel() {
        let ctx = egui::Context::default();
        kit::apply(&ctx);
        let app = ArtMapperApp::new(&eframe::CreationContext::_new_kittest(ctx));
        // The panel's narrowest content width, less its margins (12 a side)
        // and scroll bar (10), plus the harness's own margins (8 a side).
        let width = PANEL_MIN - 24.0 - 10.0 + 16.0;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(width, 80.0))
            .with_context_setup(kit::apply)
            .with_accessibility_check(false)
            .build_ui_state(|ui, app: &mut ArtMapperApp| app.project_ui(ui), app);
        harness.run_steps(2);
        let name = harness.get_by_label("ArtMapper").rect();
        let open = harness.get_by_label("Open…").rect();
        let save_as = harness.get_by_label("Save as…").rect();
        let save = harness.get_by_label("Save").rect();
        assert!(name.right() < open.left(), "{name:?} {open:?}");
        assert!(open.right() < save.left() && save.right() < save_as.left());
        assert!(save_as.right() <= width - 8.0);
    }
}

#[cfg(test)]
mod resize_tests {
    use super::*;

    /// Maximizing or resizing the window keeps the poster on the same area:
    /// same centre, same scale, on the map and in the preview.
    #[test]
    fn resizing_the_window_keeps_the_poster_area() {
        for preview in [false, true] {
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(1100.0, 760.0))
                .with_accessibility_check(false)
                .build_eframe(|cc| ArtMapperApp::new(cc));
            harness.run_steps(5);
            if preview {
                harness.state_mut().mode = Mode::Preview;
                harness.run_steps(2);
            }
            let before = harness.state().canvas.clone();
            harness.set_size(egui::vec2(1700.0, 1050.0));
            harness.run_steps(3);
            if preview {
                harness.state_mut().mode = Mode::Place;
                harness.run_steps(3);
            }
            let after = &harness.state().canvas;
            let scale = after.meters_per_mm / before.meters_per_mm;
            assert!(
                (scale - 1.0).abs() < 1e-3,
                "preview {preview}: scale {scale}"
            );
            assert!((after.center_lat - before.center_lat).abs() < 1e-6);
            assert!((after.center_lon - before.center_lon).abs() < 1e-6);
        }
    }
}

#[cfg(test)]
mod unsaved_tests {
    use super::*;

    fn frame(ctx: &egui::Context, app: &mut ArtMapperApp, close: bool) -> egui::FullOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 900.0),
            )),
            ..Default::default()
        };
        if close {
            input
                .viewports
                .entry(egui::ViewportId::ROOT)
                .or_default()
                .events
                .push(egui::ViewportEvent::Close);
        }
        let mut frame = eframe::Frame::_new_kittest();
        let mut out = ctx.run_ui(input, |ui| eframe::App::ui(app, ui, &mut frame));
        out.textures_delta.clear();
        out
    }

    fn cancels_close(out: &egui::FullOutput) -> bool {
        out.viewport_output
            .get(&egui::ViewportId::ROOT)
            .is_some_and(|v| v.commands.contains(&egui::ViewportCommand::CancelClose))
    }

    #[test]
    fn closing_asks_only_when_something_changed() {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = ArtMapperApp::new(&cc);
        app.finish.caption.auto = Default::default();
        for _ in 0..5 {
            frame(&ctx, &mut app, false);
        }
        assert!(!app.has_changes());
        let out = frame(&ctx, &mut app, true);
        assert!(!cancels_close(&out));
        assert_eq!(app.pending, None);

        app.style = crate::style::Preset::Night.style();
        assert!(app.has_changes());
        let out = frame(&ctx, &mut app, true);
        assert!(cancels_close(&out));
        assert_eq!(app.pending, Some(Pending::Close));
    }
}

#[cfg(test)]
mod look {
    use super::*;

    /// Draws the window offscreen to a PNG, to look at the side panel:
    /// `ARTMAPPER_SHOT=/tmp/x.png cargo test -- --ignored window_screenshot`.
    #[test]
    #[ignore = "writes a picture for a person to look at"]
    fn window_screenshot() {
        let path = std::env::var("ARTMAPPER_SHOT").unwrap_or("window.png".into());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1100.0, 1500.0))
            .with_accessibility_check(false)
            .with_pixels_per_point(2.0)
            .build_eframe(|cc| {
                let mut app = ArtMapperApp::new(cc);
                app.finish.caption.auto = Default::default();
                app.finish.caption.title = "MINNEAPOLIS".into();
                app
            });
        harness.run_steps(4);
        let image = harness.render().expect("render");
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(image.as_raw()).unwrap();
        writer.finish().unwrap();
        std::fs::write(path, out).unwrap();
    }

    /// The window as shown in the readme: a Minneapolis poster in Preview.
    /// `cargo test --release -- --ignored readme_screenshot`, which writes
    /// `docs/images/window.png` (or `ARTMAPPER_SHOT`).
    #[test]
    #[ignore = "needs the imported Minnesota region; writes the readme picture"]
    fn readme_screenshot() {
        let path = std::env::var("ARTMAPPER_SHOT").unwrap_or("docs/images/window.png".into());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1280.0, 860.0))
            .with_accessibility_check(false)
            .with_pixels_per_point(2.0)
            .build_eframe(|cc| {
                let mut app = ArtMapperApp::new(cc);
                app.canvas.center_lat = 44.9640;
                app.canvas.meters_per_mm = 28.0;
                app.finish.caption.auto = Default::default();
                app.finish.caption.title = "MINNEAPOLIS".into();
                app.finish.caption.subtitle = "44.9640° N · 93.2650° W".into();
                app.finish.caption.detail = "MINNESOTA".into();
                app.query = "Minneapolis".into();
                app.mode = Mode::Preview;
                app
            });
        let start = std::time::Instant::now();
        loop {
            harness.run_steps(1);
            let app = harness.state();
            if app.preview.texture.is_some() && !app.preview.is_rendering() {
                break;
            }
            assert!(
                start.elapsed().as_secs() < 120,
                "the preview did not finish"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        harness.run_steps(3);
        let image = harness.render().expect("render");
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(image.as_raw()).unwrap();
        writer.finish().unwrap();
        std::fs::write(path, out).unwrap();
    }
}
