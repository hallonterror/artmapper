//! Imports an OpenStreetMap extract (`.osm.pbf`, as published by Geofabrik
//! or BBBike) into a local region of tile files.
//!
//! The file is read three times, each pass decoded in parallel:
//! 1. multipolygon relations we draw, noting their member ways;
//! 2. ways we draw or that belong to those relations, keeping node ids;
//! 3. coordinates of just the nodes those ways use.
//!
//! The sea is then built from the coastline (see [`super::coast`]).
//!
//! Only the kept nodes are held in memory. Minnesota (290 MB) imports in a
//! couple of seconds with a peak of about 1.7 GB.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use osmpbf::{Element, ElementReader, RelMemberType};
use rayon::prelude::*;

use super::coast;
use super::local::{self, Coverage, Manifest};
use super::multipolygon::assemble_rings;
use super::tile::{TileKey, tiles_covering};
use super::{ElementId, Feature, Geometry, LatLon, Layer, classify_with, tilefile};

const PASSES: u64 = 3;
/// Features touching more tiles than this are stored once in `shared.bin`
/// instead of being copied into every tile.
const SHARED_TILE_LIMIT: usize = 4;
/// Marks a node whose coordinates were not found in the file.
const MISSING: u64 = u64::MAX;

#[derive(Debug, Clone, PartialEq)]
pub struct ImportSummary {
    pub features: usize,
    pub tiles: usize,
}

struct RelationRec {
    id: i64,
    layer: Layer,
    ways: Vec<i64>,
}

struct WayRec {
    id: i64,
    /// `None` for ways kept only because a relation uses them.
    layer: Option<Layer>,
    /// Part of the coastline, which has the sea on its right.
    coast: bool,
    refs: Vec<i64>,
}

/// Imports `pbf` into the region folder `out_dir`, replacing what was there.
///
/// `coverage` is the area the extract is known to cover completely; without
/// it the bounding box of the data is used. `progress` gets values from 0 to
/// 1; setting `cancel` stops the import with an error.
pub fn import(
    pbf: &Path,
    out_dir: &Path,
    name: &str,
    coverage: Option<Coverage>,
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
) -> Result<ImportSummary, String> {
    let total = std::fs::metadata(pbf)
        .map_err(|e| format!("Could not read {}: {e}", pbf.display()))?
        .len()
        .max(1);
    let pass = |index: u64| {
        move |bytes: u64| {
            progress(((index * total + bytes.min(total)) as f64 / (PASSES * total) as f64) as f32);
        }
    };

    // Pass 1: relations.
    let relations: Vec<RelationRec> = read_pass(pbf, &pass(0), cancel, |element| {
        let Element::Relation(relation) = element else {
            return Vec::new();
        };
        let tag = |key: &str| relation.tags().find(|(k, _)| *k == key).map(|(_, v)| v);
        if tag("type") != Some("multipolygon") {
            return Vec::new();
        }
        match classify_with(tag) {
            Some(layer) if layer.is_area() => vec![RelationRec {
                id: relation.id(),
                layer,
                ways: relation
                    .members()
                    .filter(|m| m.member_type == RelMemberType::Way)
                    .map(|m| m.member_id)
                    .collect(),
            }],
            _ => Vec::new(),
        }
    })?;
    let members: HashSet<i64> = relations.iter().flat_map(|r| r.ways.clone()).collect();

    // Pass 2: ways.
    let ways: Vec<WayRec> = read_pass(pbf, &pass(1), cancel, |element| {
        let Element::Way(way) = element else {
            return Vec::new();
        };
        let tag = |key: &str| way.tags().find(|(k, _)| *k == key).map(|(_, v)| v);
        let refs: Vec<i64> = way.refs().collect();
        let closed = refs.len() >= 4 && refs.first() == refs.last();
        let layer = classify_with(tag).filter(|l| !l.is_area() || closed);
        let coast = tag("natural") == Some("coastline");
        if layer.is_none() && !coast && !members.contains(&way.id()) {
            return Vec::new();
        }
        vec![WayRec {
            id: way.id(),
            layer,
            coast,
            refs,
        }]
    })?;

    // Pass 3: node coordinates.
    let mut needed: Vec<i64> = ways.iter().flat_map(|w| w.refs.iter().copied()).collect();
    needed.par_sort_unstable();
    needed.dedup();
    let coords: Vec<AtomicU64> = (0..needed.len()).map(|_| AtomicU64::new(MISSING)).collect();
    read_pass(pbf, &pass(2), cancel, |element| {
        let (id, lat, lon) = match element {
            Element::DenseNode(n) => (n.id(), n.decimicro_lat(), n.decimicro_lon()),
            Element::Node(n) => (n.id(), n.decimicro_lat(), n.decimicro_lon()),
            _ => return Vec::<()>::new(),
        };
        if let Ok(index) = needed.binary_search(&id) {
            coords[index].store(pack(lat, lon), Ordering::Relaxed);
        }
        Vec::new()
    })?;
    progress(1.0);

    let point = |id: &i64| {
        let index = needed.binary_search(id).ok()?;
        unpack(coords[index].load(Ordering::Relaxed))
    };
    let line = |refs: &[i64]| -> Vec<LatLon> { refs.iter().filter_map(point).collect() };

    // The shore of the sea is drawn like the shore of a lake.
    let mut features: Vec<Feature> = ways
        .par_iter()
        .filter(|way| way.coast)
        .map(|way| Feature {
            id: ElementId::Way(way.id as u64),
            layer: Layer::WaterArea,
            geometry: Geometry::Line(line(&way.refs)),
        })
        .filter(|f| matches!(&f.geometry, Geometry::Line(points) if points.len() >= 2))
        .collect();
    let coastline: Vec<Vec<LatLon>> = features
        .iter()
        .filter_map(|f| match &f.geometry {
            Geometry::Line(points) => Some(points.clone()),
            Geometry::Area(_) => None,
        })
        .collect();
    features.par_extend(ways.par_iter().filter_map(|way| {
        let layer = way.layer?;
        let points = line(&way.refs);
        let geometry = if layer.is_area() {
            (points.len() >= 4 && points.first() == points.last())
                .then(|| Geometry::Area(vec![points]))?
        } else {
            (points.len() >= 2).then_some(Geometry::Line(points))?
        };
        Some(Feature {
            id: ElementId::Way(way.id as u64),
            layer,
            geometry,
        })
    }));
    let way_index: HashMap<i64, usize> = ways.iter().enumerate().map(|(i, w)| (w.id, i)).collect();
    features.par_extend(relations.par_iter().filter_map(|relation| {
        let parts = relation
            .ways
            .iter()
            .filter_map(|id| way_index.get(id))
            .map(|&i| line(&ways[i].refs))
            .collect();
        let rings = assemble_rings(parts);
        (!rings.is_empty()).then_some(Feature {
            id: ElementId::Relation(relation.id as u64),
            layer: relation.layer,
            geometry: Geometry::Area(rings),
        })
    }));
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }

    let coverage = coverage.unwrap_or_else(|| data_bounds(&features));
    features.extend(coast::sea(coastline, &coverage));
    write_region(out_dir, name, coverage, &features, total)
}

const CANCELLED: &str = "Import cancelled";

/// Writes tiles, shared features and the manifest. The region is built in a
/// temporary folder and swapped in at the end, so a failed import never
/// leaves a half-written region that looks complete.
fn write_region(
    out_dir: &Path,
    name: &str,
    coverage: Coverage,
    features: &[Feature],
    source_bytes: u64,
) -> Result<ImportSummary, String> {
    let mut by_tile: HashMap<TileKey, Vec<&Feature>> = HashMap::new();
    let mut shared: Vec<&Feature> = Vec::new();
    for feature in features {
        // The sea of a tile reaches a little into its neighbours, but is
        // only stored in its own tile.
        if let ElementId::Sea(tile) = feature.id {
            by_tile.entry(tile).or_default().push(feature);
            continue;
        }
        let (s, w, n, e) = local::bbox(&feature.geometry);
        let tiles = tiles_covering(s, w, n, e);
        if tiles.len() > SHARED_TILE_LIMIT {
            shared.push(feature);
        } else {
            for tile in tiles {
                by_tile.entry(tile).or_default().push(feature);
            }
        }
    }

    let building = out_dir.with_extension("importing");
    let _ = std::fs::remove_dir_all(&building);
    std::fs::create_dir_all(&building).map_err(|e| e.to_string())?;
    by_tile.par_iter().try_for_each(|(tile, features)| {
        tilefile::write(
            &local::tile_path(&building, *tile),
            features.iter().copied(),
        )
    })?;
    tilefile::write(&building.join(local::SHARED), shared.iter().copied())?;

    let mut tiles: Vec<TileKey> = by_tile.keys().copied().collect();
    tiles.sort();
    let summary = ImportSummary {
        features: features.len(),
        tiles: tiles.len(),
    };
    let manifest = Manifest::new(name.to_owned(), coverage, tiles, source_bytes);
    let json = serde_json::to_string(&manifest).map_err(|e| e.to_string())?;
    std::fs::write(building.join(local::MANIFEST), json).map_err(|e| e.to_string())?;

    let _ = std::fs::remove_dir_all(out_dir);
    std::fs::rename(&building, out_dir).map_err(|e| e.to_string())?;
    Ok(summary)
}

/// Bounding box of all features, for extracts without a known outline.
fn data_bounds(features: &[Feature]) -> Coverage {
    let b = features
        .iter()
        .map(|f| local::bbox(&f.geometry))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
        .unwrap_or_default();
    Coverage::from_bounds(b.0, b.1, b.2, b.3)
}

/// Reads the whole file once, calling `map` on every element in parallel
/// and concatenating the results.
fn read_pass<T: Send>(
    pbf: &Path,
    progress: &(dyn Fn(u64) + Sync),
    cancel: &AtomicBool,
    map: impl for<'a> Fn(Element<'a>) -> Vec<T> + Sync + Send,
) -> Result<Vec<T>, String> {
    let file = File::open(pbf).map_err(|e| format!("Could not open {}: {e}", pbf.display()))?;
    let reader = ProgressReader {
        inner: BufReader::new(file),
        read: 0,
        reported: 0,
        progress,
        cancel,
    };
    let result = ElementReader::new(reader).par_map_reduce(map, Vec::new, |mut a, mut b| {
        if a.len() < b.len() {
            std::mem::swap(&mut a, &mut b);
        }
        a.append(&mut b);
        a
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.into());
    }
    result.map_err(|e| format!("Could not read {}: {e}", pbf.display()))
}

/// Counts bytes for the progress bar and stops reading when cancelled.
struct ProgressReader<'a, R> {
    inner: R,
    read: u64,
    reported: u64,
    progress: &'a (dyn Fn(u64) + Sync),
    cancel: &'a AtomicBool,
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::other(CANCELLED));
        }
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        if self.read - self.reported > 4 << 20 {
            self.reported = self.read;
            (self.progress)(self.read);
        }
        Ok(n)
    }
}

fn pack(lat: i32, lon: i32) -> u64 {
    (u64::from(lat as u32) << 32) | u64::from(lon as u32)
}

fn unpack(packed: u64) -> Option<LatLon> {
    (packed != MISSING).then(|| LatLon {
        lat: f64::from((packed >> 32) as u32 as i32) * 1e-7,
        lon: f64::from(packed as u32 as i32) * 1e-7,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_coordinates_losslessly() {
        for (lat, lon) in [(449_778_000, -932_650_000), (-339_000_000, 1_512_000_000)] {
            let p = unpack(pack(lat, lon)).unwrap();
            assert!((p.lat - f64::from(lat) * 1e-7).abs() < 1e-12);
            assert!((p.lon - f64::from(lon) * 1e-7).abs() < 1e-12);
        }
        assert_eq!(unpack(MISSING), None);
    }

    /// Imports a real extract: `ARTMAPPER_PBF=path/to/file.osm.pbf cargo
    /// test --release -- --ignored imports_a_real_extract --nocapture`.
    #[test]
    #[ignore = "needs an .osm.pbf file in ARTMAPPER_PBF"]
    fn imports_a_real_extract() {
        let pbf = std::env::var("ARTMAPPER_PBF").expect("set ARTMAPPER_PBF");
        let out = std::env::temp_dir().join("artmapper-test-region");
        let start = std::time::Instant::now();
        let summary = import(
            Path::new(&pbf),
            &out,
            "Test",
            None,
            &|p| eprint!("\r{:.0}%", p * 100.0),
            &AtomicBool::new(false),
        )
        .unwrap();
        eprintln!("\n{summary:?} in {:.1?}", start.elapsed());
        assert!(summary.features > 0);
        let region = local::Region::open(out).unwrap();
        assert_eq!(region.manifest.tiles.len(), summary.tiles);
    }
}
