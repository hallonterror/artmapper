//! Rasterizes a poster scene with tiny-skia, for the preview and PNG export.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};

use crate::geom::Pt;
use crate::scene::Scene;
use crate::style::{DRAW_ORDER, Rgb, Style};

/// Renders the whole paper at `px_per_mm` pixels per millimetre.
pub fn render(scene: &Scene, style: &Style, px_per_mm: f32) -> Option<Pixmap> {
    let width = (scene.width_mm as f32 * px_per_mm).round().max(1.0) as u32;
    let height = (scene.height_mm as f32 * px_per_mm).round().max(1.0) as u32;
    let mut pixmap = Pixmap::new(width, height)?;
    pixmap.fill(color(style.background));

    let transform = Transform::from_scale(px_per_mm, px_per_mm);
    let map = scene.map_rect;
    let mut mask = Mask::new(width, height)?;
    let map_rect = Rect::from_ltrb(
        map.min.x as f32,
        map.min.y as f32,
        map.max.x as f32,
        map.max.y as f32,
    )?;
    mask.fill_path(
        &PathBuilder::from_rect(map_rect),
        FillRule::Winding,
        true,
        transform,
    );

    for layer in DRAW_ORDER {
        let (Some(shapes), Some(layer_style)) =
            (scene.layers.get(&layer), style.layers.get(&layer))
        else {
            continue;
        };
        if !layer_style.visible {
            continue;
        }

        for rings in &shapes.areas {
            let Some(path) = rings_path(rings) else {
                continue;
            };
            if let Some(fill) = layer_style.fill {
                pixmap.fill_path(
                    &path,
                    &paint(fill),
                    FillRule::EvenOdd,
                    transform,
                    Some(&mask),
                );
            }
            if let Some(stroke_color) = layer_style.stroke {
                pixmap.stroke_path(
                    &path,
                    &paint(stroke_color),
                    &stroke(layer_style.width_mm),
                    transform,
                    Some(&mask),
                );
            }
        }

        if let Some(stroke_color) = layer_style.stroke
            && !shapes.lines.is_empty()
        {
            // One path per batch of lines is much faster than one per line.
            for batch in shapes.lines.chunks(2000) {
                if let Some(path) = lines_path(batch) {
                    pixmap.stroke_path(
                        &path,
                        &paint(stroke_color),
                        &stroke(layer_style.width_mm),
                        transform,
                        Some(&mask),
                    );
                }
            }
        }
    }
    Some(pixmap)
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

fn lines_path(lines: &[Vec<Pt>]) -> Option<Path> {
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
    use crate::osm::{ElementId, Feature, Geometry, LatLon, Layer, MapData, RoadClass};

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
