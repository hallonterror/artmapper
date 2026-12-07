//! The poster canvas: a paper size in millimetres placed on the map.
//!
//! Geometry is done in Web Mercator, the projection the map view uses, so the
//! frame drawn on screen is exactly the area that will be printed. The scale is
//! true at the canvas center.

use serde::{Deserialize, Serialize};

const EARTH_RADIUS_M: f64 = 6_378_137.0;
const MAX_LAT: f64 = 85.051_128_78;

/// Common poster and paper sizes, portrait (width ≤ height), in millimetres.
pub const PAPER_PRESETS: &[(&str, f64, f64)] = &[
    ("30 × 40 cm", 300.0, 400.0),
    ("40 × 50 cm", 400.0, 500.0),
    ("50 × 70 cm", 500.0, 700.0),
    ("70 × 100 cm", 700.0, 1000.0),
    ("50 × 50 cm", 500.0, 500.0),
    ("A4", 210.0, 297.0),
    ("A3", 297.0, 420.0),
    ("A2", 420.0, 594.0),
    ("A1", 594.0, 841.0),
];

/// Web Mercator coordinates in metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mercator {
    pub x: f64,
    pub y: f64,
}

impl Mercator {
    pub fn from_lat_lon(lat: f64, lon: f64) -> Self {
        let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
        Self {
            x: EARTH_RADIUS_M * lon.to_radians(),
            y: EARTH_RADIUS_M * (std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln(),
        }
    }

    /// Returns (lat, lon) in degrees.
    pub fn to_lat_lon(self) -> (f64, f64) {
        let lon = (self.x / EARTH_RADIUS_M).to_degrees();
        let lat = (2.0 * (self.y / EARTH_RADIUS_M).exp().atan() - std::f64::consts::FRAC_PI_2)
            .to_degrees();
        (lat, lon)
    }
}

/// A latitude/longitude bounding box in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeoBounds {
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PosterCanvas {
    /// Paper width in millimetres.
    pub width_mm: f64,
    /// Paper height in millimetres.
    pub height_mm: f64,
    pub center_lat: f64,
    pub center_lon: f64,
    /// Ground metres per millimetre of paper, measured at the canvas center.
    pub meters_per_mm: f64,
}

impl PosterCanvas {
    pub fn new(center_lat: f64, center_lon: f64) -> Self {
        Self {
            width_mm: 500.0,
            height_mm: 700.0,
            center_lat,
            center_lon,
            meters_per_mm: 40.0,
        }
    }

    pub fn is_landscape(&self) -> bool {
        self.width_mm > self.height_mm
    }

    /// Swaps width and height.
    pub fn rotate_paper(&mut self) {
        std::mem::swap(&mut self.width_mm, &mut self.height_mm);
    }

    /// Sets a portrait size, keeping the current orientation.
    pub fn set_paper(&mut self, short_mm: f64, long_mm: f64) {
        let landscape = self.is_landscape();
        (self.width_mm, self.height_mm) = if landscape {
            (long_mm, short_mm)
        } else {
            (short_mm, long_mm)
        };
    }

    /// Index into [`PAPER_PRESETS`] matching the current size, if any.
    pub fn preset_index(&self) -> Option<usize> {
        let (short, long) = (
            self.width_mm.min(self.height_mm),
            self.width_mm.max(self.height_mm),
        );
        PAPER_PRESETS
            .iter()
            .position(|&(_, w, h)| (w - short).abs() < 0.5 && (h - long).abs() < 0.5)
    }

    /// Ground size covered by the poster, in metres (width, height).
    pub fn ground_size_m(&self) -> (f64, f64) {
        (
            self.width_mm * self.meters_per_mm,
            self.height_mm * self.meters_per_mm,
        )
    }

    /// The map scale as a ratio denominator, e.g. 40 000 for 1:40 000.
    pub fn scale_denominator(&self) -> f64 {
        self.meters_per_mm * 1000.0
    }

    pub fn center_mercator(&self) -> Mercator {
        Mercator::from_lat_lon(self.center_lat, self.center_lon)
    }

    /// Mercator metres per ground metre at the canvas center.
    fn mercator_stretch(&self) -> f64 {
        1.0 / self.center_lat.to_radians().cos()
    }

    /// Half the canvas extent in Mercator metres (x, y).
    pub fn half_extent_mercator(&self) -> (f64, f64) {
        let (w, h) = self.ground_size_m();
        let k = self.mercator_stretch();
        (w * k / 2.0, h * k / 2.0)
    }

    /// Corners in Mercator metres: (min, max).
    pub fn mercator_rect(&self) -> (Mercator, Mercator) {
        let c = self.center_mercator();
        let (hx, hy) = self.half_extent_mercator();
        (
            Mercator {
                x: c.x - hx,
                y: c.y - hy,
            },
            Mercator {
                x: c.x + hx,
                y: c.y + hy,
            },
        )
    }

    pub fn bounds(&self) -> GeoBounds {
        let (min, max) = self.mercator_rect();
        let (south, west) = min.to_lat_lon();
        let (north, east) = max.to_lat_lon();
        GeoBounds {
            south,
            west,
            north,
            east,
        }
    }

    /// Moves the center by an offset in Mercator metres.
    pub fn move_by_mercator(&mut self, dx: f64, dy: f64) {
        let c = self.center_mercator();
        let (lat, lon) = Mercator {
            x: c.x + dx,
            y: c.y + dy,
        }
        .to_lat_lon();
        self.center_lat = lat;
        self.center_lon = lon;
    }

    /// Picks the scale so the canvas fills `fraction` of a view whose extent
    /// is given in Mercator metres, keeping the paper size and center.
    pub fn fit_to_view(&mut self, view_width_merc: f64, view_height_merc: f64, fraction: f64) {
        let k = self.mercator_stretch();
        let by_width = view_width_merc / k / self.width_mm;
        let by_height = view_height_merc / k / self.height_mm;
        self.meters_per_mm = by_width.min(by_height) * fraction;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn mercator_round_trips() {
        let (lat, lon) = Mercator::from_lat_lon(44.9778, -93.265).to_lat_lon();
        assert!(close(lat, 44.9778, 1e-9) && close(lon, -93.265, 1e-9));
    }

    #[test]
    fn mercator_origin_is_zero() {
        let m = Mercator::from_lat_lon(0.0, 0.0);
        assert!(close(m.x, 0.0, 1e-6) && close(m.y, 0.0, 1e-6));
    }

    #[test]
    fn ground_size_follows_paper_and_scale() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let (w, h) = canvas.ground_size_m();
        assert!(close(w, 20_000.0, 1e-6) && close(h, 28_000.0, 1e-6));
        assert!(close(canvas.scale_denominator(), 40_000.0, 1e-6));
    }

    #[test]
    fn bounds_cover_the_true_ground_distance() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let b = canvas.bounds();
        // 28 km north-south is about 0.252° of latitude.
        assert!(close(b.north - b.south, 28_000.0 / 111_132.0, 0.002));
        // 20 km east-west at 45° is about 0.254° of longitude.
        let lon_span = 20_000.0 / (111_320.0 * 45f64.to_radians().cos());
        assert!(close(b.east - b.west, lon_span, 0.002));
        assert!(b.south < 45.0 && b.north > 45.0);
    }

    #[test]
    fn set_paper_keeps_orientation() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        canvas.rotate_paper();
        canvas.set_paper(300.0, 400.0);
        assert_eq!((canvas.width_mm, canvas.height_mm), (400.0, 300.0));
        assert_eq!(canvas.preset_index(), Some(0));
    }

    #[test]
    fn fit_to_view_fills_the_limiting_side() {
        let mut canvas = PosterCanvas::new(0.0, 0.0);
        canvas.fit_to_view(10_000.0, 10_000.0, 1.0);
        // Portrait 500 × 700: height limits, 10 km / 700 mm.
        assert!(close(canvas.meters_per_mm, 10_000.0 / 700.0, 1e-9));
    }

    #[test]
    fn move_by_mercator_shifts_center() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        let before = canvas.center_mercator();
        canvas.move_by_mercator(1000.0, -500.0);
        let after = canvas.center_mercator();
        assert!(close(after.x - before.x, 1000.0, 1e-6));
        assert!(close(after.y - before.y, -500.0, 1e-6));
    }
}
