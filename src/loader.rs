//! Background loading of map tiles (from imported extracts, the disk cache
//! or Overpass) and rendering of the preview image, so the window never
//! freezes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, RwLock};

use eframe::egui;

use crate::canvas::PosterCanvas;
use crate::finish::{Finish, decorations};
use crate::osm::local::{self, Region};
use crate::osm::overpass::{self, TileKey};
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

/// Work shared with the download threads.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<TileKey>,
    in_flight: HashSet<TileKey>,
}

/// Keeps loaded tiles in memory and fetches missing ones in the background.
///
/// A fixed pool of download threads works through a queue that is replaced
/// whenever the wanted area changes. Downloads already running always finish
/// and are kept, so moving back and forth never wastes work or sends more
/// than [`DOWNLOAD_WORKERS`] requests at once.
pub struct TileStore {
    cache_dir: PathBuf,
    user_agent: &'static str,
    tiles: HashMap<TileKey, Arc<Vec<Feature>>>,
    failed: HashMap<TileKey, String>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    tx: Sender<TileEvent>,
    rx: Receiver<TileEvent>,
    workers_started: bool,
    /// Imported extracts, shared with the download threads.
    regions: Arc<RwLock<Vec<Arc<Region>>>>,
    /// Whether a tile is inside an imported region, remembered per tile.
    local: HashMap<TileKey, bool>,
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
        let (tx, rx) = channel();
        Self {
            user_agent,
            tiles: HashMap::new(),
            failed: HashMap::new(),
            queue: Arc::default(),
            tx,
            rx,
            workers_started: false,
            regions: Arc::new(RwLock::new(local::open_regions(&cache_dir))),
            local: HashMap::new(),
            merged: None,
            cache_dir,
        }
    }

    /// Imported regions, smallest first.
    pub fn regions(&self) -> Vec<Arc<Region>> {
        self.regions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Picks up newly imported regions. Tiles already loaded are kept;
    /// failed ones are tried again, now perhaps from the new region.
    pub fn reload_regions(&mut self) {
        *self.regions.write().unwrap_or_else(|e| e.into_inner()) =
            local::open_regions(&self.cache_dir);
        self.local.clear();
        self.retry();
    }

    /// Whether the tile can be loaded from an imported region.
    pub fn is_local(&mut self, tile: TileKey) -> bool {
        let regions = &self.regions;
        *self.local.entry(tile).or_insert_with(|| {
            find_region(&regions.read().unwrap_or_else(|e| e.into_inner()), tile).is_some()
        })
    }

    /// Returns the data for `wanted`, queueing downloads for missing tiles.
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
            self.set_queue(Vec::new());
            return TileStatus::Ready(data);
        }
        if missing.iter().any(|k| self.failed.contains_key(k)) {
            self.set_queue(Vec::new());
            return TileStatus::Failed;
        }

        self.start_workers(ctx);
        self.set_queue(missing.clone());
        TileStatus::Loading {
            done: wanted.len() - missing.len(),
            total: wanted.len(),
        }
    }

    /// Error messages from failed tiles, without repeats.
    pub fn errors(&self) -> Vec<String> {
        let mut errors: Vec<String> = self.failed.values().cloned().collect();
        errors.sort();
        errors.dedup();
        errors
    }

    /// Forgets failures so the next request tries those tiles again.
    pub fn retry(&mut self) {
        self.failed.clear();
    }

    /// Replaces the waiting tiles; tiles being downloaded are left alone.
    fn set_queue(&self, tiles: Vec<TileKey>) {
        let (lock, wake) = &*self.queue;
        let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
        let waiting: VecDeque<TileKey> = tiles
            .into_iter()
            .filter(|k| !queue.in_flight.contains(k))
            .collect();
        if queue.waiting != waiting {
            queue.waiting = waiting;
            wake.notify_all();
        }
    }

    fn start_workers(&mut self, ctx: &egui::Context) {
        if self.workers_started {
            return;
        }
        self.workers_started = true;
        for _ in 0..DOWNLOAD_WORKERS {
            let queue = Arc::clone(&self.queue);
            let tx = self.tx.clone();
            let source = Source {
                cache_dir: self.cache_dir.clone(),
                user_agent: self.user_agent,
                regions: Arc::clone(&self.regions),
            };
            let ctx = ctx.clone();
            std::thread::spawn(move || download_worker(&queue, &tx, &source, &ctx));
        }
    }

    fn receive(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                TileEvent::Loaded(key, features) => {
                    self.tiles.insert(key, features);
                }
                TileEvent::Failed(key, err) => {
                    self.failed.insert(key, err);
                }
            }
        }
    }
}

fn find_region(regions: &[Arc<Region>], tile: TileKey) -> Option<Arc<Region>> {
    regions
        .iter()
        .find(|r| r.manifest.coverage.covers(tile))
        .cloned()
}

/// Where the download threads get tiles from.
struct Source {
    cache_dir: PathBuf,
    user_agent: &'static str,
    regions: Arc<RwLock<Vec<Arc<Region>>>>,
}

impl Source {
    /// From an imported region when one covers the tile, else Overpass.
    fn load(&self, tile: TileKey) -> Result<Vec<Feature>, String> {
        let region = find_region(
            &self.regions.read().unwrap_or_else(|e| e.into_inner()),
            tile,
        );
        match region {
            Some(region) => region.load_tile(tile),
            None => overpass::load_tile(&self.cache_dir, tile, self.user_agent),
        }
    }
}

fn download_worker(
    queue: &(Mutex<Queue>, Condvar),
    tx: &Sender<TileEvent>,
    source: &Source,
    ctx: &egui::Context,
) {
    let (lock, wake) = queue;
    loop {
        let key = {
            let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(key) = queue.waiting.pop_front() {
                    queue.in_flight.insert(key);
                    break key;
                }
                queue = wake.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        let event = match source.load(key) {
            Ok(features) => TileEvent::Loaded(key, Arc::new(features)),
            Err(err) => TileEvent::Failed(key, err),
        };
        lock.lock()
            .unwrap_or_else(|e| e.into_inner())
            .in_flight
            .remove(&key);
        if tx.send(event).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

/// What a preview image was made from; a new render starts when it changes.
#[derive(Clone, PartialEq)]
pub struct PreviewKey {
    pub canvas: PosterCanvas,
    pub style: Style,
    pub finish: Finish,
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
            let decor = decorations(&key.canvas, &key.style, &key.finish);
            let scene = Scene::build(&data, &key.canvas).finished(decor);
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
                TileStatus::Failed => panic!("{:?}", store.errors()),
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
            finish: Finish::default(),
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

    /// Downloads and imports Minnesota into the app's real cache, then loads
    /// downtown Minneapolis from it and writes a PNG to `ARTMAPPER_PNG` when
    /// set: `cargo test --release -- --ignored imports_minnesota --nocapture`.
    #[test]
    #[ignore = "downloads about 300 MB from Geofabrik"]
    fn imports_minnesota() {
        use crate::osm::{geofabrik, local, pbf};
        use std::sync::atomic::AtomicBool;

        let cache = crate::app::cache_dir();
        let ua = crate::app::USER_AGENT;
        let index = geofabrik::Index::load(&cache, ua).unwrap();
        let region = index.find(44.9778, -93.2650).unwrap().clone();
        assert_eq!(region.id, "us/minnesota");

        let start = std::time::Instant::now();
        let pbf_path = cache
            .join("downloads")
            .join(format!("{}.osm.pbf", region.folder_name()));
        if !pbf_path.exists() {
            geofabrik::download(&region, &pbf_path, ua, &|_, _| {}, &AtomicBool::new(false))
                .unwrap();
        }
        eprintln!("download {:.1?}", start.elapsed());
        let start = std::time::Instant::now();
        let out = local::regions_dir(&cache).join(region.folder_name());
        let summary = pbf::import(
            &pbf_path,
            &out,
            &region.name,
            Some(region.coverage.clone()),
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        eprintln!("import {summary:?} in {:.1?}", start.elapsed());
        let _ = std::fs::remove_file(&pbf_path);

        let ctx = egui::Context::default();
        let mut store = TileStore::new(cache, ua);
        let mut canvas = PosterCanvas::new(44.9778, -93.2650);
        canvas.meters_per_mm = 25.0;
        let b = canvas.bounds();
        let tiles = tiles_covering(b.south, b.west, b.north, b.east);
        assert!(tiles.iter().all(|t| store.is_local(*t)));
        let start = std::time::Instant::now();
        let data = loop {
            match store.request(tiles.clone(), &ctx) {
                TileStatus::Ready(data) => break data,
                TileStatus::Failed => panic!("{:?}", store.errors()),
                TileStatus::Loading { .. } => {
                    std::thread::sleep(std::time::Duration::from_millis(5))
                }
            }
        };
        eprintln!(
            "{} tiles, {} features loaded in {:.1?}",
            tiles.len(),
            data.features.len(),
            start.elapsed()
        );
        if let Ok(png) = std::env::var("ARTMAPPER_PNG") {
            let scene = Scene::build(&data, &canvas);
            render::render(&scene, &Style::classic(), 6.0)
                .unwrap()
                .save_png(png)
                .unwrap();
        }
    }
}
