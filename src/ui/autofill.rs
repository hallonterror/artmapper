//! Fills in the caption from where the poster is: the city as the title,
//! the centre's coordinates as the subtitle and the state (in the US) or
//! country as the detail line.
//!
//! Lines follow the map only once it has stopped moving, so the caption
//! does not flicker while panning, and the city is looked up only after the
//! poster has moved a fair way, to stay well within Nominatim's usage policy.

use std::time::{Duration, Instant};

use eframe::egui;

use crate::canvas::PosterCanvas;
use crate::finish::Caption;
use crate::geocode::{Geocoder, Locality};
use crate::ui::finish::coordinates;

/// How long the map must stay still before the caption follows it.
const SETTLE: Duration = Duration::from_millis(800);
/// How far the centre must move, as a share of the poster's ground width,
/// before the city is looked up again.
const LOOKUP_DISTANCE: f64 = 0.3;

#[derive(Default)]
pub struct AutoFill {
    last_center: Option<(f64, f64)>,
    still_since: Option<Instant>,
    /// The centre once the map stopped moving.
    settled: Option<(f64, f64)>,
    /// Where the last lookup was made.
    looked_up: Option<(f64, f64)>,
    locality: Option<Locality>,
    /// A place chosen by search, whose name stays the title near it.
    anchor: Option<(f64, f64)>,
}

impl AutoFill {
    /// Call once per frame.
    pub fn update(
        &mut self,
        canvas: &PosterCanvas,
        caption: &mut Caption,
        geocoder: &mut Geocoder,
        ctx: &egui::Context,
    ) {
        // A failed lookup leaves the lines as they are; the next one is made
        // after the next long move.
        if let Some(Ok(locality)) = geocoder.poll_reverse() {
            self.locality = Some(locality);
        }

        let center = (canvas.center_lat, canvas.center_lon);
        let now = Instant::now();
        if self.last_center != Some(center) {
            self.last_center = Some(center);
            self.still_since = Some(now);
        }
        if self.settled != Some(center) {
            match self.still_since {
                Some(since) if now - since >= SETTLE => self.settled = Some(center),
                Some(since) => ctx.request_repaint_after(SETTLE - (now - since)),
                None => {}
            }
        }

        let width_m = canvas.width_mm * canvas.meters_per_mm;
        if let Some(anchor) = self.anchor
            && distance_m(anchor, center) > width_m
        {
            self.anchor = None;
        }
        let Some(settled) = self.settled else {
            return;
        };
        let wants_place = caption.auto.title || caption.auto.detail;
        let moved = self
            .looked_up
            .is_none_or(|at| distance_m(at, settled) > LOOKUP_DISTANCE * width_m);
        if wants_place && moved && !geocoder.is_looking_up() {
            self.looked_up = Some(settled);
            geocoder.reverse(settled.0, settled.1, ctx.clone());
        }
        self.apply(settled, caption);
    }

    /// Uses a place chosen by search as the title, if the title is automatic.
    pub fn place_chosen(&mut self, title: String, lat: f64, lon: f64, caption: &mut Caption) {
        if caption.auto.title || caption.title.trim().is_empty() {
            caption.title = title;
            caption.auto.title = true;
            self.anchor = Some((lat, lon));
        }
    }

    fn apply(&self, center: (f64, f64), caption: &mut Caption) {
        let set = |on: bool, field: &mut String, value: Option<String>| {
            if let Some(value) = value.filter(|_| on)
                && *field != value
            {
                *field = value;
            }
        };
        set(
            caption.auto.subtitle,
            &mut caption.subtitle,
            Some(coordinates(center.0, center.1)),
        );
        let place = self.locality.clone().unwrap_or_default();
        set(
            caption.auto.title && self.anchor.is_none(),
            &mut caption.title,
            place.city.map(|c| c.to_uppercase()),
        );
        set(
            caption.auto.detail,
            &mut caption.detail,
            place.region.map(|r| r.to_uppercase()),
        );
    }
}

/// Distance in metres, flat-earth: fine for the few kilometres compared here.
fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    const M_PER_DEG: f64 = 111_320.0;
    let dy = (a.0 - b.0) * M_PER_DEG;
    let dx = (a.1 - b.1) * M_PER_DEG * ((a.0 + b.0) / 2.0).to_radians().cos();
    dx.hypot(dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(auto: &mut AutoFill, caption: &mut Caption) {
        auto.locality = Some(Locality {
            city: Some("Minneapolis".into()),
            region: Some("Minnesota".into()),
        });
        auto.apply((44.9778, -93.265), caption);
    }

    #[test]
    fn fills_the_automatic_lines() {
        let mut auto = AutoFill::default();
        let mut caption = Caption::default();
        filled(&mut auto, &mut caption);
        assert_eq!(caption.title, "MINNEAPOLIS");
        assert_eq!(caption.subtitle, "44.9778° N · 93.2650° W");
        assert_eq!(caption.detail, "MINNESOTA");
    }

    #[test]
    fn leaves_typed_lines_alone() {
        let mut auto = AutoFill::default();
        let mut caption = Caption {
            title: "TWIN CITIES".into(),
            ..Caption::default()
        };
        caption.auto.title = false;
        filled(&mut auto, &mut caption);
        assert_eq!(caption.title, "TWIN CITIES");
        assert_eq!(caption.detail, "MINNESOTA");
    }

    #[test]
    fn a_searched_place_keeps_its_name_nearby() {
        let mut auto = AutoFill::default();
        let mut caption = Caption::default();
        auto.place_chosen("LAKE HARRIET".into(), 44.92, -93.30, &mut caption);
        filled(&mut auto, &mut caption);
        assert_eq!(caption.title, "LAKE HARRIET");
    }

    #[test]
    fn measures_distance() {
        let d = distance_m((45.0, -93.0), (45.0, -92.0));
        assert!((d - 78_700.0).abs() < 500.0, "{d}");
    }
}
