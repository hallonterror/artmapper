//! Poster finishing: the caption, border lines, the optional fade and the
//! OpenStreetMap credit, turned into shapes in paper millimetres that every
//! renderer draws the same way.

use serde::{Deserialize, Serialize};

use crate::canvas::{CaptionPlacement, PosterCanvas};
use crate::geom::{Bounds, Pt};
use crate::style::{Rgb, Style};
use crate::text::{Fonts, TextShape, fonts};

pub const ATTRIBUTION: &str = "© OpenStreetMap contributors";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finish {
    pub caption: Caption,
    pub fade: Fade,
    /// Print the "© OpenStreetMap contributors" credit the data licence asks for.
    pub attribution: bool,
}

impl Default for Finish {
    fn default() -> Self {
        Self {
            caption: Caption::default(),
            fade: Fade::default(),
            attribution: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Caption {
    pub title: String,
    /// Shown between two short rules, e.g. coordinates or a founding year.
    pub subtitle: String,
    /// A small bold line, e.g. the state or country.
    pub detail: String,
    /// Font family; empty means the best installed default.
    pub font: String,
    /// Title size relative to the default.
    pub title_scale: f64,
}

impl Caption {
    pub fn has_text(&self) -> bool {
        [&self.title, &self.subtitle, &self.detail]
            .iter()
            .any(|t| !t.trim().is_empty())
    }
}

impl Default for Caption {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            detail: String::new(),
            font: String::new(),
            title_scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FadeMode {
    #[default]
    Off,
    /// All four edges of the map fade to the paper colour.
    AllEdges,
    /// Only the edge next to the caption fades; on the map, the caption gets
    /// a clear band behind it.
    TowardCaption,
}

impl FadeMode {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Off, "Off"),
        (Self::AllEdges, "All edges"),
        (Self::TowardCaption, "Toward caption"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Fade {
    pub mode: FadeMode,
    /// How far into the map the fade reaches, as a share of the map's short side.
    pub reach: f64,
    /// 1 is a straight ramp; higher values keep the map clear longer and
    /// fade faster near the edge.
    pub curve: f64,
}

impl Default for Fade {
    fn default() -> Self {
        Self {
            mode: FadeMode::Off,
            reach: 0.15,
            curve: 1.6,
        }
    }
}

/// One piece of a path. Curves come straight from the font outlines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Move(Pt),
    Line(Pt),
    Quad(Pt, Pt),
    Cubic(Pt, Pt, Pt),
    Close,
}

impl Seg {
    pub fn translated(self, dx: f64, dy: f64) -> Self {
        let t = |p: Pt| Pt::new(p.x + dx, p.y + dy);
        match self {
            Seg::Move(p) => Seg::Move(t(p)),
            Seg::Line(p) => Seg::Line(t(p)),
            Seg::Quad(a, p) => Seg::Quad(t(a), t(p)),
            Seg::Cubic(a, b, p) => Seg::Cubic(t(a), t(b), t(p)),
            Seg::Close => Seg::Close,
        }
    }
}

/// Something drawn on top of the map.
#[derive(Debug, Clone, PartialEq)]
pub enum Decor {
    /// Filled with the nonzero rule (as fonts expect).
    Fill { path: Vec<Seg>, color: Rgb },
    Stroke {
        path: Vec<Seg>,
        color: Rgb,
        width_mm: f64,
    },
    /// The paper colour laid over `polygon`, fully opaque at `from` (and
    /// beyond) and clear at `to`, following `(1 - t)^curve`.
    Fade {
        polygon: Vec<Pt>,
        from: Pt,
        to: Pt,
        color: Rgb,
        curve: f64,
    },
}

impl Decor {
    /// Opacity at a point `t` of the way from `from` to `to`.
    pub fn fade_alpha(t: f64, curve: f64) -> f64 {
        (1.0 - t.clamp(0.0, 1.0)).powf(curve)
    }
}

pub fn rect_path(b: &Bounds) -> Vec<Seg> {
    vec![
        Seg::Move(b.min),
        Seg::Line(Pt::new(b.max.x, b.min.y)),
        Seg::Line(b.max),
        Seg::Line(Pt::new(b.min.x, b.max.y)),
        Seg::Close,
    ]
}

/// Everything drawn over the map, in drawing order.
pub fn decorations(canvas: &PosterCanvas, style: &Style, finish: &Finish) -> Vec<Decor> {
    let layout = canvas.layout();
    let mut out = fade(canvas, style, finish);
    for line in &layout.lines {
        out.push(Decor::Stroke {
            path: rect_path(&line.rect),
            color: style.ink,
            width_mm: line.width_mm,
        });
    }
    let fonts = fonts();
    caption(&mut out, fonts, canvas, style, &finish.caption);
    if finish.attribution {
        attribution(&mut out, fonts, canvas, style, &finish.caption);
    }
    out
}

/// How far the backdrop behind an on-map caption fades into the map, as a
/// share of the caption band's height.
const BACKDROP_REACH: f64 = 0.6;

fn fade(canvas: &PosterCanvas, style: &Style, finish: &Finish) -> Vec<Decor> {
    let fade = &finish.fade;
    let layout = canvas.layout();
    let m = layout.map;
    let (w, h) = (m.max.x - m.min.x, m.max.y - m.min.y);
    let reach = (fade.reach * w.min(h)).clamp(0.0, w.min(h) / 2.0);
    let decor = |polygon: Vec<Pt>, from: Pt, to: Pt| Decor::Fade {
        polygon,
        from,
        to,
        color: style.background,
        curve: fade.curve,
    };
    let p = Pt::new;
    let cx = (m.min.x + m.max.x) / 2.0;
    let cy = (m.min.y + m.max.y) / 2.0;
    let mut out = Vec::new();

    // A caption on the map always gets a clear band behind it that fades up
    // into the map, so the text stays readable whatever the fade setting.
    let on_map = canvas.caption == CaptionPlacement::OnMap;
    if on_map && finish.caption.has_text() {
        let band = layout.caption.max.y - layout.caption.min.y;
        let mut rise = BACKDROP_REACH * band;
        if fade.mode == FadeMode::TowardCaption {
            rise = rise.max(reach);
        }
        let edge = m.max.y - band;
        let top = (edge - rise).max(m.min.y);
        out.push(decor(
            rect_corners(m.min.x, top, m.max.x, m.max.y),
            p(cx, edge),
            p(cx, edge - rise),
        ));
    }

    if reach <= 0.0 {
        return out;
    }
    match fade.mode {
        FadeMode::Off => {}
        // Mitred corners: each point fades by its nearest edge, so the four
        // pieces meet without seams or double darkening.
        FadeMode::AllEdges => {
            let (x0, y0, x1, y1, r) = (m.min.x, m.min.y, m.max.x, m.max.y, reach);
            out.extend([
                decor(
                    vec![p(x0, y0), p(x1, y0), p(x1 - r, y0 + r), p(x0 + r, y0 + r)],
                    p(cx, y0),
                    p(cx, y0 + r),
                ),
                decor(
                    vec![p(x1, y0), p(x1, y1), p(x1 - r, y1 - r), p(x1 - r, y0 + r)],
                    p(x1, cy),
                    p(x1 - r, cy),
                ),
                decor(
                    vec![p(x1, y1), p(x0, y1), p(x0 + r, y1 - r), p(x1 - r, y1 - r)],
                    p(cx, y1),
                    p(cx, y1 - r),
                ),
                decor(
                    vec![p(x0, y1), p(x0, y0), p(x0 + r, y0 + r), p(x0 + r, y1 - r)],
                    p(x0, cy),
                    p(x0 + r, cy),
                ),
            ]);
        }
        // On the map, the backdrop above already fades toward the caption.
        FadeMode::TowardCaption if on_map => {}
        FadeMode::TowardCaption => {
            let (polygon, from, to) = if canvas.caption == CaptionPlacement::Above {
                (
                    rect_corners(m.min.x, m.min.y, m.max.x, m.min.y + reach),
                    p(cx, m.min.y),
                    p(cx, m.min.y + reach),
                )
            } else {
                (
                    rect_corners(m.min.x, m.max.y - reach, m.max.x, m.max.y),
                    p(cx, m.max.y),
                    p(cx, m.max.y - reach),
                )
            };
            out.push(decor(polygon, from, to));
        }
    }
    out
}

fn rect_corners(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Pt> {
    vec![
        Pt::new(x0, y0),
        Pt::new(x1, y0),
        Pt::new(x1, y1),
        Pt::new(x0, y1),
    ]
}

/// The caption: a large spaced title, a subtitle between two rules and a
/// small bold detail line, centred in the caption area.
fn caption(
    out: &mut Vec<Decor>,
    fonts: &Fonts,
    canvas: &PosterCanvas,
    style: &Style,
    caption: &Caption,
) {
    let band = canvas.layout().caption;
    let (w, h) = (band.max.x - band.min.x, band.max.y - band.min.y);
    let family = font_family(fonts, caption);
    let cx = (band.min.x + band.max.x) / 2.0;

    let mut title_cap = 0.24 * h * caption.title_scale.clamp(0.3, 2.0);
    let mut title = fonts.shape(family, 400, caption.title.trim(), title_cap, 0.2);
    if title.width > 0.92 * w {
        // Too long for the paper: shrink to fit. Width grows with size.
        title_cap *= 0.92 * w / title.width;
        title = fonts.shape(family, 400, caption.title.trim(), title_cap, 0.2);
    }
    let sub_cap = 0.056 * h;
    let subtitle = fonts.shape(family, 400, caption.subtitle.trim(), sub_cap, 0.2);
    let detail_cap = 0.05 * h;
    let detail = fonts.shape(family, 700, caption.detail.trim(), detail_cap, 0.15);

    // The lines that have text, with the gap above each, spaced like the
    // reference poster.
    struct Row<'a> {
        shape: &'a TextShape,
        cap: f64,
        gap: f64,
        rules: bool,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (shape, cap, rules) in [
        (&title, title_cap, false),
        (&subtitle, sub_cap, true),
        (&detail, detail_cap, false),
    ] {
        if shape.width <= 0.0 {
            continue;
        }
        let gap = match rows.last() {
            None => 0.0,
            Some(prev) if prev.rules => 2.6 * prev.cap,
            Some(prev) => 0.85 * prev.cap,
        };
        rows.push(Row {
            shape,
            cap,
            gap,
            rules,
        });
    }
    let total: f64 = rows.iter().map(|r| r.cap + r.gap).sum();
    let mut y = (band.min.y + band.max.y) / 2.0 - total / 2.0;
    for row in rows {
        y += row.gap + row.cap;
        let x = cx - row.shape.width / 2.0;
        out.push(Decor::Fill {
            path: row.shape.translated(x, y),
            color: style.ink,
        });
        if row.rules {
            // Short rules on both sides, at mid-letter height.
            let rule = 0.07 * w;
            let space = 1.4 * row.cap;
            let ry = y - row.cap / 2.0;
            let right = x + row.shape.width;
            for (a, b) in [
                (x - space - rule, x - space),
                (right + space, right + space + rule),
            ] {
                out.push(Decor::Stroke {
                    path: vec![Seg::Move(Pt::new(a, ry)), Seg::Line(Pt::new(b, ry))],
                    color: style.ink,
                    width_mm: 0.2 * canvas.line_scale(),
                });
            }
        }
    }
}

fn font_family<'a>(fonts: &'a Fonts, caption: &'a Caption) -> &'a str {
    if caption.font.is_empty() {
        fonts.default_family()
    } else {
        &caption.font
    }
}

/// The data credit, small, in the bottom-right corner: in the margin when
/// there is room, else just inside the map.
fn attribution(
    out: &mut Vec<Decor>,
    fonts: &Fonts,
    canvas: &PosterCanvas,
    style: &Style,
    caption: &Caption,
) {
    let layout = canvas.layout();
    let cap = 1.1 * canvas.line_scale();
    let shape = fonts.shape(font_family(fonts, caption), 400, ATTRIBUTION, cap, 0.05);
    let below = canvas.height_mm - layout.content.max.y;
    let (x, y) = if below >= cap * 3.0 {
        (
            layout.content.max.x - shape.width,
            layout.content.max.y + cap * 2.2,
        )
    } else {
        let pad = cap * 1.5;
        (layout.map.max.x - pad - shape.width, layout.map.max.y - pad)
    };
    out.push(Decor::Fill {
        path: shape.translated(x, y),
        color: style.ink,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds_of(path: &[Seg]) -> Bounds {
        let points: Vec<Pt> = path
            .iter()
            .filter_map(|s| match s {
                Seg::Move(p) | Seg::Line(p) | Seg::Quad(_, p) | Seg::Cubic(_, _, p) => Some(*p),
                Seg::Close => None,
            })
            .collect();
        Bounds::of_points(&points).unwrap()
    }

    #[test]
    fn caption_is_centred_in_its_band() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let mut finish = Finish::default();
        finish.caption.title = "MINNEAPOLIS".into();
        finish.attribution = false;
        let decor = decorations(&canvas, &Style::classic(), &finish);
        let band = canvas.layout().caption;
        let Some(Decor::Fill { path, .. }) = decor.iter().find(|d| matches!(d, Decor::Fill { .. }))
        else {
            panic!("no title");
        };
        let b = bounds_of(path);
        let mid = (band.min.x + band.max.x) / 2.0;
        assert!(((b.min.x + b.max.x) / 2.0 - mid).abs() < 1.0);
        assert!(b.min.y > band.min.y && b.max.y < band.max.y);
    }

    #[test]
    fn long_titles_shrink_to_fit() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let mut finish = Finish::default();
        finish.caption.title = "MINNEAPOLIS AND SAINT PAUL TWIN CITIES".into();
        finish.attribution = false;
        let decor = decorations(&canvas, &Style::classic(), &finish);
        let Some(Decor::Fill { path, .. }) = decor.iter().find(|d| matches!(d, Decor::Fill { .. }))
        else {
            panic!("no title");
        };
        let b = bounds_of(path);
        let band = canvas.layout().caption;
        assert!(b.min.x >= band.min.x && b.max.x <= band.max.x);
    }

    #[test]
    fn fade_modes_cover_the_right_edges() {
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        canvas.caption = CaptionPlacement::Below;
        let mut finish = Finish::default();
        finish.caption.title = "MINNEAPOLIS".into();
        let style = Style::classic();
        assert!(super::fade(&canvas, &style, &finish).is_empty());
        finish.fade.mode = FadeMode::AllEdges;
        assert_eq!(super::fade(&canvas, &style, &finish).len(), 4);
        finish.fade.mode = FadeMode::TowardCaption;
        assert_eq!(super::fade(&canvas, &style, &finish).len(), 1);
    }

    #[test]
    fn a_caption_on_the_map_always_gets_a_backdrop() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        assert_eq!(canvas.caption, CaptionPlacement::OnMap);
        let mut finish = Finish::default();
        let style = Style::classic();
        // No text, no backdrop.
        assert!(super::fade(&canvas, &style, &finish).is_empty());
        finish.caption.title = "MINNEAPOLIS".into();
        let pieces = super::fade(&canvas, &style, &finish);
        assert_eq!(pieces.len(), 1);
        let Decor::Fade { from, to, .. } = &pieces[0] else {
            panic!()
        };
        // Opaque over the caption band, clearing upwards over 60% of its height.
        let band = canvas.layout().caption;
        let height = band.max.y - band.min.y;
        assert!((from.y - band.min.y).abs() < 1e-9);
        assert!((from.y - to.y - 0.6 * height).abs() < 1e-9);
        // With all edges faded too, the backdrop stays.
        finish.fade.mode = FadeMode::AllEdges;
        assert_eq!(super::fade(&canvas, &style, &finish).len(), 5);
    }

    #[test]
    fn fade_curve_runs_from_opaque_to_clear() {
        assert_eq!(Decor::fade_alpha(0.0, 1.6), 1.0);
        assert_eq!(Decor::fade_alpha(1.0, 1.6), 0.0);
        assert!(Decor::fade_alpha(0.5, 2.0) < 0.5);
    }
}
