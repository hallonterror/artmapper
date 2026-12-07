//! The poster canvas: a paper size in millimetres placed on the map.
//!
//! Geometry is done in Web Mercator, the projection the map view uses, so the
//! frame drawn on screen is exactly the area that will be printed. The scale is
//! true at the canvas center.

use serde::{Deserialize, Serialize};

use crate::geom::{Bounds, Pt};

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

/// Share of the height inside the border used by the caption.
pub const CAPTION_FRACTION: f64 = 0.15;
/// Default white margin around the border, as a share of the short side.
const MARGIN_FRACTION: f64 = 0.04;

/// Lines drawn around the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BorderStyle {
    /// No lines; the margin alone frames the map.
    #[default]
    None,
    Single,
    Double,
    /// A heavy outer line and a thin inner one, as on the Stockholm poster.
    ThickThin,
}

impl BorderStyle {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::None, "None"),
        (Self::Single, "Single line"),
        (Self::Double, "Double line"),
        (Self::ThickThin, "Thick and thin"),
    ];

    /// Line widths from the outside in, and the gap between them, in mm on
    /// a 50 × 70 cm poster.
    fn lines(self) -> (&'static [f64], f64) {
        match self {
            Self::None => (&[], 0.0),
            Self::Single => (&[0.35], 0.0),
            Self::Double => (&[0.35, 0.35], 1.2),
            Self::ThickThin => (&[0.9, 0.25], 1.2),
        }
    }
}

/// A border line: the rectangle along the middle of the line, and its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderLine {
    pub rect: Bounds,
    pub width_mm: f64,
}

/// Where everything sits on the paper, in mm from the top left.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Inside the margin: the outer edge of the border.
    pub content: Bounds,
    pub lines: Vec<BorderLine>,
    pub map: Bounds,
    /// The area for the caption text.
    pub caption: Bounds,
}

/// Where the caption goes on the poster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CaptionPlacement {
    /// On top of the map near the bottom, with the map fading out behind it.
    #[default]
    OnMap,
    /// In its own band under the map.
    Below,
    /// In its own band above the map.
    Above,
}

impl CaptionPlacement {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::OnMap, "On map"),
        (Self::Below, "Below"),
        (Self::Above, "Above"),
    ];
}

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
    #[serde(default)]
    pub caption: CaptionPlacement,
    #[serde(default)]
    pub border: BorderStyle,
    /// White space between the paper edge and the border.
    #[serde(default)]
    pub margin_mm: f64,
}

impl PosterCanvas {
    pub fn new(center_lat: f64, center_lon: f64) -> Self {
        Self {
            width_mm: 500.0,
            height_mm: 700.0,
            center_lat,
            center_lon,
            meters_per_mm: 40.0,
            caption: CaptionPlacement::default(),
            border: BorderStyle::ThickThin,
            margin_mm: 500.0 * MARGIN_FRACTION,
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

    /// Height of the paper left for the map, in millimetres.
    /// Scales border lines with the paper so they look the same on any size.
    pub fn line_scale(&self) -> f64 {
        (self.width_mm.min(self.height_mm) / 500.0).clamp(0.5, 2.0)
    }

    pub fn layout(&self) -> Layout {
        let m = self
            .margin_mm
            .clamp(0.0, self.width_mm.min(self.height_mm) / 4.0);
        let content = Bounds::new(m, m, self.width_mm - m, self.height_mm - m);

        let (widths, gap) = self.border.lines();
        let k = self.line_scale();
        let mut lines = Vec::new();
        let mut inset = 0.0;
        for (i, w) in widths.iter().enumerate() {
            if i > 0 {
                inset += gap * k;
            }
            let w = w * k;
            lines.push(BorderLine {
                rect: shrink(&content, inset + w / 2.0),
                width_mm: w,
            });
            inset += w;
        }
        let inner = shrink(&content, inset);

        let band = (inner.max.y - inner.min.y) * CAPTION_FRACTION;
        let top = Bounds::new(inner.min.x, inner.min.y, inner.max.x, inner.min.y + band);
        let bottom = Bounds::new(inner.min.x, inner.max.y - band, inner.max.x, inner.max.y);
        let (map, caption) = match self.caption {
            CaptionPlacement::Above => (
                Bounds::new(inner.min.x, top.max.y, inner.max.x, inner.max.y),
                top,
            ),
            CaptionPlacement::Below => (
                Bounds::new(inner.min.x, inner.min.y, inner.max.x, bottom.min.y),
                bottom,
            ),
            CaptionPlacement::OnMap => (inner, bottom),
        };
        Layout {
            content,
            lines,
            map,
            caption,
        }
    }

    pub fn map_rect_mm(&self) -> Bounds {
        self.layout().map
    }

    pub fn project_mm(&self, lat: f64, lon: f64) -> Pt {
        let c = self.center_mercator();
        let m = Mercator::from_lat_lon(lat, lon);
        let mm_per_mercator_m = 1.0 / (self.mercator_stretch() * self.meters_per_mm);
        Pt::new(
            self.width_mm / 2.0 + (m.x - c.x) * mm_per_mercator_m,
            self.height_mm / 2.0 - (m.y - c.y) * mm_per_mercator_m,
        )
    }

    /// Ground size covered by the whole paper, in metres (width, height).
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
}

fn shrink(b: &Bounds, by: f64) -> Bounds {
    Bounds::new(b.min.x + by, b.min.y + by, b.max.x - by, b.max.y - by)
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
    fn projects_center_and_corners_onto_paper() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let center = canvas.project_mm(45.0, -93.0);
        assert!(close(center.x, 250.0, 1e-9) && close(center.y, 350.0, 1e-9));
        let b = canvas.bounds();
        let top_left = canvas.project_mm(b.north, b.west);
        let bottom_right = canvas.project_mm(b.south, b.east);
        assert!(close(top_left.x, 0.0, 1e-6) && close(top_left.y, 0.0, 1e-6));
        assert!(close(bottom_right.x, 500.0, 1e-6) && close(bottom_right.y, 700.0, 1e-6));
    }

    fn full_bleed() -> PosterCanvas {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        canvas.caption = CaptionPlacement::Below;
        canvas.border = BorderStyle::None;
        canvas.margin_mm = 0.0;
        canvas
    }

    #[test]
    fn map_rect_leaves_room_for_the_caption() {
        let mut canvas = full_bleed();
        assert_eq!(canvas.map_rect_mm().max.y, 595.0);
        canvas.caption = CaptionPlacement::Above;
        assert_eq!(canvas.map_rect_mm().min.y, 105.0);
        canvas.caption = CaptionPlacement::OnMap;
        assert_eq!(canvas.map_rect_mm().max.y, 700.0);
        assert_eq!(canvas.layout().caption.min.y, 595.0);
    }

    #[test]
    fn border_and_margin_frame_the_map() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        canvas.caption = CaptionPlacement::Below;
        let layout = canvas.layout();
        assert_eq!(layout.content.min.x, 20.0);
        // Thick and thin: 0.9 + 1.2 + 0.25 mm inside the margin.
        assert!(close(layout.map.min.x, 22.35, 1e-9));
        assert_eq!(layout.lines.len(), 2);
        assert!(close(layout.lines[0].rect.min.x, 20.45, 1e-9));
        assert!(close(layout.lines[1].rect.min.x, 22.225, 1e-9));
        // The caption sits inside the border, under the map.
        assert_eq!(
            layout.caption.max.y,
            layout.map.max.y + (layout.caption.max.y - layout.caption.min.y)
        );
    }

    #[test]
    fn set_paper_keeps_orientation() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        canvas.rotate_paper();
        canvas.set_paper(300.0, 400.0);
        assert_eq!((canvas.width_mm, canvas.height_mm), (400.0, 300.0));
        assert_eq!(canvas.preset_index(), Some(0));
    }
}
