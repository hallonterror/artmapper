//! Place search with Nominatim, plus parsing of typed-in coordinates.
//!
//! Nominatim's usage policy: at most one request per second, an identifying
//! User-Agent, and no search-as-you-type. Searches run on a background thread
//! and are only started when the user submits the query.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

const NOMINATIM_URL: &str = "https://nominatim.openstreetmap.org/search";
const MIN_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Suggested zoom level for showing the whole place.
    pub zoom: f64,
}

/// Parses "lat, lon" or "lat lon" in decimal degrees.
pub fn parse_coordinates(input: &str) -> Option<(f64, f64)> {
    let mut parts = input
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty());
    let lat: f64 = parts.next()?.parse().ok()?;
    let lon: f64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon)
    {
        return None;
    }
    Some((lat, lon))
}

/// Zoom level at which a bounding box of the given size roughly fills the view.
fn zoom_for_span(lat_span: f64, lon_span: f64) -> f64 {
    let span = lat_span.max(lon_span).max(1e-4);
    (360.0 / span).log2().clamp(3.0, 17.0)
}

#[derive(Deserialize)]
struct NominatimResult {
    display_name: String,
    lat: String,
    lon: String,
    /// [south, north, west, east]
    boundingbox: [String; 4],
}

impl NominatimResult {
    fn into_place(self) -> Option<Place> {
        let [s, n, w, e] = self.boundingbox.map(|v| v.parse::<f64>().ok());
        let zoom = match (s, n, w, e) {
            (Some(s), Some(n), Some(w), Some(e)) => zoom_for_span(n - s, e - w),
            _ => 12.0,
        };
        Some(Place {
            name: self.display_name,
            lat: self.lat.parse().ok()?,
            lon: self.lon.parse().ok()?,
            zoom,
        })
    }
}

pub type SearchResult = Result<Vec<Place>, String>;

pub struct Geocoder {
    user_agent: &'static str,
    last_request: Arc<Mutex<Option<Instant>>>,
    tx: Sender<SearchResult>,
    rx: Receiver<SearchResult>,
    pending: usize,
}

impl Geocoder {
    pub fn new(user_agent: &'static str) -> Self {
        let (tx, rx) = channel();
        Self {
            user_agent,
            last_request: Arc::default(),
            tx,
            rx,
            pending: 0,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.pending > 0
    }

    /// Starts a search in the background. `ctx` is repainted when it finishes.
    pub fn search(&mut self, query: String, ctx: eframe::egui::Context) {
        self.pending += 1;
        let tx = self.tx.clone();
        let last_request = Arc::clone(&self.last_request);
        let user_agent = self.user_agent;
        std::thread::spawn(move || {
            // Hold the lock for the whole request so searches go out one at a time.
            let mut last = last_request.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(wait) = last.and_then(|t| MIN_INTERVAL.checked_sub(t.elapsed())) {
                std::thread::sleep(wait);
            }
            let result = fetch(&query, user_agent);
            *last = Some(Instant::now());
            drop(last);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    /// Returns a finished search, if any.
    pub fn poll(&mut self) -> Option<SearchResult> {
        let result = self.rx.try_recv().ok()?;
        self.pending = self.pending.saturating_sub(1);
        Some(result)
    }
}

fn fetch(query: &str, user_agent: &str) -> SearchResult {
    let results: Vec<NominatimResult> = ureq::get(NOMINATIM_URL)
        .header("User-Agent", user_agent)
        .query("q", query)
        .query("format", "jsonv2")
        .query("limit", "8")
        .call()
        .map_err(|e| format!("Search failed: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Unexpected search response: {e}"))?;
    Ok(results
        .into_iter()
        .filter_map(NominatimResult::into_place)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_comma_separated_coordinates() {
        assert_eq!(parse_coordinates("44.98, -93.27"), Some((44.98, -93.27)));
    }

    #[test]
    fn parses_space_separated_coordinates() {
        assert_eq!(parse_coordinates(" 59.33   18.07 "), Some((59.33, 18.07)));
    }

    #[test]
    fn rejects_place_names_and_out_of_range_values() {
        assert_eq!(parse_coordinates("Minneapolis"), None);
        assert_eq!(parse_coordinates("95, 10"), None);
        assert_eq!(parse_coordinates("10, 190"), None);
        assert_eq!(parse_coordinates("1, 2, 3"), None);
    }

    #[test]
    fn city_sized_box_gives_city_zoom() {
        let zoom = zoom_for_span(0.2, 0.3);
        assert!((10.0..12.0).contains(&zoom), "{zoom}");
    }

    #[test]
    fn parses_nominatim_response() {
        let json = r#"[{"display_name":"Minneapolis, Hennepin County, Minnesota, United States",
            "lat":"44.9772995","lon":"-93.2654692",
            "boundingbox":["44.8901","45.0512","-93.3292","-93.1940"]}]"#;
        let results: Vec<NominatimResult> = serde_json::from_str(json).unwrap();
        let place = results.into_iter().next().unwrap().into_place().unwrap();
        assert!(place.name.starts_with("Minneapolis"));
        assert!((place.lat - 44.9773).abs() < 1e-3);
        assert!((10.0..13.0).contains(&place.zoom));
    }
}
