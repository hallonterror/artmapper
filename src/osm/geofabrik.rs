//! Finds and downloads OpenStreetMap extracts from Geofabrik
//! (<https://download.geofabrik.de>), which publishes daily extracts for
//! countries, states and regions together with their outlines.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use super::local::Coverage;

const INDEX_URL: &str = "https://download.geofabrik.de/index-v1.json";
/// The index changes rarely; regions are added a few times a year.
const INDEX_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

/// A downloadable extract.
#[derive(Debug, Clone, PartialEq)]
pub struct GeoRegion {
    pub id: String,
    pub name: String,
    pub pbf_url: String,
    pub coverage: Coverage,
    /// (south, west, north, east), to skip far-away regions quickly.
    bbox: (f64, f64, f64, f64),
}

#[derive(Debug, Clone, Default)]
pub struct Index {
    pub regions: Vec<GeoRegion>,
}

impl Index {
    /// Loads the region index from the cache, downloading it when missing
    /// or a month old.
    pub fn load(cache_dir: &Path, user_agent: &str) -> Result<Self, String> {
        let path = cache_dir.join("geofabrik-index-v1.json");
        let fresh = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age < INDEX_MAX_AGE);
        if !fresh {
            match fetch_index(user_agent) {
                Ok(bytes) => {
                    std::fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
                    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                }
                // An old index is better than none.
                Err(err) if !path.exists() => return Err(err),
                Err(_) => {}
            }
        }
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let json: Value = serde_json::from_slice(bytes)
            .map_err(|e| format!("Could not read the Geofabrik index: {e}"))?;
        let features = json["features"]
            .as_array()
            .ok_or("The Geofabrik index has no regions")?;
        let regions = features.iter().filter_map(parse_region).collect();
        Ok(Self { regions })
    }

    /// The smallest region that contains the point.
    pub fn find(&self, lat: f64, lon: f64) -> Option<&GeoRegion> {
        self.regions
            .iter()
            .filter(|r| {
                let (s, w, n, e) = r.bbox;
                (s..=n).contains(&lat) && (w..=e).contains(&lon)
            })
            .filter(|r| r.coverage.contains(lat, lon))
            .min_by(|a, b| a.area().total_cmp(&b.area()))
    }
}

fn parse_region(feature: &Value) -> Option<GeoRegion> {
    let props = &feature["properties"];
    let geometry = &feature["geometry"];
    let polygons: Vec<Value> = match geometry["type"].as_str()? {
        "MultiPolygon" => geometry["coordinates"].as_array()?.clone(),
        "Polygon" => vec![geometry["coordinates"].clone()],
        _ => return None,
    };
    let rings: Vec<Vec<[f64; 2]>> = polygons
        .iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|ring| serde_json::from_value(ring.clone()).ok())
        .collect();
    let (mut w, mut s, mut e, mut n) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for [lon, lat] in rings.iter().flatten() {
        (w, s, e, n) = (w.min(*lon), s.min(*lat), e.max(*lon), n.max(*lat));
    }
    Some(GeoRegion {
        id: props["id"].as_str()?.to_owned(),
        name: props["name"].as_str()?.to_owned(),
        pbf_url: props["urls"]["pbf"].as_str()?.to_owned(),
        coverage: Coverage { rings },
        bbox: (s, w, n, e),
    })
}

impl GeoRegion {
    /// A file-name-safe form of the id ("us/minnesota" → "us-minnesota").
    pub fn folder_name(&self) -> String {
        self.id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '-'
                }
            })
            .collect()
    }

    /// Bounding-box area in square degrees, to prefer the smallest region.
    fn area(&self) -> f64 {
        let (s, w, n, e) = self.bbox;
        (n - s) * (e - w)
    }
}

fn agent(user_agent: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(user_agent)
        .timeout_connect(Some(Duration::from_secs(30)))
        // Geofabrik redirects downloads to its mirrors.
        .max_redirects(5)
        .build()
        .into()
}

fn fetch_index(user_agent: &str) -> Result<Vec<u8>, String> {
    agent(user_agent)
        .get(INDEX_URL)
        .call()
        .map_err(|e| format!("Could not get the Geofabrik index: {e}"))?
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("Could not get the Geofabrik index: {e}"))
}

/// Size of the extract in bytes, if the server says.
pub fn download_size(region: &GeoRegion, user_agent: &str) -> Option<u64> {
    let response = agent(user_agent).head(&region.pbf_url).call().ok()?;
    response
        .headers()
        .get("content-length")?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

/// Downloads the extract to `dest`, reporting (bytes so far, total).
///
/// Data goes to a `.part` file that is renamed when complete, so an
/// interrupted download is never mistaken for a finished one.
pub fn download(
    region: &GeoRegion,
    dest: &Path,
    user_agent: &str,
    progress: &dyn Fn(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not download {}: {e}", region.name);
    let mut response = agent(user_agent)
        .get(&region.pbf_url)
        .call()
        .map_err(|e| fail(&e))?;
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse().ok());

    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    }
    let part = dest.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| fail(&e))?;
    let mut body = response.body_mut().with_config().limit(u64::MAX).reader();
    let mut buf = vec![0; 1 << 20];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            drop(file);
            let _ = std::fs::remove_file(&part);
            return Err("Download cancelled".into());
        }
        let n = body.read(&mut buf).map_err(|e| fail(&e))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| fail(&e))?;
        done += n as u64;
        progress(done, total);
    }
    if total.is_some_and(|t| t != done) {
        let _ = std::fs::remove_file(&part);
        return Err(fail(&"the download was cut short"));
    }
    file.sync_all().map_err(|e| fail(&e))?;
    std::fs::rename(&part, dest).map_err(|e| fail(&e))?;
    Ok(dest.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = r#"{"type":"FeatureCollection","features":[
      {"type":"Feature","properties":{"id":"us","name":"United States","urls":{"pbf":"https://x/us.pbf"}},
       "geometry":{"type":"MultiPolygon","coordinates":[[[[-125,24],[-66,24],[-66,50],[-125,50],[-125,24]]]]}},
      {"type":"Feature","properties":{"id":"minnesota","name":"Minnesota","urls":{"pbf":"https://x/mn.pbf"}},
       "geometry":{"type":"MultiPolygon","coordinates":[[[[-97.3,43.4],[-89.4,43.4],[-89.4,49.4],[-97.3,49.4],[-97.3,43.4]]]]}},
      {"type":"Feature","properties":{"id":"broken","name":"No geometry"},"geometry":null}
    ]}"#;

    #[test]
    fn finds_the_smallest_region_containing_a_point() {
        let index = Index::parse(INDEX.as_bytes()).unwrap();
        assert_eq!(index.regions.len(), 2);
        let mut region = index.regions[1].clone();
        region.id = "us/minnesota".into();
        assert_eq!(region.folder_name(), "us-minnesota");
        assert_eq!(index.find(44.98, -93.27).unwrap().id, "minnesota");
        assert_eq!(index.find(40.7, -74.0).unwrap().id, "us");
        assert!(index.find(59.3, 18.1).is_none());
    }

    /// Downloads the real index and the tiny Monaco extract:
    /// `cargo test -- --ignored downloads_monaco`.
    #[test]
    #[ignore = "downloads from Geofabrik"]
    fn downloads_monaco() {
        let dir = std::env::temp_dir().join("artmapper-test-geofabrik");
        let index = Index::load(&dir, crate::app::USER_AGENT).unwrap();
        let monaco = index.find(43.735, 7.42).unwrap();
        assert_eq!(monaco.id, "monaco");
        let size = download_size(monaco, crate::app::USER_AGENT).unwrap();
        let path = download(
            monaco,
            &dir.join("monaco.osm.pbf"),
            crate::app::USER_AGENT,
            &|_, _| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(std::fs::metadata(path).unwrap().len(), size);
    }
}
