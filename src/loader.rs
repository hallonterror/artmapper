//! Background loading of map tiles from the downloaded regions, and
//! rendering of the preview image, so the window never freezes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, RwLock};

use eframe::egui;

use crate::canvas::PosterCanvas;
use crate::osm::local::{self, Region};
use crate::osm::tile::TileKey;
use crate::osm::{Feature, MapData};
use crate::render;
use crate::scene::Scene;
use crate::style::Style;

/// Threads reading and decoding tile files.
const LOAD_WORKERS: usize = 4;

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

/// Keeps loaded tiles in memory and reads missing ones in the background.
///
/// A fixed pool of threads works through a queue that is replaced whenever
/// the wanted area changes. Tiles already being read always finish and are
/// kept, so moving back and forth never wastes work.
///
/// A tile is read from every downloaded region that reaches into it, so a
/// tile on a border (Minnesota and Wisconsin) combines both.
pub struct TileStore {
    cache_dir: PathBuf,
    tiles: HashMap<TileKey, Arc<Vec<Feature>>>,
    failed: HashMap<TileKey, String>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    tx: Sender<TileEvent>,
    rx: Receiver<TileEvent>,
    workers_started: bool,
    /// Imported extracts, shared with the loading threads.
    regions: Arc<RwLock<Vec<Arc<Region>>>>,
    /// Points of each tile that no downloaded region covers, remembered.
    uncovered: HashMap<TileKey, Arc<Vec<(f64, f64)>>>,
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
    pub fn new(cache_dir: PathBuf) -> Self {
        let (tx, rx) = channel();
        Self {
            tiles: HashMap::new(),
            failed: HashMap::new(),
            queue: Arc::default(),
            tx,
            rx,
            workers_started: false,
            regions: Arc::new(RwLock::new(local::open_regions(&cache_dir))),
            uncovered: HashMap::new(),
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
        self.uncovered.clear();
        self.tiles.clear();
        self.merged = None;
        self.retry();
    }

    /// Points of the tile (from [`TileKey::sample_points`]) that no
    /// downloaded region covers. Empty when the tile is fully downloaded.
    pub fn uncovered_points(&mut self, tile: TileKey) -> Arc<Vec<(f64, f64)>> {
        let regions = &self.regions;
        Arc::clone(self.uncovered.entry(tile).or_insert_with(|| {
            let regions = regions.read().unwrap_or_else(|e| e.into_inner());
            Arc::new(
                tile.sample_points()
                    .filter(|&(lat, lon)| {
                        !regions
                            .iter()
                            .any(|r| r.manifest.coverage.contains(lat, lon))
                    })
                    .collect(),
            )
        }))
    }

    /// Whether the downloaded regions cover the whole tile.
    #[cfg(test)]
    pub fn is_local(&mut self, tile: TileKey) -> bool {
        self.uncovered_points(tile).is_empty()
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
        for _ in 0..LOAD_WORKERS {
            let queue = Arc::clone(&self.queue);
            let tx = self.tx.clone();
            let source = Source {
                regions: Arc::clone(&self.regions),
            };
            let ctx = ctx.clone();
            std::thread::spawn(move || load_worker(&queue, &tx, &source, &ctx));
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

/// Where the loading threads get tiles from.
struct Source {
    regions: Arc<RwLock<Vec<Arc<Region>>>>,
}

impl Source {
    /// The tile's features from every region that reaches into it. Ways
    /// across a border are in both regions; merging keeps one copy.
    fn load(&self, tile: TileKey) -> Result<Vec<Feature>, String> {
        let regions = self
            .regions
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut features = Vec::new();
        for region in regions.iter().filter(|r| r.touches(tile)) {
            features.extend(region.load_tile(tile)?);
        }
        Ok(features)
    }
}

fn load_worker(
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
/// The caption, border and fades are not part of it: they are laid over the
/// map image separately, so changing them is instant.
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
    use crate::osm::tile::tiles_covering;

    /// Runs the UI's loading and preview path headless, from the imported
    /// Minnesota region: `cargo test -- --ignored loads_tiles`.
    #[test]
    #[ignore = "needs the imported Minnesota region"]
    fn loads_tiles_and_renders_a_preview() {
        let ctx = egui::Context::default();
        let mut store = TileStore::new(crate::app::cache_dir());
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
        let mut store = TileStore::new(cache);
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

    /// Downloads and imports Sweden into the app's real cache, then draws
    /// central Stockholm, where the sea meets lake Mälaren, in Nordic (sea
    /// filled) and Classic (shore drawn) to `ARTMAPPER_PNG_DIR`:
    /// `cargo test --release -- --ignored imports_sweden --nocapture`.
    #[test]
    #[ignore = "downloads about 800 MB from Geofabrik"]
    fn imports_sweden() {
        use crate::osm::{geofabrik, local, pbf};
        use crate::style::Preset;
        use std::sync::atomic::AtomicBool;

        let cache = crate::app::cache_dir();
        let ua = crate::app::USER_AGENT;
        let index = geofabrik::Index::load(&cache, ua).unwrap();
        let region = index.find(59.3250, 18.0900).unwrap().clone();
        let pbf_path = cache
            .join("downloads")
            .join(format!("{}.osm.pbf", region.folder_name()));
        if !pbf_path.exists() {
            geofabrik::download(&region, &pbf_path, ua, &|_, _| {}, &AtomicBool::new(false))
                .unwrap();
        }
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

        let ctx = egui::Context::default();
        let mut store = TileStore::new(cache);
        let mut canvas = PosterCanvas::new(59.3250, 18.0900);
        canvas.meters_per_mm = 15.0;
        let b = canvas.bounds();
        let tiles = tiles_covering(b.south, b.west, b.north, b.east);
        let data = loop {
            match store.request(tiles.clone(), &ctx) {
                TileStatus::Ready(data) => break data,
                TileStatus::Failed => panic!("{:?}", store.errors()),
                TileStatus::Loading { .. } => {
                    std::thread::sleep(std::time::Duration::from_millis(5))
                }
            }
        };
        let seas = data
            .features
            .iter()
            .filter(|f| matches!(f.id, crate::osm::ElementId::Sea(_)))
            .count();
        assert!(seas > 0, "no sea around Stockholm");
        if let Ok(dir) = std::env::var("ARTMAPPER_PNG_DIR") {
            let scene = Scene::build(&data, &canvas);
            for preset in [Preset::Nordic, Preset::Classic] {
                render::render(&scene, &preset.style(), 3.0)
                    .unwrap()
                    .save_png(format!("{dir}/stockholm-{preset:?}.png"))
                    .unwrap();
            }
        }
    }
}
