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
        // A stalled connection fails (and is retried) instead of hanging.
        .timeout_per_read(Some(Duration::from_secs(60)))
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
/// interrupted download is never mistaken for a finished one. A dropped
/// connection is retried from where it stopped, and a `.part` file left by
/// an earlier attempt is continued, as long as the server still has the
/// same file (checked with its `ETag` or `Last-Modified`).
pub fn download(
    region: &GeoRegion,
    dest: &Path,
    user_agent: &str,
    progress: &dyn Fn(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    download_url(
        &region.pbf_url,
        &region.name,
        dest,
        user_agent,
        progress,
        cancel,
    )
}

/// Attempts in a row that may fail without any progress before giving up.
const MAX_ATTEMPTS: u32 = 5;

fn download_url(
    url: &str,
    name: &str,
    dest: &Path,
    user_agent: &str,
    progress: &dyn Fn(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<PathBuf, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Could not download {name}: {e}");
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    }
    let part = Part::new(dest);
    let agent = agent(user_agent);
    let mut failures = 0;
    loop {
        let before = part.len();
        match fetch(&agent, url, &part, progress, cancel) {
            Ok(()) => break,
            Err(Fetch::Cancelled) => {
                part.remove();
                return Err("Download cancelled".into());
            }
            Err(Fetch::Failed(err)) => {
                failures = if part.len() > before { 1 } else { failures + 1 };
                if failures >= MAX_ATTEMPTS {
                    return Err(fail(&format!(
                        "{err}. Try again later; the download continues where it stopped."
                    )));
                }
                // Wait a little longer each time, but stay cancellable.
                for _ in 0..(2u64 << failures) * 5 {
                    if cancel.load(Ordering::Relaxed) {
                        part.remove();
                        return Err("Download cancelled".into());
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
    std::fs::rename(&part.data, dest).map_err(|e| fail(&e))?;
    let _ = std::fs::remove_file(&part.tag);
    Ok(dest.to_owned())
}

/// A partial download: the data so far, and next to it the server's tag
/// for the file, so a later attempt knows whether it may continue.
struct Part {
    data: PathBuf,
    tag: PathBuf,
}

impl Part {
    fn new(dest: &Path) -> Self {
        Self {
            data: dest.with_extension("part"),
            tag: dest.with_extension("part-tag"),
        }
    }

    fn len(&self) -> u64 {
        std::fs::metadata(&self.data).map_or(0, |m| m.len())
    }

    /// The tag and length to continue from, if there is anything to continue.
    fn resume_from(&self) -> Option<(String, u64)> {
        let tag = std::fs::read_to_string(&self.tag).ok()?;
        let len = self.len();
        (len > 0 && !tag.is_empty()).then_some((tag, len))
    }

    fn remove(&self) {
        let _ = std::fs::remove_file(&self.data);
        let _ = std::fs::remove_file(&self.tag);
    }
}

enum Fetch {
    Cancelled,
    Failed(String),
}

/// One request: continues the partial file if the server allows it,
/// otherwise starts it over. Returns once the whole file is on disk.
fn fetch(
    agent: &ureq::Agent,
    url: &str,
    part: &Part,
    progress: &dyn Fn(u64, Option<u64>),
    cancel: &AtomicBool,
) -> Result<(), Fetch> {
    let failed = |e: &dyn std::fmt::Display| Fetch::Failed(e.to_string());
    let resume = part.resume_from();
    let mut request = agent.get(url);
    if let Some((tag, len)) = &resume {
        // If-Range: the server sends the rest only if the file is unchanged,
        // and the whole new file otherwise.
        request = request
            .header("Range", format!("bytes={len}-"))
            .header("If-Range", tag);
    }
    let mut response = match request.call() {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(416)) => {
            // The range no longer fits the file; start over next time.
            part.remove();
            return Err(failed(&"the server refused to continue the download"));
        }
        Err(e) => return Err(failed(&e)),
    };
    let length: Option<u64> = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse().ok());

    let continuing = response.status() == 206 && resume.is_some();
    let mut file = if continuing {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&part.data)
            .map_err(|e| failed(&e))?
    } else {
        // A fresh start: remember the server's tag for the file, if it
        // gives one that can be used to continue later.
        let _ = std::fs::remove_file(&part.tag);
        let file = std::fs::File::create(&part.data).map_err(|e| failed(&e))?;
        if let Some(tag) = resume_tag(response.headers()) {
            std::fs::write(&part.tag, tag).map_err(|e| failed(&e))?;
        }
        file
    };
    let start = if continuing { part.len() } else { 0 };
    let total = length.map(|l| start + l);

    let mut body = response.body_mut().with_config().limit(u64::MAX).reader();
    let mut buf = vec![0; 1 << 20];
    let mut done = start;
    progress(done, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Fetch::Cancelled);
        }
        let n = body.read(&mut buf).map_err(|e| failed(&e))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| failed(&e))?;
        done += n as u64;
        progress(done, total);
    }
    file.sync_all().map_err(|e| failed(&e))?;
    if total.is_some_and(|t| t != done) {
        return Err(failed(&"the connection was cut off"));
    }
    Ok(())
}

/// A validator usable in `If-Range`: a strong `ETag`, else `Last-Modified`.
fn resume_tag(headers: &ureq::http::HeaderMap) -> Option<String> {
    let get = |name| headers.get(name)?.to_str().ok().map(str::to_owned);
    get("etag")
        .filter(|t| !t.starts_with("W/"))
        .or_else(|| get("last-modified"))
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

    /// A tiny HTTP server answering one connection per handler. Each
    /// handler gets the request head and returns the raw bytes to send.
    fn serve(handlers: Vec<fn(&str) -> Vec<u8>>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::BufRead;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x.osm.pbf", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for handler in handlers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" || line.is_empty() {
                        break;
                    }
                    head.push_str(&line.to_ascii_lowercase());
                }
                stream.write_all(&handler(&head)).unwrap();
                requests.push(head);
            }
            requests
        });
        (url, handle)
    }

    const BODY: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

    fn response(status: &str, etag: &str, len: usize, body: &[u8]) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status}\r\netag: \"{etag}\"\r\ncontent-length: {len}\r\nconnection: close\r\n\r\n"
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn get(url: &str, dest: &Path) -> Result<PathBuf, String> {
        download_url(
            url,
            "Test",
            dest,
            "test",
            &|_, _| {},
            &AtomicBool::new(false),
        )
    }

    #[test]
    fn a_dropped_download_continues_where_it_stopped() {
        let dir = tempdir("resume");
        let dest = dir.join("x.osm.pbf");
        let (url, server) = serve(vec![
            // Cut off after 10 bytes.
            |_| response("200 OK", "v1", BODY.len(), &BODY[..10]),
            |head| {
                assert!(head.contains("range: bytes=10-"), "{head}");
                assert!(head.contains("if-range: \"v1\""), "{head}");
                response("206 Partial Content", "v1", BODY.len() - 10, &BODY[10..])
            },
        ]);
        let path = get(&url, &dest).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), BODY);
        assert_eq!(server.join().unwrap().len(), 2);
        assert!(!dest.with_extension("part-tag").exists());
    }

    #[test]
    fn a_changed_file_starts_over() {
        let dir = tempdir("changed");
        let dest = dir.join("x.osm.pbf");
        // Left over from an earlier attempt at an older version.
        std::fs::write(dest.with_extension("part"), b"OLD OLD").unwrap();
        std::fs::write(dest.with_extension("part-tag"), "\"v0\"").unwrap();
        let (url, server) = serve(vec![|head| {
            assert!(head.contains("range: bytes=7-"), "{head}");
            // The server ignores the range: If-Range did not match.
            response("200 OK", "v1", BODY.len(), BODY)
        }]);
        let path = get(&url, &dest).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), BODY);
        server.join().unwrap();
    }

    #[test]
    fn a_part_file_without_a_tag_is_not_trusted() {
        let dir = tempdir("untagged");
        let dest = dir.join("x.osm.pbf");
        std::fs::write(dest.with_extension("part"), b"0123").unwrap();
        let (url, server) = serve(vec![|head| {
            assert!(!head.contains("range:"), "{head}");
            response("200 OK", "v1", BODY.len(), BODY)
        }]);
        assert_eq!(std::fs::read(get(&url, &dest).unwrap()).unwrap(), BODY);
        server.join().unwrap();
    }

    fn tempdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("artmapper-test-download-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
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
