//! The "Map data" panel: downloads Geofabrik extracts for the poster area,
//! or imports an `.osm.pbf` file the user already has, on a background
//! thread.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::ui_kit;

use crate::loader::TileStore;
use crate::osm::geofabrik::{self, GeoRegion, Index};
use crate::osm::local::{self, Coverage};
use crate::osm::overpass::TileKey;
use crate::osm::pbf;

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

pub struct MapDataPanel {
    cache_dir: PathBuf,
    user_agent: &'static str,
    index: IndexState,
    /// Region to download for each tile outside the imported regions.
    region_for_tile: HashMap<TileKey, Option<usize>>,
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
            region_for_tile: HashMap::new(),
            sizes: Arc::default(),
            job: None,
        }
    }

    fn is_busy(&self) -> bool {
        self.job.as_ref().is_some_and(|job| !job.finished)
    }

    /// Shows the panel for the poster area covered by `tiles`.
    pub fn ui(&mut self, ui: &mut egui::Ui, store: &mut TileStore, tiles: &[TileKey]) {
        self.poll(store);

        let regions = store.regions();
        if regions.is_empty() {
            ui_kit::hint(
                ui,
                "No downloaded regions yet. Map data comes from Overpass, tile by tile.",
            );
        } else {
            let names: Vec<&str> = regions.iter().map(|r| r.manifest.name.as_str()).collect();
            ui_kit::row(ui, "Downloaded", |ui| {
                ui.label(names.join(", "));
            });
        }

        let missing: Vec<TileKey> = if tiles.len() > MAX_CHECKED_TILES {
            Vec::new()
        } else {
            tiles
                .iter()
                .copied()
                .filter(|t| !store.is_local(*t))
                .collect()
        };
        if tiles.len() > MAX_CHECKED_TILES {
            ui_kit::hint(ui, "Zoom in to see which regions the poster needs.");
        } else if missing.is_empty() {
            ui_kit::hint(ui, "The poster area is covered by downloaded data.");
        } else {
            self.suggestions_ui(ui, &missing);
        }

        ui.add_enabled_ui(!self.is_busy(), |ui| {
            if ui_kit::wide_button(ui, true, "Use a file you downloaded…")
                .on_hover_text("Import an .osm.pbf extract, e.g. from Geofabrik or BBBike")
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("OpenStreetMap extract", &["pbf"])
                    .pick_file()
            {
                self.start_file_import(path, ui.ctx());
            }
        });

        self.job_ui(ui);
        ui_kit::hint(
            ui,
            "Data © OpenStreetMap contributors. Extracts by Geofabrik.",
        );
    }

    fn suggestions_ui(&mut self, ui: &mut egui::Ui, missing: &[TileKey]) {
        let index = match &mut self.index {
            IndexState::NotLoaded => {
                let (tx, rx) = channel();
                let (cache_dir, user_agent) = (self.cache_dir.clone(), self.user_agent);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Index::load(&cache_dir, user_agent));
                    ctx.request_repaint();
                });
                self.index = IndexState::Loading(rx);
                return;
            }
            IndexState::Loading(rx) => {
                match rx.try_recv() {
                    Ok(Ok(index)) => self.index = IndexState::Ready(Arc::new(index)),
                    Ok(Err(err)) => self.index = IndexState::Failed(err),
                    Err(_) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Looking up regions…");
                        });
                    }
                }
                return;
            }
            IndexState::Failed(err) => {
                ui.colored_label(ui.visuals().error_fg_color, err.as_str());
                if ui.button("Try again").clicked() {
                    self.index = IndexState::NotLoaded;
                }
                return;
            }
            IndexState::Ready(index) => Arc::clone(index),
        };

        // Regions needed for the poster, with how many tiles each covers.
        let mut needed: BTreeMap<usize, usize> = BTreeMap::new();
        for tile in missing {
            let found = self.region_for_tile.entry(*tile).or_insert_with(|| {
                let (s, w, n, e) = tile.bbox();
                let found = index.find((s + n) / 2.0, (w + e) / 2.0)?;
                index.regions.iter().position(|r| r == found)
            });
            if let Some(i) = found {
                *needed.entry(*i).or_default() += 1;
            }
        }
        if needed.is_empty() {
            ui_kit::hint(ui, "No downloadable region covers this area.");
            return;
        }

        ui_kit::hint(ui, "Download the region once to draw posters offline:");
        for &i in needed.keys() {
            let region = &index.regions[i];
            let size = self.size_of(region, ui.ctx());
            let label = match size {
                Some(bytes) => format!("Download {} ({})", region.name, format_size(bytes)),
                None => format!("Download {}", region.name),
            };
            if ui_kit::wide_button(ui, !self.is_busy(), &label)
                .on_hover_text("Daily extract from download.geofabrik.de")
                .clicked()
            {
                self.start_download(region.clone(), ui.ctx());
            }
        }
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
                self.region_for_tile.clear();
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
        if !job.finished && ui_kit::wide_button(ui, true, "Cancel").clicked() {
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
