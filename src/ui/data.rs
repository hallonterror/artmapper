//! The "Map data" panel: downloads Geofabrik extracts for the poster area,
//! or imports an `.osm.pbf` file the user already has, on a background
//! thread.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::ui::kit;

use crate::loader::TileStore;
use crate::osm::geofabrik::{self, GeoRegion, Index};
use crate::osm::local::{self, Coverage};
use crate::osm::pbf;
use crate::osm::tile::TileKey;

/// Above this many tiles (a poster of a whole state or country) the
/// coverage check would stall the window, so it is skipped.
const MAX_CHECKED_TILES: usize = 1500;

enum IndexState {
    NotLoaded,
    Loading(Receiver<Result<Index, String>>),
    Ready(Arc<Index>),
    Failed(String),
}

#[derive(Clone)]
enum JobState {
    Downloading { done: u64, total: Option<u64> },
    Importing(f32),
    Done(String),
    Failed(String),
}

struct Job {
    name: String,
    state: Arc<Mutex<JobState>>,
    cancel: Arc<AtomicBool>,
    finished: bool,
}

/// What the poster area needs before it can be drawn.
pub enum Needs {
    /// Everything is downloaded.
    Ready,
    /// These regions are missing.
    Regions(Vec<GeoRegion>),
    /// Waiting for Geofabrik's list of regions.
    LookingUp,
    IndexFailed(String),
    /// Too many tiles to check; draw what is there.
    TooLarge,
}

impl Needs {
    /// Whether the poster can be previewed.
    pub fn is_ready(&self) -> bool {
        matches!(self, Needs::Ready | Needs::TooLarge)
    }
}

pub struct MapDataPanel {
    cache_dir: PathBuf,
    user_agent: &'static str,
    index: IndexState,
    /// Regions to download for each tile not fully downloaded.
    regions_for_tile: HashMap<TileKey, Vec<usize>>,
    /// Download sizes by region id, `None` while asking or unknown.
    sizes: Arc<Mutex<HashMap<String, Option<u64>>>>,
    job: Option<Job>,
}

impl MapDataPanel {
    pub fn new(cache_dir: PathBuf, user_agent: &'static str) -> Self {
        Self {
            cache_dir,
            user_agent,
            index: IndexState::NotLoaded,
            regions_for_tile: HashMap::new(),
            sizes: Arc::default(),
            job: None,
        }
    }

    fn is_busy(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.finished)
    }

    /// What the poster area covered by `tiles` still needs downloaded.
    pub fn needs(
        &mut self,
        ctx: &egui::Context,
        store: &mut TileStore,
        tiles: &[TileKey],
    ) -> Needs {
        self.poll(store);
        if tiles.len() > MAX_CHECKED_TILES {
            return Needs::TooLarge;
        }
        let uncovered: Vec<_> = tiles
            .iter()
            .map(|&t| (t, store.uncovered_points(t)))
            .filter(|(_, points)| !points.is_empty())
            .collect();
        if uncovered.is_empty() {
            return Needs::Ready;
        }
        let index = match self.index(ctx) {
            Ok(Some(index)) => index,
            Ok(None) => return Needs::LookingUp,
            Err(err) => return Needs::IndexFailed(err),
        };

        // The smallest region around each point no download covers yet.
        // Points outside every region (open sea) need nothing.
        let mut needed = BTreeSet::new();
        for (tile, points) in uncovered {
            let regions = self.regions_for_tile.entry(tile).or_insert_with(|| {
                let mut found: Vec<usize> = points
                    .iter()
                    .filter_map(|&(lat, lon)| index.find(lat, lon))
                    .filter_map(|r| index.regions.iter().position(|x| x == r))
                    .collect();
                found.sort_unstable();
                found.dedup();
                found
            });
            needed.extend(regions.iter().copied());
        }
        if needed.is_empty() {
            Needs::Ready
        } else {
            Needs::Regions(
                needed
                    .into_iter()
                    .map(|i| index.regions[i].clone())
                    .collect(),
            )
        }
    }

    /// Geofabrik's list of regions: loads it in the background the first
    /// time, `None` until it is there.
    fn index(&mut self, ctx: &egui::Context) -> Result<Option<Arc<Index>>, String> {
        match &mut self.index {
            IndexState::NotLoaded => {
                let (tx, rx) = channel();
                let (cache_dir, user_agent) = (self.cache_dir.clone(), self.user_agent);
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Index::load(&cache_dir, user_agent));
                    ctx.request_repaint();
                });
                self.index = IndexState::Loading(rx);
                Ok(None)
            }
            IndexState::Loading(rx) => {
                match rx.try_recv() {
                    Ok(Ok(index)) => self.index = IndexState::Ready(Arc::new(index)),
                    Ok(Err(err)) => self.index = IndexState::Failed(err),
                    Err(_) => {}
                }
                Ok(None)
            }
            IndexState::Failed(err) => Err(err.clone()),
            IndexState::Ready(index) => Ok(Some(Arc::clone(index))),
        }
    }

    /// Offers to download again regions imported before the sea was drawn.
    fn without_sea_ui(&mut self, ui: &mut egui::Ui, store: &TileStore) {
        let old: Vec<String> = store
            .regions()
            .iter()
            .filter(|r| !r.has_sea())
            .map(|r| r.folder_name())
            .collect();
        if old.is_empty() {
            return;
        }
        let Ok(Some(index)) = self.index(ui.ctx()) else {
            return;
        };
        let regions: Vec<GeoRegion> = index
            .regions
            .iter()
            .filter(|r| old.contains(&r.folder_name()))
            .cloned()
            .collect();
        if regions.is_empty() {
            return;
        }
        kit::hint(
            ui,
            "Downloaded before the sea was drawn: download again for the sea \
             along coasts. Areas inland don't need it.",
        );
        for region in regions {
            let label = format!("Download {} again", region.name);
            if kit::wide_button(ui, !self.is_busy(), &label).clicked() {
                self.start_download(region, ui.ctx());
            }
        }
    }

    /// Download buttons for what the poster needs, and the progress of a
    /// download or import.
    pub fn downloads_ui(&mut self, ui: &mut egui::Ui, needs: &Needs) {
        match needs {
            Needs::Regions(regions) if !self.is_busy() => {
                kit::hint(
                    ui,
                    "The poster needs map data for this area. Download it once; \
                     after that every poster here draws offline.",
                );
                for region in regions {
                    let label = match self.size_of(region, ui.ctx()) {
                        Some(bytes) => {
                            format!("Download {} ({})", region.name, format_size(bytes))
                        }
                        None => format!("Download {}", region.name),
                    };
                    if kit::primary_button(ui, true, &label)
                        .on_hover_text("Daily extract from download.geofabrik.de")
                        .clicked()
                    {
                        self.start_download(region.clone(), ui.ctx());
                    }
                }
            }
            Needs::LookingUp => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    kit::hint(ui, "Checking which map data the poster needs…");
                });
            }
            Needs::IndexFailed(err) => {
                ui.colored_label(ui.visuals().error_fg_color, err.as_str());
                if kit::wide_button(ui, true, "Try again").clicked() {
                    self.index = IndexState::NotLoaded;
                }
            }
            _ => {}
        }
        self.job_ui(ui);
    }

    /// The "Map data" section: what is downloaded, and importing a file.
    pub fn ui(&mut self, ui: &mut egui::Ui, store: &TileStore, needs: &Needs) {
        let regions = store.regions();
        if regions.is_empty() {
            kit::hint(ui, "No map data downloaded yet.");
        } else {
            let names: Vec<&str> = regions.iter().map(|r| r.manifest.name.as_str()).collect();
            kit::row(ui, "Downloaded", |ui| {
                ui.add(egui::Label::new(names.join(", ")).wrap());
            });
        }
        match needs {
            Needs::Ready => kit::hint(ui, "The poster area is covered."),
            Needs::TooLarge => {
                kit::hint(ui, "Zoom in to see which regions the poster needs.");
            }
            _ => {}
        }
        self.without_sea_ui(ui, store);
        if kit::wide_button(ui, !self.is_busy(), "Use a file you downloaded…")
            .on_hover_text("Import an .osm.pbf extract, e.g. from Geofabrik or BBBike")
            .clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("OpenStreetMap extract", &["pbf"])
                .pick_file()
        {
            self.start_file_import(path, ui.ctx());
        }
        kit::hint(
            ui,
            "Data © OpenStreetMap contributors. Extracts by Geofabrik.",
        );
    }

    /// Size of a region's extract, asked for in the background once.
    fn size_of(&self, region: &GeoRegion, ctx: &egui::Context) -> Option<u64> {
        let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(size) = sizes.get(&region.id) {
            return *size;
        }
        sizes.insert(region.id.clone(), None);
        let (sizes, region, user_agent) =
            (Arc::clone(&self.sizes), region.clone(), self.user_agent);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let size = geofabrik::download_size(&region, user_agent);
            sizes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(region.id, size);
            ctx.request_repaint();
        });
        None
    }

    fn start_download(&mut self, region: GeoRegion, ctx: &egui::Context) {
        let pbf = self
            .cache_dir
            .join("downloads")
            .join(format!("{}.osm.pbf", region.folder_name()));
        let out = local::regions_dir(&self.cache_dir).join(region.folder_name());
        let user_agent = self.user_agent;
        self.start_job(region.name.clone(), ctx, move |state, cancel| {
            let set = |s| *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
            set(JobState::Downloading {
                done: 0,
                total: None,
            });
            let path = geofabrik::download(
                &region,
                &pbf,
                user_agent,
                &|done, total| set(JobState::Downloading { done, total }),
                cancel,
            )?;
            let result = import(
                &path,
                &out,
                &region.name,
                Some(region.coverage),
                state,
                cancel,
            );
            // The tiles hold everything we need; the extract can go.
            let _ = std::fs::remove_file(&path);
            result
        });
    }

    fn start_file_import(&mut self, path: PathBuf, ctx: &egui::Context) {
        let name = region_name(&path);
        let id: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();
        let out = local::regions_dir(&self.cache_dir).join(format!("file-{id}"));
        self.start_job(name.clone(), ctx, move |state, cancel| {
            import(&path, &out, &name, None, state, cancel)
        });
    }

    fn start_job(
        &mut self,
        name: String,
        ctx: &egui::Context,
        work: impl FnOnce(&Mutex<JobState>, &AtomicBool) -> Result<String, String> + Send + 'static,
    ) {
        let state = Arc::new(Mutex::new(JobState::Importing(0.0)));
        let cancel = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            name,
            state: Arc::clone(&state),
            cancel: Arc::clone(&cancel),
            finished: false,
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Repaint while working so the progress bar moves.
            let ticker = {
                let (ctx, cancel) = (ctx.clone(), Arc::clone(&cancel));
                let state = Arc::clone(&state);
                std::thread::spawn(move || {
                    while matches!(
                        *state.lock().unwrap_or_else(|e| e.into_inner()),
                        JobState::Downloading { .. } | JobState::Importing(_)
                    ) && !cancel.load(Ordering::Relaxed)
                    {
                        ctx.request_repaint();
                        std::thread::sleep(std::time::Duration::from_millis(250));
                    }
                })
            };
            let result = work(&state, &cancel);
            *state.lock().unwrap_or_else(|e| e.into_inner()) = match result {
                Ok(message) => JobState::Done(message),
                Err(err) => JobState::Failed(err),
            };
            let _ = ticker.join();
            ctx.request_repaint();
        });
    }

    /// Notices a finished job and hands new regions to the tile store.
    fn poll(&mut self, store: &mut TileStore) {
        let Some(job) = &mut self.job else {
            return;
        };
        let state = job.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if !job.finished && matches!(state, JobState::Done(_) | JobState::Failed(_)) {
            job.finished = true;
            if matches!(state, JobState::Done(_)) {
                store.reload_regions();
                self.regions_for_tile.clear();
            }
        }
    }

    fn job_ui(&mut self, ui: &mut egui::Ui) {
        let Some(job) = &self.job else {
            return;
        };
        let state = job.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut dismiss = false;
        match state {
            JobState::Downloading { done, total } => {
                let text = match total {
                    Some(total) => format!(
                        "Downloading {}: {} of {}",
                        job.name,
                        format_size(done),
                        format_size(total)
                    ),
                    None => format!("Downloading {}: {}", job.name, format_size(done)),
                };
                let fraction = total.map_or(0.0, |t| done as f32 / t.max(1) as f32);
                ui.add(egui::ProgressBar::new(fraction).text(text));
            }
            JobState::Importing(fraction) => {
                ui.add(egui::ProgressBar::new(fraction).text(format!("Preparing {}", job.name)));
            }
            JobState::Done(message) => {
                ui.label(message);
                dismiss = ui.small_button("OK").clicked();
            }
            JobState::Failed(err) => {
                ui.colored_label(ui.visuals().error_fg_color, err);
                dismiss = ui.small_button("OK").clicked();
            }
        }
        if !job.finished && kit::wide_button(ui, true, "Cancel").clicked() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        if dismiss {
            self.job = None;
        }
    }
}

fn import(
    pbf: &Path,
    out: &Path,
    name: &str,
    coverage: Option<Coverage>,
    state: &Mutex<JobState>,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let set_progress = |fraction| {
        *state.lock().unwrap_or_else(|e| e.into_inner()) = JobState::Importing(fraction);
    };
    set_progress(0.0);
    let summary = pbf::import(pbf, out, name, coverage, &set_progress, cancel)?;
    Ok(format!(
        "{name} is ready: {} features in {} tiles.",
        crate::app::format_number(summary.features as f64),
        summary.tiles
    ))
}

/// "minnesota-latest.osm.pbf" becomes "minnesota-latest".
fn region_name(path: &Path) -> String {
    let file = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    file.trim_end_matches(".pbf")
        .trim_end_matches(".osm")
        .to_owned()
}

pub fn format_size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{:.1} GB", mb / 1000.0)
    } else {
        format!("{mb:.0} MB")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With Minnesota downloaded (and Wisconsin not), Minneapolis is ready
    /// and a tile across the St. Croix River asks for Wisconsin only:
    /// `cargo test -- --ignored border_tiles`.
    #[test]
    #[ignore = "needs the imported Minnesota region and the Geofabrik index"]
    fn border_tiles_ask_for_the_neighbour() {
        let ctx = egui::Context::default();
        let cache = crate::app::cache_dir();
        let mut store = TileStore::new(cache.clone());
        let mut panel = MapDataPanel::new(cache, crate::app::USER_AGENT);
        let downtown = TileKey {
            lat_index: 449,
            lon_index: -933,
        };
        assert!(matches!(
            panel.needs(&ctx, &mut store, &[downtown]),
            Needs::Ready
        ));
        let st_croix = TileKey {
            lat_index: 447,
            lon_index: -928,
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            match panel.needs(&ctx, &mut store, &[st_croix]) {
                Needs::Regions(regions) => {
                    let names: Vec<&str> = regions.iter().map(|r| r.name.as_str()).collect();
                    assert_eq!(names, ["Wisconsin"]);
                    break;
                }
                Needs::LookingUp => std::thread::sleep(std::time::Duration::from_millis(50)),
                _ => panic!("expected regions to download"),
            }
            assert!(std::time::Instant::now() < deadline);
        }
    }

    #[test]
    fn names_and_sizes_read_well() {
        assert_eq!(
            region_name(Path::new("/x/minnesota-latest.osm.pbf")),
            "minnesota-latest"
        );
        assert_eq!(format_size(292_000_000), "292 MB");
        assert_eq!(format_size(1_080_000_000), "1.1 GB");
    }
}
