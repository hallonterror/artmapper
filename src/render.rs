//! Rasterizes a poster scene with tiny-skia, for the preview and PNG export.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};

use crate::geom::Pt;
use crate::osm::Layer;
use crate::scene::{LayerShapes, Scene};
use crate::style::{DRAW_ORDER, LayerStyle, Rgb, Style};

/// Renders the whole paper at `px_per_mm` pixels per millimetre.
pub fn render(scene: &Scene, style: &Style, px_per_mm: f32) -> Option<Pixmap> {
    let (width, height) = pixel_size(scene, px_per_mm);
    Painter::new(scene, style).render_rows(px_per_mm, 0, width, height)
}

/// Size of the whole paper in pixels.
pub fn pixel_size(scene: &Scene, px_per_mm: f32) -> (u32, u32) {
    let px = |mm: f64| (mm as f32 * px_per_mm).round().max(1.0) as u32;
    (px(scene.width_mm), px(scene.height_mm))
}

enum Ink {
    Fill(Rgb),
    Stroke(Rgb, f32),
}

/// A path ready to draw, with its bounds in mm including the line width.
struct DrawOp {
    path: Path,
    paint: Ink,
    top: f32,
    bottom: f32,
}

/// The poster as a list of paths, built once so it can be drawn in strips.
pub struct Painter {
    background: Rgb,
    map_rect: Option<Rect>,
    ops: Vec<DrawOp>,
}

impl Painter {
    pub fn new(scene: &Scene, style: &Style) -> Self {
        let mut ops = Vec::new();
        let mut push = |path: Path, paint: Ink| {
            let bounds = path.bounds();
            let half = match paint {
                Ink::Stroke(_, width) => width / 2.0,
                Ink::Fill(_) => 0.0,
            };
            ops.push(DrawOp {
                top: bounds.top() - half,
                bottom: bounds.bottom() + half,
                path,
                paint,
            });
        };

        for (_, layer_style, shapes) in drawn_layers(scene, style) {
            for rings in &shapes.areas {
                let Some(path) = rings_path(rings) else {
                    continue;
                };
                if let Some(fill) = layer_style.fill {
                    push(path.clone(), Ink::Fill(fill));
                }
                if let Some(color) = layer_style.stroke {
                    push(path, Ink::Stroke(color, layer_style.width_mm));
                }
            }

            if let Some(color) = layer_style.stroke {
                // One path per batch of lines is much faster than one per
                // line. Sorting by height first keeps each batch in a band,
                // so strips can skip the batches they do not touch.
                let mut lines: Vec<&Vec<Pt>> = shapes.lines.iter().collect();
                lines.sort_by(|a, b| top_of(a).total_cmp(&top_of(b)));
                for batch in lines.chunks(2000) {
                    if let Some(path) = lines_path(batch) {
                        push(path, Ink::Stroke(color, layer_style.width_mm));
                    }
                }
            }
        }

        let map = scene.map_rect;
        Self {
            background: style.background,
            map_rect: Rect::from_ltrb(
                map.min.x as f32,
                map.min.y as f32,
                map.max.x as f32,
                map.max.y as f32,
            ),
            ops,
        }
    }

    /// Renders `height` pixel rows starting at row `top`.
    pub fn render_rows(&self, px_per_mm: f32, top: u32, width: u32, height: u32) -> Option<Pixmap> {
        let mut pixmap = Pixmap::new(width, height)?;
        pixmap.fill(color(self.background));

        let transform = Transform::from_row(px_per_mm, 0.0, 0.0, px_per_mm, 0.0, -(top as f32));
        let mut mask = Mask::new(width, height)?;
        mask.fill_path(
            &PathBuilder::from_rect(self.map_rect?),
            FillRule::Winding,
            true,
            transform,
        );

        // Strip edges in mm, with a pixel of slack for anti-aliasing.
        let strip_top = (top as f32 - 1.0) / px_per_mm;
        let strip_bottom = (top + height) as f32 / px_per_mm + 1.0 / px_per_mm;
        for op in &self.ops {
            if op.bottom < strip_top || op.top > strip_bottom {
                continue;
            }
            match op.paint {
                Ink::Fill(rgb) => {
                    pixmap.fill_path(
                        &op.path,
                        &paint(rgb),
                        FillRule::EvenOdd,
                        transform,
                        Some(&mask),
                    );
                }
                Ink::Stroke(rgb, width_mm) => {
                    pixmap.stroke_path(
                        &op.path,
                        &paint(rgb),
                        &stroke(width_mm),
                        transform,
                        Some(&mask),
                    );
                }
            }
        }
        Some(pixmap)
    }
}

fn top_of(line: &[Pt]) -> f64 {
    line.iter().map(|p| p.y).fold(f64::MAX, f64::min)
}

/// Visible layers in drawing order, with their style and shapes.
pub fn drawn_layers<'a>(
    scene: &'a Scene,
    style: &'a Style,
) -> impl Iterator<Item = (Layer, &'a LayerStyle, &'a LayerShapes)> {
    DRAW_ORDER.into_iter().filter_map(|layer| {
        let layer_style = style.layers.get(&layer)?;
        let shapes = scene.layers.get(&layer)?;
        layer_style.visible.then_some((layer, layer_style, shapes))
    })
}

fn color(rgb: Rgb) -> Color {
    Color::from_rgba8(rgb.0, rgb.1, rgb.2, 255)
}

fn paint(rgb: Rgb) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(color(rgb));
    paint.anti_alias = true;
    paint
}

fn stroke(width_mm: f32) -> Stroke {
    Stroke {
        width: width_mm,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn lines_path(lines: &[&Vec<Pt>]) -> Option<Path> {
    let mut builder = PathBuilder::new();
    for line in lines {
        let mut points = line.iter();
        let Some(first) = points.next() else {
            continue;
        };
        builder.move_to(first.x as f32, first.y as f32);
        for p in points {
            builder.line_to(p.x as f32, p.y as f32);
        }
    }
    builder.finish()
}

fn rings_path(rings: &[Vec<Pt>]) -> Option<Path> {
    let mut builder = PathBuilder::new();
    for ring in rings {
        let mut points = ring.iter();
        let Some(first) = points.next() else {
            continue;
        };
        builder.move_to(first.x as f32, first.y as f32);
        for p in points {
            builder.line_to(p.x as f32, p.y as f32);
        }
        builder.close();
    }
    builder.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::PosterCanvas;
    use crate::osm::{ElementId, Feature, Geometry, LatLon, MapData, RoadClass};

    #[test]
    fn draws_a_road_across_the_middle() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        (canvas.width_mm, canvas.height_mm) = (50.0, 70.0);
        let data = MapData {
            features: vec![Feature {
                id: ElementId::Way(1),
                layer: Layer::Road(RoadClass::Motorway),
                geometry: Geometry::Line(vec![
                    LatLon {
                        lat: 45.0,
                        lon: -94.0,
                    },
                    LatLon {
                        lat: 45.0,
                        lon: -92.0,
                    },
                ]),
            }],
        };
        let scene = Scene::build(&data, &canvas);
        let pixmap = render(&scene, &Style::classic(), 10.0).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (500, 700));
        let at = |x: u32, y: u32| pixmap.pixel(x, y).unwrap().red();
        // The road runs along y = 35 mm (the center), 0.55 mm wide.
        assert!(at(250, 350) < 60, "road should be dark");
        assert_eq!(at(250, 100), 255, "background should be white");
    }

    #[test]
    fn strips_match_the_whole_image() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        (canvas.width_mm, canvas.height_mm) = (50.0, 70.0);
        let p = |lat, lon| LatLon { lat, lon };
        let data = MapData {
            features: vec![
                Feature {
                    id: ElementId::Way(1),
                    layer: Layer::Road(RoadClass::Primary),
                    geometry: Geometry::Line(vec![p(44.99, -93.01), p(45.01, -92.99)]),
                },
                Feature {
                    id: ElementId::Way(2),
                    layer: Layer::WaterArea,
                    geometry: Geometry::Area(vec![vec![
                        p(44.995, -93.005),
                        p(44.995, -92.995),
                        p(45.005, -92.995),
                        p(44.995, -93.005),
                    ]]),
                },
            ],
        };
        let scene = Scene::build(&data, &canvas);
        let style = Style::classic();
        let whole = render(&scene, &style, 10.0).unwrap();
        let painter = Painter::new(&scene, &style);
        let mut rows = Vec::new();
        for top in (0..700).step_by(64) {
            let height = 64.min(700 - top);
            let strip = painter.render_rows(10.0, top, 500, height).unwrap();
            rows.extend_from_slice(strip.data());
        }
        assert_eq!(rows.len(), whole.data().len());
        let diffs: Vec<u8> = rows
            .iter()
            .zip(whole.data())
            .map(|(a, b)| a.abs_diff(*b))
            .filter(|d| *d > 0)
            .collect();
        let max = diffs.iter().max().copied().unwrap_or(0);
        // Shifting the transform changes anti-aliasing rounding a little at
        // edges; a missing or cut shape would differ by far more.
        assert!(max <= 32, "{} bytes differ, by up to {max}", diffs.len());
        assert!(
            diffs.len() < rows.len() / 1000,
            "{} bytes differ",
            diffs.len()
        );
    }

    /// Renders the tile cached by `downloads_a_real_tile` to a PNG given in
    /// `ARTMAPPER_PNG`: `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the cached tile from downloads_a_real_tile"]
    fn renders_a_real_tile() {
        use crate::osm::overpass::{TileKey, load_tile};
        let dir = std::env::temp_dir().join("artmapper-test-cache");
        let tile = TileKey {
            lat_index: 449,
            lon_index: -933,
        };
        let features = load_tile(&dir, tile, crate::app::USER_AGENT).unwrap();
        let data = MapData::merge([features.as_slice()]);

        let mut canvas = PosterCanvas::new(44.95, -93.25);
        (canvas.width_mm, canvas.height_mm) = (300.0, 400.0);
        canvas.meters_per_mm = 25.0; // 7.5 × 10 km, inside the tile

        let start = std::time::Instant::now();
        let scene = Scene::build(&data, &canvas);
        let built = start.elapsed();
        let pixmap = render(&scene, &Style::classic(), 6.0).unwrap();
        println!(
            "{} points; build {:?}, render {:?} at {}×{}",
            scene.point_count(),
            built,
            start.elapsed() - built,
            pixmap.width(),
            pixmap.height()
        );
        if let Ok(path) = std::env::var("ARTMAPPER_PNG") {
            pixmap.save_png(path).unwrap();
        }
    }
}
