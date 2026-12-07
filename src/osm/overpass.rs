//! Downloads map features from the Overpass API in fixed-size tiles.
//!
//! Tiles sit on a global grid, so nearby posters reuse each other's
//! downloads. Raw responses are cached on disk; a query change bumps
//! [`QUERY_VERSION`] so old cache files are ignored.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use super::multipolygon::{assemble_rings, is_closed};
use super::{ElementId, Feature, Geometry, LatLon, Tags, classify};

const ENDPOINT: &str = "https://overpass-api.de/api/interpreter";
/// Tile size in degrees.
pub const TILE_DEG: f64 = 0.1;
const QUERY_VERSION: u32 = 1;
const MAX_RESPONSE_BYTES: u64 = 512 * 1024 * 1024;
const RETRIES: u32 = 4;

/// A tile on the global download grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    pub lat_index: i32,
    pub lon_index: i32,
}

impl TileKey {
    /// (south, west, north, east) in degrees.
    pub fn bbox(self) -> (f64, f64, f64, f64) {
        let south = f64::from(self.lat_index) * TILE_DEG;
        let west = f64::from(self.lon_index) * TILE_DEG;
        (south, west, south + TILE_DEG, west + TILE_DEG)
    }
}

/// All tiles that touch the given box.
pub fn tiles_covering(south: f64, west: f64, north: f64, east: f64) -> Vec<TileKey> {
    let index = |deg: f64| (deg / TILE_DEG).floor() as i32;
    let mut tiles = Vec::new();
    for lat_index in index(south)..=index(north) {
        for lon_index in index(west)..=index(east) {
            tiles.push(TileKey {
                lat_index,
                lon_index,
            });
        }
    }
    tiles
}

fn query(tile: TileKey) -> String {
    let (s, w, n, e) = tile.bbox();
    format!(
        r#"[out:json][timeout:180][bbox:{s:.4},{w:.4},{n:.4},{e:.4}];
(
  way["highway"]["footway"!~"^(sidewalk|crossing)$"]["service"!~"^(driveway|parking_aisle|drive-through)$"];
  way["railway"~"^(rail|light_rail|subway|tram|narrow_gauge)$"];
  way["waterway"~"^(river|stream|canal|riverbank)$"];
  wr["natural"~"^(water|wood)$"];
  wr["landuse"~"^(reservoir|basin|forest|grass|meadow|cemetery|recreation_ground|residential|commercial|industrial|retail)$"];
  wr["leisure"~"^(park|nature_reserve|golf_course)$"];
);
out geom;"#
    )
}

fn cache_path(cache_dir: &Path, tile: TileKey) -> PathBuf {
    cache_dir
        .join(format!("overpass-v{QUERY_VERSION}"))
        .join(format!("{}_{}.json", tile.lat_index, tile.lon_index))
}

/// Whether a tile is already on disk.
pub fn is_cached(cache_dir: &Path, tile: TileKey) -> bool {
    cache_path(cache_dir, tile).exists()
}

/// Loads a tile from the disk cache, or downloads and caches it.
pub fn load_tile(
    cache_dir: &Path,
    tile: TileKey,
    user_agent: &str,
) -> Result<Vec<Feature>, String> {
    let path = cache_path(cache_dir, tile);
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(features) = parse(&bytes) {
            return Ok(features);
        }
        // A corrupt cache file is downloaded again.
    }

    let bytes = download(tile, user_agent)?;
    let features = parse(&bytes)?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    Ok(features)
}

fn download(tile: TileKey, user_agent: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let query = query(tile);

    let mut last_error = String::new();
    for attempt in 0..RETRIES {
        if attempt > 0 {
            // Overpass asks clients to back off when it is busy.
            std::thread::sleep(Duration::from_secs(10 * u64::from(attempt)));
        }
        let response = agent
            .post(ENDPOINT)
            .header("User-Agent", user_agent)
            .send_form([("data", query.as_str())]);
        match response {
            Ok(mut response) => {
                return response
                    .body_mut()
                    .with_config()
                    .limit(MAX_RESPONSE_BYTES)
                    .read_to_vec()
                    .map_err(|e| format!("Download failed: {e}"));
            }
            Err(ureq::Error::StatusCode(code @ (429 | 502 | 503 | 504))) => {
                last_error = format!("Overpass server busy (HTTP {code})");
            }
            Err(e) => return Err(format!("Download failed: {e}")),
        }
    }
    Err(last_error)
}

#[derive(Deserialize)]
struct Response {
    #[serde(default)]
    remark: Option<String>,
    elements: Vec<Element>,
}

#[derive(Deserialize, Clone, Copy)]
struct Point {
    lat: f64,
    lon: f64,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Element {
    Way {
        id: u64,
        #[serde(default)]
        tags: Tags,
        #[serde(default)]
        geometry: Vec<Option<Point>>,
    },
    Relation {
        id: u64,
        #[serde(default)]
        tags: Tags,
        #[serde(default)]
        members: Vec<Member>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Member {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    geometry: Vec<Option<Point>>,
}

fn points(geometry: &[Option<Point>]) -> Vec<LatLon> {
    geometry
        .iter()
        .flatten()
        .map(|p| LatLon {
            lat: p.lat,
            lon: p.lon,
        })
        .collect()
}

/// Turns an Overpass JSON response into classified features.
pub fn parse(bytes: &[u8]) -> Result<Vec<Feature>, String> {
    let response: Response =
        serde_json::from_slice(bytes).map_err(|e| format!("Unexpected Overpass response: {e}"))?;
    if let Some(remark) = response.remark.filter(|r| r.contains("error")) {
        return Err(format!("Overpass error: {remark}"));
    }

    let mut features = Vec::new();
    for element in response.elements {
        match element {
            Element::Way { id, tags, geometry } => {
                let Some(layer) = classify(&tags) else {
                    continue;
                };
                let line = points(&geometry);
                let geometry = if layer.is_area() {
                    if !is_closed(&line) {
                        continue;
                    }
                    Geometry::Area(vec![line])
                } else {
                    if line.len() < 2 {
                        continue;
                    }
                    Geometry::Line(line)
                };
                features.push(Feature {
                    id: ElementId::Way(id),
                    layer,
                    geometry,
                });
            }
            Element::Relation { id, tags, members } => {
                if tags.get("type").map(String::as_str) != Some("multipolygon") {
                    continue;
                }
                let Some(layer) = classify(&tags).filter(|l| l.is_area()) else {
                    continue;
                };
                let ways = members
                    .iter()
                    .filter(|m| m.kind == "way")
                    .map(|m| points(&m.geometry))
                    .collect();
                let rings = assemble_rings(ways);
                if !rings.is_empty() {
                    features.push(Feature {
                        id: ElementId::Relation(id),
                        layer,
                        geometry: Geometry::Area(rings),
                    });
                }
            }
            Element::Other => {}
        }
    }
    Ok(features)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::{Layer, RoadClass};

    #[test]
    fn covering_tiles_span_the_box() {
        let tiles = tiles_covering(44.85, -93.35, 45.05, -93.05);
        // Latitude rows 448..=450, longitude columns -934..=-931.
        assert_eq!(tiles.len(), 3 * 4);
        assert!(tiles.contains(&TileKey {
            lat_index: 448,
            lon_index: -934
        }));
        let (s, w, n, e) = tiles[0].bbox();
        assert!((n - s - TILE_DEG).abs() < 1e-9 && (e - w - TILE_DEG).abs() < 1e-9);
    }

    #[test]
    fn query_uses_tile_bbox() {
        let q = query(TileKey {
            lat_index: 449,
            lon_index: -933,
        });
        assert!(
            q.contains("[bbox:44.9000,-93.3000,45.0000,-93.2000]"),
            "{q}"
        );
        assert!(q.trim_end().ends_with("out geom;"));
    }

    #[test]
    fn parses_ways_and_multipolygons() {
        let json = br#"{
          "version": 0.6,
          "elements": [
            {"type": "node", "id": 1, "lat": 0, "lon": 0},
            {"type": "way", "id": 10, "tags": {"highway": "primary"},
             "geometry": [{"lat": 45.0, "lon": -93.0}, {"lat": 45.1, "lon": -93.1}]},
            {"type": "way", "id": 11, "tags": {"natural": "water"},
             "geometry": [{"lat": 45.0, "lon": -93.0}, {"lat": 45.1, "lon": -93.0}]},
            {"type": "relation", "id": 20,
             "tags": {"type": "multipolygon", "natural": "water"},
             "members": [
               {"type": "way", "ref": 1, "role": "outer",
                "geometry": [{"lat": 0, "lon": 0}, {"lat": 0, "lon": 1}, {"lat": 1, "lon": 1}]},
               {"type": "way", "ref": 2, "role": "outer",
                "geometry": [{"lat": 1, "lon": 1}, {"lat": 1, "lon": 0}, {"lat": 0, "lon": 0}]},
               {"type": "node", "ref": 3, "role": "label", "lat": 0.5, "lon": 0.5}
             ]}
          ]
        }"#;
        let features = parse(json).unwrap();
        // The unclosed water way is skipped.
        assert_eq!(features.len(), 2);
        assert_eq!(features[0].layer, Layer::Road(RoadClass::Primary));
        assert_eq!(features[1].id, ElementId::Relation(20));
        match &features[1].geometry {
            Geometry::Area(rings) => assert_eq!(rings.len(), 1),
            other => panic!("expected area, got {other:?}"),
        }
    }

    #[test]
    fn reports_overpass_runtime_errors() {
        let json = br#"{"remark": "runtime error: Query timed out", "elements": []}"#;
        assert!(parse(json).is_err());
    }

    /// Hits the real Overpass API: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore = "downloads from the network"]
    fn downloads_a_real_tile() {
        let dir = std::env::temp_dir().join("artmapper-test-cache");
        let tile = TileKey {
            lat_index: 449,
            lon_index: -933,
        };
        let start = std::time::Instant::now();
        let features = load_tile(&dir, tile, crate::app::USER_AGENT).unwrap();
        let bytes = std::fs::metadata(cache_path(&dir, tile)).unwrap().len();
        let mut counts = std::collections::BTreeMap::new();
        for f in &features {
            *counts.entry(format!("{:?}", f.layer)).or_insert(0) += 1;
        }
        println!(
            "{} features, {} MB, {:?}",
            features.len(),
            bytes / 1_000_000,
            start.elapsed()
        );
        println!("{counts:#?}");
        assert!(features.len() > 1000);
    }
}
