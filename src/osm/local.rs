//! Map data imported from downloaded OpenStreetMap extracts.
//!
//! Each imported region is a folder of tile files (see [`super::tilefile`])
//! on the same grid as the Overpass downloads, plus `shared.bin` for large
//! features such as big lakes that span many tiles, and `manifest.json`
//! describing the area the extract covers.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};

use super::overpass::TileKey;
use super::{Feature, Geometry, tilefile};

const MANIFEST_VERSION: u32 = 1;
pub const MANIFEST: &str = "manifest.json";
pub const SHARED: &str = "shared.bin";

/// Folder that holds all imported regions.
pub fn regions_dir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("local-v1")
}

/// The area an extract covers, as polygon rings of `[lon, lat]` points.
///
/// All rings together decide inside-ness with the even-odd rule, so holes
/// and multi-part regions work without knowing which ring is which.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Coverage {
    pub rings: Vec<Vec<[f64; 2]>>,
}

impl Coverage {
    pub fn from_bounds(south: f64, west: f64, north: f64, east: f64) -> Self {
        Self {
            rings: vec![vec![
                [west, south],
                [east, south],
                [east, north],
                [west, north],
                [west, south],
            ]],
        }
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        let mut inside = false;
        for ring in &self.rings {
            for pair in ring.windows(2) {
                let ([x1, y1], [x2, y2]) = (pair[0], pair[1]);
                if (y1 > lat) != (y2 > lat) && lon < x1 + (lat - y1) / (y2 - y1) * (x2 - x1) {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// Whether the whole tile lies inside, judged by its corners and centre.
    pub fn covers(&self, tile: TileKey) -> bool {
        let (s, w, n, e) = tile.bbox();
        // Pull the test points in a hair so a tile whose edge lies exactly on
        // the region's edge still counts.
        let inset = 1e-6;
        [
            (s + inset, w + inset),
            (s + inset, e - inset),
            (n - inset, w + inset),
            (n - inset, e - inset),
            ((s + n) / 2.0, (w + e) / 2.0),
        ]
        .into_iter()
        .all(|(lat, lon)| self.contains(lat, lon))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    /// Shown in the UI, e.g. "Minnesota".
    pub name: String,
    pub coverage: Coverage,
    /// Tiles that have a file; other covered tiles are empty.
    pub tiles: Vec<TileKey>,
    /// Size of the extract that was imported, for the UI.
    pub source_bytes: u64,
}

impl Manifest {
    pub fn new(name: String, coverage: Coverage, tiles: Vec<TileKey>, source_bytes: u64) -> Self {
        Self {
            version: MANIFEST_VERSION,
            name,
            coverage,
            tiles,
            source_bytes,
        }
    }
}

pub fn tile_path(region_dir: &Path, tile: TileKey) -> PathBuf {
    region_dir.join(format!("{}_{}.bin", tile.lat_index, tile.lon_index))
}

/// A large feature with its bounding box, kept in memory once loaded.
struct SharedFeature {
    bbox: (f64, f64, f64, f64),
    feature: Feature,
}

/// One imported region on disk.
pub struct Region {
    pub dir: PathBuf,
    pub manifest: Manifest,
    shared: OnceLock<Result<Vec<SharedFeature>, String>>,
}

impl Region {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        let text = std::fs::read_to_string(dir.join(MANIFEST)).map_err(|e| e.to_string())?;
        let manifest: Manifest = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        if manifest.version != MANIFEST_VERSION {
            return Err(format!("unsupported region format {}", manifest.version));
        }
        Ok(Self {
            dir,
            manifest,
            shared: OnceLock::new(),
        })
    }

    /// Features of one tile: its own file plus the large shared features
    /// that reach into it.
    pub fn load_tile(&self, tile: TileKey) -> Result<Vec<Feature>, String> {
        let mut features = if self.manifest.tiles.binary_search(&tile).is_ok() {
            tilefile::read(&tile_path(&self.dir, tile))?
        } else {
            Vec::new()
        };
        let shared = self
            .shared
            .get_or_init(|| {
                let features = tilefile::read(&self.dir.join(SHARED))?;
                Ok(features
                    .into_iter()
                    .map(|feature| SharedFeature {
                        bbox: bbox(&feature.geometry),
                        feature,
                    })
                    .collect())
            })
            .as_ref()
            .map_err(Clone::clone)?;
        let (s, w, n, e) = tile.bbox();
        features.extend(
            shared
                .iter()
                .filter(|f| f.bbox.0 <= n && f.bbox.2 >= s && f.bbox.1 <= e && f.bbox.3 >= w)
                .map(|f| f.feature.clone()),
        );
        Ok(features)
    }
}

/// (south, west, north, east) of a geometry.
pub fn bbox(geometry: &Geometry) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut add = |points: &[super::LatLon]| {
        for p in points {
            b = (
                b.0.min(p.lat),
                b.1.min(p.lon),
                b.2.max(p.lat),
                b.3.max(p.lon),
            );
        }
    };
    match geometry {
        Geometry::Line(points) => add(points),
        Geometry::Area(rings) => rings.iter().for_each(|r| add(r)),
    }
    b
}

/// All imported regions, smallest first so detailed extracts win.
pub fn open_regions(cache_dir: &Path) -> Vec<Arc<Region>> {
    let Ok(entries) = std::fs::read_dir(regions_dir(cache_dir)) else {
        return Vec::new();
    };
    let mut regions: Vec<Arc<Region>> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| Region::open(e.path()).ok())
        .map(Arc::new)
        .collect();
    regions.sort_by_key(|r| r.manifest.source_bytes);
    regions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygon_contains_points_and_respects_holes() {
        let mut coverage = Coverage::from_bounds(44.0, -94.0, 46.0, -92.0);
        assert!(coverage.contains(45.0, -93.0));
        assert!(!coverage.contains(47.0, -93.0));
        coverage.rings.push(vec![
            [-93.5, 44.5],
            [-92.5, 44.5],
            [-92.5, 45.5],
            [-93.5, 45.5],
            [-93.5, 44.5],
        ]);
        assert!(!coverage.contains(45.0, -93.0));
        assert!(coverage.contains(44.2, -93.0));
    }

    #[test]
    fn tiles_are_covered_only_when_fully_inside() {
        let coverage = Coverage::from_bounds(44.9, -93.3, 45.0, -93.2);
        let inside = TileKey {
            lat_index: 449,
            lon_index: -933,
        };
        assert!(coverage.covers(inside));
        let partly = TileKey {
            lat_index: 449,
            lon_index: -932,
        };
        assert!(!coverage.covers(partly));
    }
}
