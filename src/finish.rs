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
    /// A fade around all four edges of the map.
    pub edges: EdgeFade,
    /// A fade behind the caption that keeps the text readable.
    pub backdrop: Backdrop,
    /// Print the "© OpenStreetMap contributors" credit the data licence asks for.
    pub attribution: bool,
}

impl Default for Finish {
    fn default() -> Self {
        Self {
            caption: Caption::default(),
            edges: EdgeFade::default(),
            backdrop: Backdrop::default(),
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
    /// Which lines are filled in from the map. Projects saved before this
    /// existed load with all of them off, keeping their text.
    #[serde(default)]
    pub auto: AutoFields,
}

/// Caption lines filled in automatically: the city as the title, the
/// centre's coordinates as the subtitle, the state or country as the detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoFields {
    pub title: bool,
    pub subtitle: bool,
    pub detail: bool,
}

impl AutoFields {
    pub const ALL: Self = Self {
        title: true,
        subtitle: true,
        detail: true,
    };
}

impl Default for Caption {
    fn default() -> Self {
        Self {
            title: String::new(),
            subtitle: String::new(),
            detail: String::new(),
            font: String::new(),
            title_scale: 1.0,
            auto: AutoFields::ALL,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EdgeFade {
    pub on: bool,
    /// How far into the map the fade reaches, as a share of the map's short side.
    pub reach: f64,
    /// 1 is a straight ramp; higher values keep the map clear longer and
    /// fade faster near the edge.
    pub curve: f64,
}

impl Default for EdgeFade {
    fn default() -> Self {
        Self {
            on: false,
            reach: 0.05,
            curve: 1.6,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackdropShape {
    Off,
    /// Across the whole width of the map, fading toward the map's middle.
    #[default]
    Band,
    /// An oval around the text, fading in every direction, so the map stays
    /// visible beside the caption.
    Glow,
}

impl BackdropShape {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Off, "Off"),
        (Self::Band, "Band"),
        (Self::Glow, "Glow"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Backdrop {
    pub shape: BackdropShape,
    /// How far the fade reaches beyond the text, as a share of the map's
    /// short side.
    pub reach: f64,
    /// How much of the map the backdrop hides right behind the text: 1 is
    /// plain paper, less lets the map show through.
    pub opacity: f64,
    pub curve: f64,
}

impl Default for Backdrop {
    fn default() -> Self {
        Self {
            shape: BackdropShape::Band,
            reach: 0.12,
            opacity: 0.9,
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
    /// The paper colour laid over `polygon`, at `opacity` where the
    /// gradient starts and clear where it ends, following `(1 - t)^curve`.
    Fade {
        polygon: Vec<Pt>,
        gradient: Gradient,
        color: Rgb,
        opacity: f64,
        curve: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gradient {
    /// Starts at `from` (and everything beyond it), ends at `to`.
    Linear { from: Pt, to: Pt },
    /// An oval around `center` with radii `radii.x` and `radii.y`: full
    /// strength out to `inner` of the radii, clear at the rim.
    Radial { center: Pt, radii: Pt, inner: f64 },
}

impl Decor {
    /// Opacity at a point `t` of the way through the fade.
    pub fn fade_alpha(t: f64, curve: f64) -> f64 {
        (1.0 - t.clamp(0.0, 1.0)).powf(curve)
    }

    /// Gradient stops as (offset, opacity), with offsets running from the
    /// start of the gradient (the centre of a radial one) to its end.
    /// Sampled closely enough that the curve shows no banding.
    pub fn fade_stops(gradient: &Gradient, opacity: f64, curve: f64) -> Vec<(f64, f64)> {
        let inner = match gradient {
            Gradient::Linear { .. } => 0.0,
            Gradient::Radial { inner, .. } => inner.clamp(0.0, 0.99),
        };
        let mut stops = Vec::with_capacity(18);
        if inner > 0.0 {
            stops.push((0.0, opacity));
        }
        for i in 0..=16 {
            let t = f64::from(i) / 16.0;
            stops.push((
                inner + (1.0 - inner) * t,
                opacity * Self::fade_alpha(t, curve),
            ));
        }
        stops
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
    let fonts = fonts();
    let mut text = Vec::new();
    caption(&mut text, fonts, canvas, style, &finish.caption);
    let mut out = edge_fade(canvas, style, &finish.edges);
    if let Some(text_bounds) = decor_bounds(&text) {
        out.extend(backdrop(canvas, style, &finish.backdrop, text_bounds));
    }
    for line in &layout.lines {
        out.push(Decor::Stroke {
            path: rect_path(&line.rect),
            color: style.ink,
            width_mm: line.width_mm,
        });
    }
    out.extend(text);
    if finish.attribution {
        attribution(&mut out, fonts, canvas, style, &finish.caption);
    }
    out
}

/// The bounds of everything drawn by `decor`, control points included.
fn decor_bounds(decor: &[Decor]) -> Option<Bounds> {
    let points: Vec<Pt> = decor
        .iter()
        .flat_map(|d| match d {
            Decor::Fill { path, .. } | Decor::Stroke { path, .. } => path.as_slice(),
            Decor::Fade { .. } => &[],
        })
        .flat_map(|s| match *s {
            Seg::Move(p) | Seg::Line(p) => vec![p],
            Seg::Quad(a, p) => vec![a, p],
            Seg::Cubic(a, b, p) => vec![a, b, p],
            Seg::Close => vec![],
        })
        .collect();
    Bounds::of_points(&points)
}

/// The map's edges fading to the paper. Mitred corners: each point fades
/// by its nearest edge, so the four pieces meet without seams or double
/// darkening.
fn edge_fade(canvas: &PosterCanvas, style: &Style, edges: &EdgeFade) -> Vec<Decor> {
    let m = canvas.layout().map;
    let short = (m.max.x - m.min.x).min(m.max.y - m.min.y);
    let r = (edges.reach * short).clamp(0.0, short / 2.0);
    if !edges.on || r <= 0.0 {
        return Vec::new();
    }
    let p = Pt::new;
    let (x0, y0, x1, y1) = (m.min.x, m.min.y, m.max.x, m.max.y);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let piece = |polygon: Vec<Pt>, from: Pt, to: Pt| Decor::Fade {
        polygon,
        gradient: Gradient::Linear { from, to },
        color: style.background,
        opacity: 1.0,
        curve: edges.curve,
    };
    vec![
        piece(
            vec![p(x0, y0), p(x1, y0), p(x1 - r, y0 + r), p(x0 + r, y0 + r)],
            p(cx, y0),
            p(cx, y0 + r),
        ),
        piece(
            vec![p(x1, y0), p(x1, y1), p(x1 - r, y1 - r), p(x1 - r, y0 + r)],
            p(x1, cy),
            p(x1 - r, cy),
        ),
        piece(
            vec![p(x1, y1), p(x0, y1), p(x0 + r, y1 - r), p(x1 - r, y1 - r)],
            p(cx, y1),
            p(cx, y1 - r),
        ),
        piece(
            vec![p(x0, y1), p(x0, y0), p(x0 + r, y0 + r), p(x0 + r, y1 - r)],
            p(x0, cy),
            p(x0 + r, cy),
        ),
    ]
}

/// The fade behind the caption. On the map it covers the text; beside the
/// map it fades the map edge next to the caption.
fn backdrop(
    canvas: &PosterCanvas,
    style: &Style,
    backdrop: &Backdrop,
    text: Bounds,
) -> Option<Decor> {
    let layout = canvas.layout();
    let m = layout.map;
    let short = (m.max.x - m.min.x).min(m.max.y - m.min.y);
    let reach = (backdrop.reach * short).clamp(0.0, short);
    if reach <= 0.0 {
        return None;
    }
    let cx = (m.min.x + m.max.x) / 2.0;
    let gradient = match (backdrop.shape, canvas.caption) {
        (BackdropShape::Off, _) => return None,
        (BackdropShape::Band, CaptionPlacement::OnMap) => {
            let edge = layout.caption.min.y;
            Gradient::Linear {
                from: Pt::new(cx, edge),
                to: Pt::new(cx, edge - reach),
            }
        }
        (BackdropShape::Band, placement) => {
            let (edge, dir) = if placement == CaptionPlacement::Above {
                (m.min.y, 1.0)
            } else {
                (m.max.y, -1.0)
            };
            Gradient::Linear {
                from: Pt::new(cx, edge),
                to: Pt::new(cx, edge + dir * reach),
            }
        }
        (BackdropShape::Glow, CaptionPlacement::OnMap) => {
            // The oval through the corners of the text box, with the fade
            // starting there and reaching `reach` above and below the text.
            // Both radii grow by the same factor, so it fades further to the
            // sides of wide text.
            let half = std::f64::consts::SQRT_2 / 2.0;
            let rx = (text.max.x - text.min.x) * half;
            let ry = ((text.max.y - text.min.y) * half).max(1.0);
            let inner = ry / (ry + reach);
            Gradient::Radial {
                center: Pt::new(
                    (text.min.x + text.max.x) / 2.0,
                    (text.min.y + text.max.y) / 2.0,
                ),
                radii: Pt::new(rx / inner, ry + reach),
                inner,
            }
        }
        (BackdropShape::Glow, placement) => {
            // Half an oval on the map edge next to the caption, as wide as
            // the text plus the reach.
            let edge = if placement == CaptionPlacement::Above {
                m.min.y
            } else {
                m.max.y
            };
            let rx = (text.max.x - text.min.x) / 2.0 + reach;
            Gradient::Radial {
                center: Pt::new((text.min.x + text.max.x) / 2.0, edge),
                radii: Pt::new(rx, reach),
                inner: 0.0,
            }
        }
    };
    Some(Decor::Fade {
        polygon: rect_corners(m.min.x, m.min.y, m.max.x, m.max.y),
        gradient,
        color: style.background,
        opacity: backdrop.opacity.clamp(0.0, 1.0),
        curve: backdrop.curve,
    })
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

    fn titled() -> Finish {
        let mut finish = Finish::default();
        finish.caption.title = "MINNEAPOLIS".into();
        finish.attribution = false;
        finish
    }

    fn fades(decor: &[Decor]) -> Vec<&Decor> {
        decor
            .iter()
            .filter(|d| matches!(d, Decor::Fade { .. }))
            .collect()
    }

    #[test]
    fn edge_fade_and_backdrop_are_separate() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let style = Style::classic();
        let mut finish = titled();
        // By default only the band behind the caption.
        assert_eq!(fades(&decorations(&canvas, &style, &finish)).len(), 1);
        finish.edges.on = true;
        assert_eq!(fades(&decorations(&canvas, &style, &finish)).len(), 5);
        finish.backdrop.shape = BackdropShape::Off;
        assert_eq!(fades(&decorations(&canvas, &style, &finish)).len(), 4);
        // No text, no backdrop.
        finish.backdrop.shape = BackdropShape::Band;
        finish.caption.title.clear();
        assert_eq!(fades(&decorations(&canvas, &style, &finish)).len(), 4);
    }

    #[test]
    fn the_band_covers_the_caption_and_fades_upwards() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let finish = titled();
        let decor = decorations(&canvas, &Style::classic(), &finish);
        let Decor::Fade {
            gradient: Gradient::Linear { from, to },
            opacity,
            ..
        } = fades(&decor)[0]
        else {
            panic!("no band");
        };
        let band = canvas.layout().caption;
        let m = canvas.layout().map;
        let short = (m.max.x - m.min.x).min(m.max.y - m.min.y);
        assert!((from.y - band.min.y).abs() < 1e-9);
        assert!((from.y - to.y - finish.backdrop.reach * short).abs() < 1e-9);
        assert_eq!(*opacity, 0.9);
    }

    #[test]
    fn the_glow_surrounds_the_text() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let mut finish = titled();
        finish.backdrop.shape = BackdropShape::Glow;
        let decor = decorations(&canvas, &Style::classic(), &finish);
        let Decor::Fade {
            gradient:
                Gradient::Radial {
                    center,
                    radii,
                    inner,
                },
            ..
        } = fades(&decor)[0]
        else {
            panic!("no glow");
        };
        let fills: Vec<Decor> = decor
            .iter()
            .filter(|d| matches!(d, Decor::Fill { .. }))
            .cloned()
            .collect();
        let text = decor_bounds(&fills).unwrap();
        // Every corner of the text is inside the full-strength oval.
        for (x, y) in [
            (text.min.x, text.min.y),
            (text.max.x, text.min.y),
            (text.min.x, text.max.y),
            (text.max.x, text.max.y),
        ] {
            let (dx, dy) = ((x - center.x) / radii.x, (y - center.y) / radii.y);
            assert!((dx * dx + dy * dy).sqrt() <= inner + 1e-9);
        }
    }

    #[test]
    fn radial_stops_hold_full_strength_inside() {
        let g = Gradient::Radial {
            center: Pt::new(0.0, 0.0),
            radii: Pt::new(2.0, 1.0),
            inner: 0.5,
        };
        let stops = Decor::fade_stops(&g, 0.8, 1.0);
        assert_eq!(stops[0], (0.0, 0.8));
        assert_eq!(stops[1], (0.5, 0.8));
        assert_eq!(*stops.last().unwrap(), (1.0, 0.0));
    }

    #[test]
    fn fade_curve_runs_from_opaque_to_clear() {
        assert_eq!(Decor::fade_alpha(0.0, 1.6), 1.0);
        assert_eq!(Decor::fade_alpha(1.0, 1.6), 0.0);
        assert!(Decor::fade_alpha(0.5, 2.0) < 0.5);
    }
}
