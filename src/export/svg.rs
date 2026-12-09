//! SVG export: true size in millimetres, one group per layer.

use std::fmt::Write;

use super::mm;
use crate::finish::{Decor, Gradient, Seg};
use crate::geom::Pt;
use crate::render::drawn_layers;
use crate::scene::Scene;
use crate::style::{Rgb, Style};

pub fn write(scene: &Scene, style: &Style) -> String {
    let (w, h) = (mm(scene.width_mm), mm(scene.height_mm));
    let map = scene.map_rect;
    let mut out = String::new();
    let _ = writeln!(
        out,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">
<title>Map poster</title>
<desc>Map data © OpenStreetMap contributors</desc>
<defs><clipPath id="map-area"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath></defs>
<rect id="paper" width="{w}" height="{h}" fill="{}"/>
<g id="map" clip-path="url(#map-area)">"#,
        mm(map.min.x),
        mm(map.min.y),
        mm(map.max.x - map.min.x),
        mm(map.max.y - map.min.y),
        hex(style.background),
    );

    for (layer, layer_style, shapes) in drawn_layers(scene, style) {
        let fill = layer_style.fill.map_or("none".into(), hex);
        let stroke = layer_style.stroke.map_or_else(String::new, |c| {
            format!(
                r#" stroke="{}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round""#,
                hex(c),
                layer_style.width_mm
            )
        });
        let _ = writeln!(
            out,
            r#"<g id="{}" inkscape:groupmode="layer" inkscape:label="{}">"#,
            layer.key(),
            layer.label()
        );
        if !shapes.fills.is_empty() && layer_style.fill.is_some() {
            let _ = writeln!(out, r#"<g fill="{fill}" fill-rule="evenodd">"#);
            for rings in &shapes.fills {
                let mut d = String::new();
                for ring in rings {
                    path_data(&mut d, ring, true);
                }
                let _ = writeln!(out, r#"<path d="{d}"/>"#);
            }
            out.push_str("</g>\n");
        }
        if !shapes.areas.is_empty() && (layer_style.fill.is_some() || layer_style.stroke.is_some())
        {
            let _ = writeln!(out, r#"<g fill="{fill}" fill-rule="evenodd"{stroke}>"#);
            for rings in &shapes.areas {
                let mut d = String::new();
                for ring in rings {
                    path_data(&mut d, ring, true);
                }
                let _ = writeln!(out, r#"<path d="{d}"/>"#);
            }
            out.push_str("</g>\n");
        }
        if !shapes.lines.is_empty() && layer_style.stroke.is_some() {
            // All lines of a layer share one path: same look, smaller file.
            let mut d = String::new();
            for line in &shapes.lines {
                path_data(&mut d, line, false);
            }
            let _ = writeln!(out, r#"<path fill="none"{stroke} d="{d}"/>"#);
        }
        out.push_str("</g>\n");
    }
    out.push_str("</g>\n");
    write_decor(&mut out, &scene.decor);
    out.push_str("</svg>\n");
    out
}

/// Border, caption and fade, over the map.
fn write_decor(out: &mut String, decor: &[Decor]) {
    if decor.is_empty() {
        return;
    }
    out.push_str(
        "<g id=\"finish\" inkscape:groupmode=\"layer\" inkscape:label=\"Caption and border\">\n",
    );
    for (i, item) in decor.iter().enumerate() {
        match item {
            Decor::Fill { path, color } => {
                let _ = writeln!(
                    out,
                    r#"<path fill="{}" d="{}"/>"#,
                    hex(*color),
                    seg_data(path)
                );
            }
            Decor::Stroke {
                path,
                color,
                width_mm,
            } => {
                let _ = writeln!(
                    out,
                    r#"<path fill="none" stroke="{}" stroke-width="{}" d="{}"/>"#,
                    hex(*color),
                    mm(*width_mm),
                    seg_data(path)
                );
            }
            Decor::Fade {
                polygon,
                gradient,
                color,
                opacity,
                curve,
            } => {
                match gradient {
                    Gradient::Linear { from, to } => {
                        let _ = writeln!(
                            out,
                            r#"<linearGradient id="fade{i}" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}">"#,
                            mm(from.x),
                            mm(from.y),
                            mm(to.x),
                            mm(to.y)
                        );
                    }
                    Gradient::Radial { center, radii, .. } => {
                        let _ = writeln!(
                            out,
                            r#"<radialGradient id="fade{i}" gradientUnits="userSpaceOnUse" cx="0" cy="0" r="1" gradientTransform="matrix({} 0 0 {} {} {})">"#,
                            mm(radii.x),
                            mm(radii.y),
                            mm(center.x),
                            mm(center.y)
                        );
                    }
                }
                for (offset, alpha) in Decor::fade_stops(gradient, *opacity, *curve) {
                    let _ = writeln!(
                        out,
                        r#"<stop offset="{offset:.4}" stop-color="{}" stop-opacity="{alpha:.4}"/>"#,
                        hex(*color),
                    );
                }
                out.push_str(match gradient {
                    Gradient::Linear { .. } => "</linearGradient>\n",
                    Gradient::Radial { .. } => "</radialGradient>\n",
                });
                let mut d = String::new();
                path_data(&mut d, polygon, true);
                let _ = writeln!(out, r#"<path fill="url(#fade{i})" d="{d}"/>"#);
            }
        }
    }
    out.push_str("</g>\n");
}

fn seg_data(segs: &[Seg]) -> String {
    let mut d = String::new();
    let p = |p: Pt| format!("{} {}", mm(p.x), mm(p.y));
    for seg in segs {
        let part = match *seg {
            Seg::Move(a) => format!("M{}", p(a)),
            Seg::Line(a) => format!("L{}", p(a)),
            Seg::Quad(a, b) => format!("Q{} {}", p(a), p(b)),
            Seg::Cubic(a, b, c) => format!("C{} {} {}", p(a), p(b), p(c)),
            Seg::Close => "Z".into(),
        };
        d.push_str(&part);
    }
    d
}

fn path_data(d: &mut String, points: &[Pt], close: bool) {
    for (i, p) in points.iter().enumerate() {
        let command = if i == 0 {
            "M"
        } else if i == 1 {
            "L"
        } else {
            ""
        };
        let sep = if d.is_empty() || !command.is_empty() {
            ""
        } else {
            " "
        };
        let _ = write!(d, "{sep}{command}{} {}", mm(p.x), mm(p.y));
    }
    if close {
        d.push('Z');
    }
}

fn hex(c: Rgb) -> String {
    String::from(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::tests::sample_scene;

    #[test]
    fn writes_true_size_layers_and_holes() {
        let svg = write(&sample_scene(), &Style::classic());
        assert!(svg.contains(r#"width="50mm" height="70mm" viewBox="0 0 50 70""#));
        assert!(svg.contains(r#"id="road.primary""#));
        assert!(svg.contains(r#"inkscape:label="Lakes and rivers""#));
        // The lake and its island are one path, two rings.
        let lake = svg.split(r#"id="water""#).nth(1).unwrap();
        let path = lake.split("<path d=\"").nth(1).unwrap();
        assert_eq!(path.split('"').next().unwrap().matches('M').count(), 2);
        assert!(svg.trim_end().ends_with("</svg>"));
    }
}
