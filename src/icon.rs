//! Draws the app icon from real map data: the lakes around Bde Maka Ska in
//! Minneapolis, in the "Classic, blue water" style, on a rounded white tile.
//! `ARTMAPPER_ICON=packaging/macos/icon.png cargo test -- --ignored app_icon`

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Transform};

use crate::canvas::{BorderStyle, PosterCanvas};
use crate::loader::{TileStatus, TileStore};
use crate::osm::tile::tiles_covering;
use crate::osm::{Layer, RoadClass};
use crate::render::render;
use crate::scene::Scene;
use crate::style::Preset;

const SIZE: f32 = 1024.0;
/// Apple's icon grid: an 824 pt rounded square centred on 1024.
const BODY: f32 = 824.0;
const RADIUS: f32 = 185.0;

fn rounded_rect(x: f32, y: f32, size: f32, r: f32) -> tiny_skia::Path {
    let mut pb = PathBuilder::new();
    let k = 0.5523 * r;
    let (x1, y1) = (x + size, y + size);
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x + r, y1);
    pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

#[test]
#[ignore = "needs the imported Minnesota region; writes the icon picture"]
fn app_icon() {
    let out = std::env::var("ARTMAPPER_ICON").unwrap_or("icon.png".into());

    // A square map, 100 mm across, about 5 km of Minneapolis.
    let mut canvas = PosterCanvas::new(44.9460, -93.3080);
    (canvas.width_mm, canvas.height_mm) = (100.0, 100.0);
    canvas.margin_mm = 0.0;
    canvas.border = BorderStyle::None;
    canvas.meters_per_mm = 42.0;
    let b = canvas.bounds();
    let tiles = tiles_covering(b.south, b.west, b.north, b.east);
    let ctx = eframe::egui::Context::default();
    let mut store = TileStore::new(crate::app::cache_dir());
    let data = loop {
        match store.request(tiles.clone(), &ctx) {
            TileStatus::Ready(data) => break data,
            TileStatus::Failed => panic!("{:?}", store.errors()),
            TileStatus::Loading { .. } => std::thread::sleep(std::time::Duration::from_millis(5)),
        }
    };
    let mut style = Preset::BlueWater.style();
    // Bolder lines and no paths or service roads: the icon is seen small.
    for (layer, layer_style) in style.layers.iter_mut() {
        layer_style.width_mm *= 2.4;
        if matches!(layer, Layer::Road(RoadClass::Path | RoadClass::Service)) {
            layer_style.visible = false;
        }
    }
    let scene = Scene::build(&data, &canvas);
    let map = render(&scene, &style, BODY / 100.0).unwrap();

    let mut icon = Pixmap::new(SIZE as u32, SIZE as u32).unwrap();
    let origin = (SIZE - BODY) / 2.0;
    let body = rounded_rect(origin, origin, BODY, RADIUS);
    // Soft drop shadow.
    for (i, alpha) in [(1.0, 0.10), (6.0, 0.06), (12.0, 0.04)] {
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba(0.0, 0.0, 0.0, alpha).unwrap());
        paint.anti_alias = true;
        let shadow = rounded_rect(
            origin - i / 2.0,
            origin + 4.0 + i / 2.0,
            BODY + i,
            RADIUS + i / 2.0,
        );
        icon.fill_path(
            &shadow,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let mut white = Paint::default();
    white.set_color(Color::WHITE);
    white.anti_alias = true;
    icon.fill_path(
        &body,
        &white,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    let mut mask = tiny_skia::Mask::new(SIZE as u32, SIZE as u32).unwrap();
    // The map sits inside a white mat, like a framed poster.
    let mat = 70.0;
    let inner = rounded_rect(origin + mat, origin + mat, BODY - 2.0 * mat, 26.0);
    mask.fill_path(&inner, FillRule::Winding, true, Transform::identity());
    let scale = (BODY - 2.0 * mat) / map.width() as f32;
    icon.draw_pixmap(
        0,
        0,
        map.as_ref(),
        &PixmapPaint::default(),
        Transform::from_row(scale, 0.0, 0.0, scale, origin + mat, origin + mat),
        Some(&mask),
    );
    // A thin black frame line around the map.
    let mut ink = Paint::default();
    ink.set_color(Color::from_rgba8(20, 20, 20, 255));
    ink.anti_alias = true;
    let stroke = tiny_skia::Stroke {
        width: 6.0,
        ..Default::default()
    };
    icon.stroke_path(&inner, &ink, &stroke, Transform::identity(), None);
    icon.save_png(out).unwrap();
}
