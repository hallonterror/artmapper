//! Writes the finished poster to SVG, PDF or PNG.
//!
//! SVG and PDF keep the map as vectors at true paper size in millimetres,
//! ready for a print shop or for editing in Inkscape or Illustrator. PNG is
//! rendered at a chosen resolution.

mod pdf;
mod png;
mod svg;

use std::path::Path;

use crate::scene::Scene;
use crate::style::Style;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Svg,
    Pdf,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Pdf, Format::Svg, Format::Png];

    pub fn name(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Svg => "SVG",
            Format::Pdf => "PDF",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Svg => "svg",
            Format::Pdf => "pdf",
        }
    }
}

/// Resolutions offered for PNG export.
pub const DPI_CHOICES: [u32; 4] = [150, 200, 300, 600];

pub fn px_per_mm(dpi: u32) -> f32 {
    dpi as f32 / 25.4
}

/// Writes the poster to `path`. `dpi` is used for PNG only.
pub fn export(
    scene: &Scene,
    style: &Style,
    format: Format,
    dpi: u32,
    path: &Path,
) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not export {}: {e}", path.display());
    match format {
        Format::Svg => {
            let text = svg::write(scene, style);
            std::fs::write(path, text).map_err(|e| fail(&e))
        }
        Format::Pdf => {
            let bytes = pdf::write(scene, style);
            std::fs::write(path, bytes).map_err(|e| fail(&e))
        }
        Format::Png => png::write(scene, style, dpi, path).map_err(|e| fail(&e)),
    }
}

/// Formats a millimetre value with at most two decimals and no trailing
/// zeros: 0.01 mm is far finer than any printer.
fn mm(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let mut text = format!("{rounded:.2}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".into() } else { text }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::canvas::PosterCanvas;
    use crate::osm::{ElementId, Feature, Geometry, LatLon, Layer, MapData, RoadClass};

    /// A small poster with a road and a lake with an island.
    pub fn sample_scene() -> Scene {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        (canvas.width_mm, canvas.height_mm) = (50.0, 70.0);
        let p = |lat, lon| LatLon { lat, lon };
        let square = |r: f64| {
            vec![
                p(45.0 - r, -93.0 - r),
                p(45.0 - r, -93.0 + r),
                p(45.0 + r, -93.0 + r),
                p(45.0 + r, -93.0 - r),
                p(45.0 - r, -93.0 - r),
            ]
        };
        let data = MapData {
            features: vec![
                Feature {
                    id: ElementId::Way(1),
                    layer: Layer::Road(RoadClass::Primary),
                    geometry: Geometry::Line(vec![p(45.0, -94.0), p(45.0, -92.0)]),
                },
                Feature {
                    id: ElementId::Relation(2),
                    layer: Layer::WaterArea,
                    geometry: Geometry::Area(vec![square(0.005), square(0.001)]),
                },
            ],
        };
        Scene::build(&data, &canvas)
    }

    #[test]
    fn formats_millimetres_compactly() {
        assert_eq!(mm(12.0), "12");
        assert_eq!(mm(12.345), "12.35");
        assert_eq!(mm(0.1), "0.1");
        assert_eq!(mm(-0.001), "0");
    }

    /// Exports a 50 × 70 cm Minneapolis poster in every format from the
    /// imported Minnesota region into `ARTMAPPER_EXPORT_DIR`:
    /// `cargo test --release -- --ignored exports_minneapolis --nocapture`.
    #[test]
    #[ignore = "needs the imported Minnesota region"]
    fn exports_minneapolis() {
        use crate::canvas::CaptionPlacement;
        use crate::finish::{BackdropShape, Finish, decorations};
        use crate::loader::{TileStatus, TileStore};
        use crate::osm::overpass::tiles_covering;

        let dir: std::path::PathBuf =
            std::env::var("ARTMAPPER_EXPORT_DIR").map_or_else(|_| std::env::temp_dir(), Into::into);
        let ctx = eframe::egui::Context::default();
        let mut store = TileStore::new(crate::app::cache_dir(), crate::app::USER_AGENT);
        let mut canvas = PosterCanvas::new(44.9778, -93.2650);
        canvas.meters_per_mm = 25.0;
        let b = canvas.bounds();
        let tiles = tiles_covering(b.south, b.west, b.north, b.east);
        assert!(
            tiles.iter().all(|t| store.is_local(*t)),
            "import Minnesota first"
        );
        let data = loop {
            match store.request(tiles.clone(), &ctx) {
                TileStatus::Ready(data) => break data,
                TileStatus::Failed => panic!("{:?}", store.errors()),
                TileStatus::Loading { .. } => {
                    std::thread::sleep(std::time::Duration::from_millis(5))
                }
            }
        };
        let style = Style::classic();
        let mut finish = Finish::default();
        finish.caption.title = "MINNEAPOLIS".into();
        finish.caption.subtitle = "44.9778° N · 93.2650° W".into();
        finish.caption.detail = "MINNESOTA".into();
        let variants = [
            ("band", CaptionPlacement::OnMap, BackdropShape::Band),
            ("glow", CaptionPlacement::OnMap, BackdropShape::Glow),
            ("below", CaptionPlacement::Below, BackdropShape::Band),
        ];
        finish.edges.on = true;
        for (name, placement, shape) in variants {
            canvas.caption = placement;
            finish.backdrop.shape = shape;
            let decor = decorations(&canvas, &style, &finish);
            let scene = Scene::build(&data, &canvas).finished(decor);
            for format in Format::ALL {
                let path = dir.join(format!("minneapolis-{name}.{}", format.extension()));
                let start = std::time::Instant::now();
                export(&scene, &style, format, 300, &path).unwrap();
                let size = std::fs::metadata(&path).unwrap().len();
                eprintln!(
                    "{name} {}: {:.1} MB in {:.1?}",
                    format.name(),
                    size as f64 / 1e6,
                    start.elapsed()
                );
            }
        }
    }
}
