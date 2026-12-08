//! Place search and reverse lookup with Nominatim, plus parsing of typed-in
//! coordinates.
//!
//! Nominatim's usage policy: at most one request per second, an identifying
//! User-Agent, and no search-as-you-type. Searches run on a background thread
//! and are only started when the user submits the query. Reverse lookups
//! (which city is the poster in?) are only made once the map has stopped
//! moving and has moved far since the last one.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Deserialize;

const NOMINATIM_URL: &str = "https://nominatim.openstreetmap.org/search";
const REVERSE_URL: &str = "https://nominatim.openstreetmap.org/reverse";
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

/// Where a point is, for the caption.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Locality {
    /// The city, town or village.
    pub city: Option<String>,
    /// The state in the US, else the country.
    pub region: Option<String>,
}

#[derive(Deserialize)]
struct ReverseResult {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    address: Address,
}

#[derive(Deserialize, Default)]
struct Address {
    city: Option<String>,
    town: Option<String>,
    village: Option<String>,
    municipality: Option<String>,
    hamlet: Option<String>,
    state: Option<String>,
    country: Option<String>,
    country_code: Option<String>,
}

impl ReverseResult {
    fn into_locality(self) -> Locality {
        let a = self.address;
        let city = [a.city, a.town, a.village, a.municipality, a.hamlet]
            .into_iter()
            .flatten()
            .next()
            .or(self.name)
            .filter(|n| !n.trim().is_empty());
        let region = if a.country_code.as_deref() == Some("us") {
            a.state.or(a.country)
        } else {
            a.country
        };
        Locality { city, region }
    }
}

pub struct Geocoder {
    user_agent: &'static str,
    last_request: Arc<Mutex<Option<Instant>>>,
    tx: Sender<SearchResult>,
    rx: Receiver<SearchResult>,
    pending: usize,
    reverse_tx: Sender<Result<Locality, String>>,
    reverse_rx: Receiver<Result<Locality, String>>,
    reverse_pending: bool,
}

impl Geocoder {
    pub fn new(user_agent: &'static str) -> Self {
        let (tx, rx) = channel();
        let (reverse_tx, reverse_rx) = channel();
        Self {
            user_agent,
            last_request: Arc::default(),
            tx,
            rx,
            pending: 0,
            reverse_tx,
            reverse_rx,
            reverse_pending: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.pending > 0
    }

    /// Starts a search in the background. `ctx` is repainted when it finishes.
    pub fn search(&mut self, query: String, ctx: eframe::egui::Context) {
        self.pending += 1;
        let tx = self.tx.clone();
        let user_agent = self.user_agent;
        self.spawn(ctx, move || {
            let _ = tx.send(fetch(&query, user_agent));
        });
    }

    /// Whether a reverse lookup is under way.
    pub fn is_looking_up(&self) -> bool {
        self.reverse_pending
    }

    /// Starts looking up the city and region at a point.
    pub fn reverse(&mut self, lat: f64, lon: f64, ctx: eframe::egui::Context) {
        self.reverse_pending = true;
        let tx = self.reverse_tx.clone();
        let user_agent = self.user_agent;
        self.spawn(ctx, move || {
            let _ = tx.send(fetch_reverse(lat, lon, user_agent));
        });
    }

    /// Returns a finished reverse lookup, if any.
    pub fn poll_reverse(&mut self) -> Option<Result<Locality, String>> {
        let result = self.reverse_rx.try_recv().ok()?;
        self.reverse_pending = false;
        Some(result)
    }

    /// Runs a request on a background thread, at most one per second.
    fn spawn(&self, ctx: eframe::egui::Context, request: impl FnOnce() + Send + 'static) {
        let last_request = Arc::clone(&self.last_request);
        std::thread::spawn(move || {
            // Hold the lock for the whole request so requests go out one at a time.
            let mut last = last_request.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(wait) = last.and_then(|t| MIN_INTERVAL.checked_sub(t.elapsed())) {
                std::thread::sleep(wait);
            }
            request();
            *last = Some(Instant::now());
            drop(last);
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

/// Names come in English, so the detail line reads "SWEDEN" rather than
/// "SVERIGE" and matches the US state names.
fn fetch_reverse(lat: f64, lon: f64, user_agent: &str) -> Result<Locality, String> {
    let result: ReverseResult = ureq::get(REVERSE_URL)
        .header("User-Agent", user_agent)
        .query("lat", format!("{lat:.5}"))
        .query("lon", format!("{lon:.5}"))
        .query("format", "jsonv2")
        .query("zoom", "10")
        .query("accept-language", "en")
        .call()
        .map_err(|e| format!("Place lookup failed: {e}"))?
        .body_mut()
        .read_json()
        .map_err(|e| format!("Unexpected place lookup response: {e}"))?;
    Ok(result.into_locality())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locality(json: &str) -> Locality {
        serde_json::from_str::<ReverseResult>(json)
            .unwrap()
            .into_locality()
    }

    /// One real request: `cargo test -- --ignored looks_up_minneapolis`.
    #[test]
    #[ignore = "needs the network"]
    fn looks_up_minneapolis() {
        let place = fetch_reverse(44.9778, -93.2650, crate::app::USER_AGENT).unwrap();
        assert_eq!(place.city.as_deref(), Some("Minneapolis"));
        assert_eq!(place.region.as_deref(), Some("Minnesota"));
    }

    #[test]
    fn reverse_lookup_gives_city_and_state_or_country() {
        let us = locality(
            r#"{"name":"Minneapolis","address":{"city":"Minneapolis",
            "county":"Hennepin County","state":"Minnesota",
            "country":"United States","country_code":"us"}}"#,
        );
        assert_eq!(us.city.as_deref(), Some("Minneapolis"));
        assert_eq!(us.region.as_deref(), Some("Minnesota"));
        let se = locality(
            r#"{"name":"Stockholm","address":{"municipality":"Stockholm Municipality",
            "city":"Stockholm","state":"Stockholm County","country":"Sweden",
            "country_code":"se"}}"#,
        );
        assert_eq!(se.city.as_deref(), Some("Stockholm"));
        assert_eq!(se.region.as_deref(), Some("Sweden"));
        let town = locality(
            r#"{"address":{"town":"Stillwater","state":"Minnesota","country_code":"us"}}"#,
        );
        assert_eq!(town.city.as_deref(), Some("Stillwater"));
        let sea = locality(r#"{"error":"Unable to geocode"}"#);
        assert_eq!(sea, Locality::default());
    }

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
