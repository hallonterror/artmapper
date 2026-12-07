//! Background loading of map tiles (from disk cache or Overpass) and
//! rendering of the preview image, so the window never freezes.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::canvas::PosterCanvas;
use crate::osm::overpass::{TileKey, load_tile};
use crate::osm::{Feature, MapData};
use crate::render;
use crate::scene::Scene;
use crate::style::Style;

/// Overpass allows a couple of concurrent requests per client.
const DOWNLOAD_WORKERS: usize = 2;

enum TileEvent {
    Loaded(TileKey, Arc<Vec<Feature>>),
    Failed(TileKey, String),
}

/// Keeps loaded tiles in memory and fetches missing ones in the background.
pub struct TileStore {
    cache_dir: PathBuf,
    user_agent: &'static str,
    tiles: HashMap<TileKey, Arc<Vec<Feature>>>,
    pending: Vec<TileKey>,
    rx: Option<Receiver<TileEvent>>,
    cancel: Arc<AtomicBool>,
    pub errors: Vec<String>,
    /// Merged data for the last requested tile set.
    merged: Option<(Vec<TileKey>, Arc<MapData>)>,
}

#[derive(Clone)]
pub enum TileStatus {
    Loading { done: usize, total: usize },
    Ready(Arc<MapData>),
    Failed,
}

impl TileStore {
    pub fn new(cache_dir: PathBuf, user_agent: &'static str) -> Self {
        Self {
            cache_dir,
            user_agent,
            tiles: HashMap::new(),
            pending: Vec::new(),
            rx: None,
            cancel: Arc::default(),
            errors: Vec::new(),
            merged: None,
        }
    }

    /// Returns the data for `wanted`, starting downloads for missing tiles.
    pub fn request(&mut self, mut wanted: Vec<TileKey>, ctx: &egui::Context) -> TileStatus {
        wanted.sort();
        self.receive();

        if let Some((keys, data)) = &self.merged
            && *keys == wanted
        {
            return TileStatus::Ready(Arc::clone(data));
        }

        let missing: Vec<TileKey> = wanted
            .iter()
            .copied()
            .filter(|k| !self.tiles.contains_key(k))
            .collect();
        if missing.is_empty() {
            let data = Arc::new(MapData::merge(
                wanted.iter().map(|k| self.tiles[k].as_slice()),
            ));
            self.merged = Some((wanted, Arc::clone(&data)));
            return TileStatus::Ready(data);
        }
        if !self.errors.is_empty() && self.rx.is_none() {
            return TileStatus::Failed;
        }

        let mut queue = missing.clone();
        queue.sort();
        if self.pending != queue {
            self.start(queue, ctx);
        }
        TileStatus::Loading {
            done: wanted.len() - missing.len(),
            total: wanted.len(),
        }
    }

    /// Clears errors so the next request tries again.
    pub fn retry(&mut self) {
        self.errors.clear();
    }

    fn start(&mut self, queue: Vec<TileKey>, ctx: &egui::Context) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.errors.clear();
        self.pending = queue.clone();

        let (tx, rx) = channel();
        self.rx = Some(rx);
        let queue = Arc::new(Mutex::new(VecDeque::from(queue)));
        for _ in 0..DOWNLOAD_WORKERS {
            let queue = Arc::clone(&queue);
            let tx = tx.clone();
            let cancel = Arc::clone(&self.cancel);
            let cache_dir = self.cache_dir.clone();
            let user_agent = self.user_agent;
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                    let Some(key) = next else { break };
                    let event = match load_tile(&cache_dir, key, user_agent) {
                        Ok(features) => TileEvent::Loaded(key, Arc::new(features)),
                        Err(err) => TileEvent::Failed(key, err),
                    };
                    if tx.send(event).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    fn receive(&mut self) {
        let Some(rx) = &self.rx else { return };
        while let Ok(event) = rx.try_recv() {
            match event {
                TileEvent::Loaded(key, features) => {
                    self.tiles.insert(key, features);
                    self.pending.retain(|k| *k != key);
                }
                TileEvent::Failed(key, err) => {
                    self.errors.push(err);
                    self.pending.retain(|k| *k != key);
                }
            }
        }
        if self.pending.is_empty() {
            self.rx = None;
        }
    }
}

/// What a preview image was made from; a new render starts when it changes.
#[derive(Clone, PartialEq)]
pub struct PreviewKey {
    pub canvas: PosterCanvas,
    pub style: Style,
    pub px_per_mm: f32,
    pub data: usize,
}

/// Renders preview images on a background thread, newest request wins.
#[derive(Default)]
pub struct PreviewRenderer {
    requested: Option<PreviewKey>,
    rx: Option<Receiver<egui::ColorImage>>,
    pub texture: Option<egui::TextureHandle>,
}

impl PreviewRenderer {
    pub fn is_rendering(&self) -> bool {
        self.rx.is_some()
    }

    pub fn update(&mut self, key: PreviewKey, data: Arc<MapData>, ctx: &egui::Context) {
        if let Some(rx) = &self.rx
            && let Ok(image) = rx.try_recv()
        {
            self.rx = None;
            match &mut self.texture {
                Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.texture = Some(ctx.load_texture(
                        "poster-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }
        if self.rx.is_some() || self.requested.as_ref() == Some(&key) {
            return;
        }

        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.requested = Some(key.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let scene = Scene::build(&data, &key.canvas);
            if let Some(pixmap) = render::render(&scene, &key.style, key.px_per_mm) {
                let size = [pixmap.width() as usize, pixmap.height() as usize];
                let image = egui::ColorImage::from_rgba_premultiplied(size, pixmap.data());
                let _ = tx.send(image);
            }
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::overpass::tiles_covering;

    /// Runs the UI's loading and preview path headless, using the tile cached
    /// by `downloads_a_real_tile`: `cargo test -- --ignored`.
    #[test]
    #[ignore = "needs the cached tile from downloads_a_real_tile"]
    fn loads_tiles_and_renders_a_preview() {
        let ctx = egui::Context::default();
        let mut store = TileStore::new(
            std::env::temp_dir().join("artmapper-test-cache"),
            crate::app::USER_AGENT,
        );
        let mut canvas = PosterCanvas::new(44.95, -93.25);
        (canvas.width_mm, canvas.height_mm) = (300.0, 400.0);
        canvas.meters_per_mm = 25.0;
        let b = canvas.bounds();
        let tiles = tiles_covering(b.south, b.west, b.north, b.east);
        assert_eq!(tiles.len(), 1);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let data = loop {
            match store.request(tiles.clone(), &ctx) {
                TileStatus::Ready(data) => break data,
                TileStatus::Failed => panic!("{:?}", store.errors),
                TileStatus::Loading { .. } => {}
            }
            assert!(std::time::Instant::now() < deadline, "timed out loading");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(data.features.len() > 1000);

        let mut preview = PreviewRenderer::default();
        let key = PreviewKey {
            canvas,
            style: Style::classic(),
            px_per_mm: 2.0,
            data: Arc::as_ptr(&data) as usize,
        };
        while preview.texture.is_none() {
            preview.update(key.clone(), Arc::clone(&data), &ctx);
            assert!(std::time::Instant::now() < deadline, "timed out rendering");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(preview.texture.as_ref().unwrap().resolution(), [600, 800]);
    }
}
