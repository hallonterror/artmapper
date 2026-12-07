//! Turns caption text into outlines, so it prints identically in every
//! export format without embedding fonts.
//!
//! Any installed font can be used. Ubuntu Light (bundled with egui) is the
//! fallback, so the app works the same on a machine without the preferred
//! fonts.

use std::sync::OnceLock;

use fontdb::{Database, Family, Query, Stretch, Style, Weight};
use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::finish::Seg;
use crate::geom::Pt;

/// Geometric sans-serifs in the spirit of the reference poster, best first.
const PREFERRED: [&str; 5] = [
    "Futura",
    "Avenir Next",
    "Century Gothic",
    "Gill Sans",
    FALLBACK,
];
const FALLBACK: &str = "Ubuntu";

pub struct Fonts {
    db: Database,
    families: Vec<String>,
}

static FONTS: OnceLock<Fonts> = OnceLock::new();

/// The installed fonts, loaded on first use (a fraction of a second).
pub fn fonts() -> &'static Fonts {
    FONTS.get_or_init(Fonts::load)
}

/// Loads the font list in the background so the first use does not stall.
pub fn preload() {
    std::thread::spawn(fonts);
}

/// Text outlines, with the pen starting at x = 0 on the baseline (y = 0) and
/// y pointing down, in mm.
#[derive(Debug, Clone, Default)]
pub struct TextShape {
    pub path: Vec<Seg>,
    pub width: f64,
}

impl TextShape {
    pub fn translated(&self, dx: f64, dy: f64) -> Vec<Seg> {
        self.path.iter().map(|s| s.translated(dx, dy)).collect()
    }
}

impl Fonts {
    fn load() -> Self {
        let mut db = Database::new();
        db.load_system_fonts();
        db.load_font_data(epaint_default_fonts::UBUNTU_LIGHT.to_vec());
        let mut families: Vec<String> = db
            .faces()
            .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
            .filter(|name| !name.starts_with('.'))
            .collect();
        families.sort_by_key(|f| f.to_lowercase());
        families.dedup();
        Self { db, families }
    }

    /// Font family names, sorted.
    pub fn families(&self) -> &[String] {
        &self.families
    }

    /// The best installed family from [`PREFERRED`].
    pub fn default_family(&self) -> &str {
        PREFERRED
            .into_iter()
            .find(|p| self.families.iter().any(|f| f == p))
            .unwrap_or(FALLBACK)
    }

    /// Lays out one line of text. `cap_height` is the height of capital
    /// letters in mm; `tracking` is extra space between letters in em.
    pub fn shape(
        &self,
        family: &str,
        weight: u16,
        text: &str,
        cap_height: f64,
        tracking: f64,
    ) -> TextShape {
        let query = |family: &str| {
            self.db.query(&Query {
                families: &[Family::Name(family)],
                weight: Weight(weight),
                stretch: Stretch::Normal,
                style: Style::Normal,
            })
        };
        let Some(id) = query(family).or_else(|| query(FALLBACK)) else {
            return TextShape::default();
        };
        self.db
            .with_face_data(id, |data, index| {
                let face = Face::parse(data, index).ok()?;
                Some(shape_with(&face, text, cap_height, tracking))
            })
            .flatten()
            .unwrap_or_default()
    }
}

fn shape_with(face: &Face, text: &str, cap_height: f64, tracking: f64) -> TextShape {
    let units_per_em = f64::from(face.units_per_em());
    let cap_units = face
        .capital_height()
        .filter(|h| *h > 0)
        .map_or(units_per_em * 0.7, f64::from);
    let scale = cap_height / cap_units;
    let em = units_per_em * scale;

    let mut builder = PathBuilder {
        segs: Vec::new(),
        scale,
        x: 0.0,
    };
    let mut pen = 0.0;
    let mut previous: Option<GlyphId> = None;
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let Some(glyph) = face.glyph_index(*c) else {
            continue;
        };
        if let Some(prev) = previous {
            pen += kerning(face, prev, glyph) * scale;
        }
        builder.x = pen;
        face.outline_glyph(glyph, &mut builder);
        pen += f64::from(face.glyph_hor_advance(glyph).unwrap_or(0)) * scale;
        if i + 1 < chars.len() {
            pen += tracking * em;
        }
        previous = Some(glyph);
    }
    TextShape {
        path: builder.segs,
        width: pen,
    }
}

fn kerning(face: &Face, left: GlyphId, right: GlyphId) -> f64 {
    face.tables()
        .kern
        .iter()
        .flat_map(|kern| kern.subtables)
        .filter(|t| t.horizontal && !t.variable)
        .find_map(|t| t.glyphs_kerning(left, right))
        .map_or(0.0, f64::from)
}

struct PathBuilder {
    segs: Vec<Seg>,
    scale: f64,
    x: f64,
}

impl PathBuilder {
    fn pt(&self, x: f32, y: f32) -> Pt {
        Pt::new(
            self.x + f64::from(x) * self.scale,
            -f64::from(y) * self.scale,
        )
    }
}

impl OutlineBuilder for PathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Move(self.pt(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.segs.push(Seg::Line(self.pt(x, y)));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.segs.push(Seg::Quad(self.pt(x1, y1), self.pt(x, y)));
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.segs
            .push(Seg::Cubic(self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y)));
    }
    fn close(&mut self) {
        self.segs.push(Seg::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_text_at_the_requested_cap_height() {
        let fonts = fonts();
        let shape = fonts.shape(FALLBACK, 300, "HI", 10.0, 0.0);
        assert!(!shape.path.is_empty());
        let top = shape
            .path
            .iter()
            .filter_map(|s| match s {
                Seg::Move(p) | Seg::Line(p) => Some(p.y),
                _ => None,
            })
            .fold(f64::MAX, f64::min);
        // Capitals rise 10 mm above the baseline (y points down).
        assert!((top + 10.0).abs() < 0.2, "top {top}");
        let spaced = fonts.shape(FALLBACK, 300, "HI", 10.0, 0.5);
        assert!(spaced.width > shape.width + 5.0);
    }

    #[test]
    fn unknown_families_fall_back() {
        let shape = fonts().shape("No Such Font", 400, "A", 5.0, 0.0);
        assert!(shape.width > 0.0);
    }
}
