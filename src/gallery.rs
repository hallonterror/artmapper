//! Draws the pictures in the readme: one Minneapolis poster per style preset.
//! `cargo test --release -- --ignored preset_gallery`, which writes them to
//! `docs/images` (or `ARTMAPPER_GALLERY`).

use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

use crate::canvas::PosterCanvas;
use crate::finish::{Finish, decorations};
use crate::loader::{TileStatus, TileStore};
use crate::osm::tile::tiles_covering;
use crate::render::render;
use crate::scene::Scene;
use crate::style::Preset;

/// Width of each picture in pixels.
const WIDTH: f32 = 600.0;
/// Drawn at this many times the size, then scaled down, so thin streets
/// come out as soft grey lines instead of broken dots.
const OVERSAMPLE: f32 = 2.0;

/// The file name for a preset: `preset-blue-water.png`.
pub fn file_name(preset: Preset) -> String {
    let mut slug = String::new();
    for (i, c) in format!("{preset:?}").chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            slug.push('-');
        }
        slug.push(c.to_ascii_lowercase());
    }
    format!("preset-{slug}.png")
}

#[test]
fn file_names_are_kebab_case() {
    assert_eq!(file_name(Preset::BlueWater), "preset-blue-water.png");
    assert_eq!(file_name(Preset::Classic), "preset-classic.png");
}

#[test]
#[ignore = "needs the imported Minnesota region; writes the readme pictures"]
fn preset_gallery() {
    let dir: std::path::PathBuf =
        std::env::var("ARTMAPPER_GALLERY").map_or_else(|_| "docs/images".into(), Into::into);
    std::fs::create_dir_all(&dir).unwrap();

    // A 50 × 70 cm poster of Minneapolis, about 14 km across.
    let mut canvas = PosterCanvas::new(44.9640, -93.2650);
    canvas.meters_per_mm = 28.0;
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
    let mut finish = Finish::default();
    finish.caption.title = "MINNEAPOLIS".into();
    finish.caption.subtitle = "44.9640° N · 93.2650° W".into();
    finish.caption.detail = "MINNESOTA".into();

    let px_per_mm = WIDTH * OVERSAMPLE / canvas.width_mm as f32;
    for preset in Preset::ALL {
        let style = preset.style();
        let scene = Scene::build(&data, &canvas).finished(decorations(&canvas, &style, &finish));
        let big = render(&scene, &style, px_per_mm).unwrap();
        let mut small = Pixmap::new(
            (big.width() as f32 / OVERSAMPLE).round() as u32,
            (big.height() as f32 / OVERSAMPLE).round() as u32,
        )
        .unwrap();
        let paint = PixmapPaint {
            quality: FilterQuality::Bicubic,
            ..Default::default()
        };
        let s = 1.0 / OVERSAMPLE;
        small.draw_pixmap(
            0,
            0,
            big.as_ref(),
            &paint,
            Transform::from_scale(s, s),
            None,
        );
        small.save_png(dir.join(file_name(preset))).unwrap();
    }
}
