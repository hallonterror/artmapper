//! The "Export" section of the side panel. Exports run on a background
//! thread; a big PNG can take a while.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui;

use crate::canvas::PosterCanvas;
use crate::export::{self, DPI_CHOICES, Format};
use crate::finish::{Finish, decorations};
use crate::osm::MapData;
use crate::scene::Scene;
use crate::style::Style;
use crate::ui_kit;

pub struct ExportPanel {
    format: Format,
    dpi: u32,
    running: Option<Receiver<Result<PathBuf, String>>>,
    message: Option<Result<String, String>>,
}

impl Default for ExportPanel {
    fn default() -> Self {
        Self {
            format: Format::Pdf,
            dpi: 300,
            running: None,
            message: None,
        }
    }
}

impl ExportPanel {
    /// `project` is where the project was last saved or opened from, and
    /// `data` the map data for the poster, once it has loaded.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        canvas: &PosterCanvas,
        style: &Style,
        finish: &Finish,
        project: Option<&Path>,
        data: Option<Arc<MapData>>,
    ) {
        if let Some(rx) = &self.running
            && let Ok(result) = rx.try_recv()
        {
            self.running = None;
            self.message = Some(result.map(|path| {
                format!(
                    "Saved {}",
                    path.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                )
            }));
        }

        let formats = Format::ALL.map(|f| (f, f.name()));
        ui_kit::row(ui, "Format", |ui| {
            ui_kit::segmented(ui, &mut self.format, &formats);
        });
        match self.format {
            Format::Png => {
                ui_kit::row(ui, "Resolution", |ui| {
                    let (w, h) = image_size(canvas, self.dpi);
                    ui_kit::combo(
                        "export-dpi",
                        ui,
                        format!("{} DPI  ·  {w} × {h} px", self.dpi),
                    )
                    .show_ui(ui, |ui| {
                        for dpi in DPI_CHOICES {
                            ui.selectable_value(&mut self.dpi, dpi, format!("{dpi} DPI"));
                        }
                    });
                });
                ui_kit::note(
                    ui,
                    "300 DPI suits most prints; 150 is fine for large posters seen from afar.",
                );
            }
            Format::Svg => ui_kit::note(
                ui,
                "Vectors at true size, one layer per feature type. Opens in Inkscape or Illustrator.",
            ),
            Format::Pdf => ui_kit::note(ui, "Vectors at true size. What most print shops want."),
        }

        let busy = self.running.is_some();
        let has_data = data.is_some();
        ui.add_space(4.0);
        let label = if busy { "Exporting…" } else { "Export…" };
        let button = ui_kit::primary_button(ui, has_data && !busy, label)
            .on_disabled_hover_text("Preview the poster first so its map data is loaded");
        if busy {
            ui_kit::spinner_in(ui, button.rect, egui::Color32::from_gray(0x40));
        }
        if button.clicked()
            && let Some(data) = data
            && let Some(path) = rfd::FileDialog::new()
                .add_filter(self.format.name(), &[self.format.extension()])
                .set_file_name(default_name(canvas, finish, project, self.format))
                .save_file()
        {
            self.start(
                path,
                canvas.clone(),
                style.clone(),
                finish.clone(),
                data,
                ui.ctx(),
            );
        }
        if !has_data && !busy {
            ui_kit::hint(ui, "Preview the poster to load its map data, then export.");
        }
        match &self.message {
            Some(Ok(text)) => {
                ui.label(text);
            }
            Some(Err(err)) => {
                ui.colored_label(ui.visuals().error_fg_color, err);
            }
            None => {}
        }
    }

    fn start(
        &mut self,
        path: PathBuf,
        canvas: PosterCanvas,
        style: Style,
        finish: Finish,
        data: Arc<MapData>,
        ctx: &egui::Context,
    ) {
        let (tx, rx) = channel();
        self.running = Some(rx);
        self.message = None;
        let (format, dpi, ctx) = (self.format, self.dpi, ctx.clone());
        std::thread::spawn(move || {
            let decor = decorations(&canvas, &style, &finish);
            let scene = Scene::build(&data, &canvas).finished(decor);
            let result = export::export(&scene, &style, format, dpi, &path).map(|()| path);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
}

fn image_size(canvas: &PosterCanvas, dpi: u32) -> (u32, u32) {
    let px = |mm: f64| (mm as f32 * export::px_per_mm(dpi)).round() as u32;
    (px(canvas.width_mm), px(canvas.height_mm))
}

/// The saved project's name, "twin-cities.artmap" → "twin-cities.pdf".
/// Else from the caption's title and detail, "minneapolis-minnesota.pdf",
/// leaving out the coordinates in the subtitle. Else "poster-50x70cm.pdf".
fn default_name(
    canvas: &PosterCanvas,
    finish: &Finish,
    project: Option<&Path>,
    format: Format,
) -> String {
    if let Some(stem) = project.and_then(Path::file_stem) {
        return format!("{}.{}", stem.to_string_lossy(), format.extension());
    }
    let stem = caption_stem(finish).unwrap_or_else(|| {
        format!(
            "poster-{}x{}cm",
            (canvas.width_mm / 10.0).round(),
            (canvas.height_mm / 10.0).round()
        )
    });
    format!("{stem}.{}", format.extension())
}

/// A file name from the caption's title and detail: "minneapolis-minnesota".
/// The subtitle is left out, as it usually holds coordinates.
pub fn caption_stem(finish: &Finish) -> Option<String> {
    let caption = &finish.caption;
    let words: Vec<String> = [&caption.title, &caption.detail]
        .iter()
        .flat_map(|text| text.split(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    (!words.is_empty()).then(|| words.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_a_name_and_pixel_size() {
        let mut canvas = PosterCanvas::new(0.0, 0.0);
        (canvas.width_mm, canvas.height_mm) = (500.0, 700.0);
        let mut finish = Finish::default();
        assert_eq!(
            default_name(&canvas, &finish, None, Format::Pdf),
            "poster-50x70cm.pdf"
        );
        finish.caption.title = "SAINT PAUL".into();
        finish.caption.subtitle = "44.9537° N · 93.0900° W".into();
        finish.caption.detail = "Minnesota, USA".into();
        assert_eq!(
            default_name(&canvas, &finish, None, Format::Svg),
            "saint-paul-minnesota-usa.svg"
        );
        finish.caption.title = "GÖTEBORG".into();
        finish.caption.detail.clear();
        assert_eq!(
            default_name(&canvas, &finish, None, Format::Png),
            "göteborg.png"
        );
        let project = Path::new("/posters/Twin Cities.artmap");
        assert_eq!(
            default_name(&canvas, &finish, Some(project), Format::Pdf),
            "Twin Cities.pdf"
        );
        assert_eq!(image_size(&canvas, 300), (5906, 8268));
    }
}
