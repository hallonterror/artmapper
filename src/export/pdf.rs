//! PDF export: one page at true paper size, all vectors.

use std::io::Write;

use pdf_writer::types::{BlendMode, FunctionShadingType, LineCapStyle, LineJoinStyle, MaskType};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, TextStr};

use crate::finish::{Decor, Gradient, Seg};
use crate::geom::Pt;
use crate::render::drawn_layers;
use crate::scene::Scene;
use crate::style::{Rgb, Style};

/// PDF works in points (1/72 inch).
const PT_PER_MM: f32 = 72.0 / 25.4;
/// Lines per path, to keep each drawing command a manageable size.
const LINE_BATCH: usize = 2000;

pub fn write(scene: &Scene, style: &Style) -> Vec<u8> {
    let catalog = Ref::new(1);
    let pages = Ref::new(2);
    let page = Ref::new(3);
    let contents = Ref::new(4);
    let info = Ref::new(5);

    let (w, h) = (scene.width_mm as f32, scene.height_mm as f32);
    let mut content = Content::new();
    // Draw in millimetres with y pointing down, like the scene.
    content.transform([PT_PER_MM, 0.0, 0.0, -PT_PER_MM, 0.0, h * PT_PER_MM]);

    fill_rgb(&mut content, style.background);
    content.rect(0.0, 0.0, w, h).fill_nonzero();

    let map = scene.map_rect;
    content.save_state();
    content
        .rect(
            map.min.x as f32,
            map.min.y as f32,
            (map.max.x - map.min.x) as f32,
            (map.max.y - map.min.y) as f32,
        )
        .clip_nonzero()
        .end_path();
    content
        .set_line_cap(LineCapStyle::RoundCap)
        .set_line_join(LineJoinStyle::RoundJoin);

    for (_, layer_style, shapes) in drawn_layers(scene, style) {
        if let Some(fill) = layer_style.fill {
            fill_rgb(&mut content, fill);
        }
        if let Some(stroke) = layer_style.stroke {
            let (r, g, b) = unit(stroke);
            content.set_stroke_rgb(r, g, b);
            content.set_line_width(layer_style.width_mm);
        }
        if layer_style.fill.is_some() {
            for rings in &shapes.fills {
                for ring in rings {
                    polyline(&mut content, ring);
                    content.close_path();
                }
                content.fill_even_odd();
            }
        }
        for rings in &shapes.areas {
            for ring in rings {
                polyline(&mut content, ring);
                content.close_path();
            }
            match (layer_style.fill.is_some(), layer_style.stroke.is_some()) {
                (true, true) => content.fill_even_odd_and_stroke(),
                (true, false) => content.fill_even_odd(),
                (false, true) => content.stroke(),
                (false, false) => content.end_path(),
            };
        }
        if layer_style.stroke.is_some() {
            for batch in shapes.lines.chunks(LINE_BATCH) {
                for line in batch {
                    polyline(&mut content, line);
                }
                content.stroke();
            }
        }
    }
    content.restore_state();

    // Fades are drawn as the paper colour through a soft mask: a grey
    // gradient per fade piece, white where the paper covers the map.
    let fades: Vec<&Decor> = scene
        .decor
        .iter()
        .filter(|d| matches!(d, Decor::Fade { .. }))
        .collect();
    let fade_color = fades.iter().find_map(|d| match d {
        Decor::Fade { color, .. } => Some(*color),
        _ => None,
    });
    if let Some(color) = fade_color {
        content.save_state();
        content.set_parameters(Name(b"Fade"));
        fill_rgb(&mut content, color);
        content.rect(0.0, 0.0, w, h).fill_nonzero();
        content.restore_state();
    }
    for item in &scene.decor {
        match item {
            Decor::Fill { path, color } => {
                fill_rgb(&mut content, *color);
                segs(&mut content, path);
                content.fill_nonzero();
            }
            Decor::Stroke {
                path,
                color,
                width_mm,
            } => {
                let (r, g, b) = unit(*color);
                content
                    .set_stroke_rgb(r, g, b)
                    .set_line_width(*width_mm as f32)
                    .set_line_cap(LineCapStyle::ButtCap)
                    .set_line_join(LineJoinStyle::MiterJoin);
                segs(&mut content, path);
                content.stroke();
            }
            Decor::Fade { .. } => {}
        }
    }

    let raw = content.finish();
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let compressed = encoder
        .write_all(&raw)
        .and_then(|()| encoder.finish())
        .expect("writing to memory cannot fail");

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(pages);
    pdf.pages(pages).kids([page]).count(1);
    let fade_state = Ref::new(6);
    let mut page_writer = pdf.page(page);
    page_writer
        .media_box(Rect::new(0.0, 0.0, w * PT_PER_MM, h * PT_PER_MM))
        .parent(pages)
        .contents(contents);
    if !fades.is_empty() {
        page_writer
            .resources()
            .ext_g_states()
            .pair(Name(b"Fade"), fade_state);
    }
    page_writer.finish();
    if !fades.is_empty() {
        write_fade_mask(&mut pdf, fade_state, &fades, w, h);
    }
    pdf.stream(contents, &compressed)
        .filter(Filter::FlateDecode);
    pdf.document_info(info)
        .title(TextStr("Map poster"))
        .subject(TextStr("Map data © OpenStreetMap contributors"))
        .creator(TextStr("ArtMapper"));
    pdf.finish()
}

/// The soft mask for the fades: one grey shading per piece, clipped to its
/// polygon, on black. Pieces combine with the screen blend, 1 − (1 − a)(1 − b),
/// which is how overlapping translucent paint adds up in the other formats.
fn write_fade_mask(pdf: &mut Pdf, state: Ref, fades: &[&Decor], w: f32, h: f32) {
    let group = Ref::new(7);
    let screen = Ref::new(8);
    let mut next = 9;
    let mut mask = Content::new();
    mask.set_parameters(Name(b"Screen"));
    let mut shadings = Vec::new();
    for (i, fade) in fades.iter().enumerate() {
        let Decor::Fade {
            polygon,
            gradient,
            opacity,
            curve,
            ..
        } = fade
        else {
            continue;
        };
        let function = Ref::new(next);
        let shading = Ref::new(next + 1);
        next += 2;
        // From the clear end (0) to the opaque start (1): opacity · s^curve,
        // which is opacity · (1 - t)^curve measured from the start.
        pdf.exponential_function(function)
            .domain([0.0, 1.0])
            .c0([0.0])
            .c1([*opacity as f32])
            .n(*curve as f32);
        let mut sh = pdf.function_shading(shading);
        match gradient {
            Gradient::Linear { from, to } => {
                sh.shading_type(FunctionShadingType::Axial);
                sh.coords([to.x as f32, to.y as f32, from.x as f32, from.y as f32]);
            }
            // In a unit circle, from the rim in to the full-strength core;
            // the content stream stretches it into the oval.
            Gradient::Radial { inner, .. } => {
                sh.shading_type(FunctionShadingType::Radial);
                sh.coords([0.0, 0.0, 1.0, 0.0, 0.0, *inner as f32]);
            }
        }
        sh.color_space().device_gray();
        sh.function(function).extend([true, true]);
        sh.finish();

        let name = format!("Sh{i}");
        mask.save_state();
        polyline(&mut mask, polygon);
        mask.close_path().clip_nonzero().end_path();
        if let Gradient::Radial { center, radii, .. } = gradient {
            mask.transform([
                radii.x as f32,
                0.0,
                0.0,
                radii.y as f32,
                center.x as f32,
                center.y as f32,
            ]);
        }
        mask.shading(Name(name.as_bytes()));
        mask.restore_state();
        shadings.push((name, shading));
    }
    let mask = mask.finish();
    let mut form = pdf.form_xobject(group, &mask);
    form.bbox(Rect::new(0.0, 0.0, w, h));
    form.group().transparency().color_space().device_gray();
    {
        let mut resources = form.resources();
        resources.ext_g_states().pair(Name(b"Screen"), screen);
        let mut dict = resources.shadings();
        for (name, shading) in &shadings {
            dict.pair(Name(name.as_bytes()), *shading);
        }
    }
    form.finish();
    pdf.ext_graphics(screen).blend_mode(BlendMode::Screen);
    pdf.ext_graphics(state)
        .soft_mask()
        .subtype(MaskType::Luminosity)
        .group(group);
}

fn segs(content: &mut Content, segs: &[Seg]) {
    let mut current = Pt::new(0.0, 0.0);
    for seg in segs {
        match *seg {
            Seg::Move(p) => {
                content.move_to(p.x as f32, p.y as f32);
                current = p;
            }
            Seg::Line(p) => {
                content.line_to(p.x as f32, p.y as f32);
                current = p;
            }
            Seg::Quad(a, p) => {
                // PDF has only cubic curves; raise the quadratic's degree.
                let c1 = Pt::new(
                    current.x + 2.0 / 3.0 * (a.x - current.x),
                    current.y + 2.0 / 3.0 * (a.y - current.y),
                );
                let c2 = Pt::new(p.x + 2.0 / 3.0 * (a.x - p.x), p.y + 2.0 / 3.0 * (a.y - p.y));
                content.cubic_to(
                    c1.x as f32,
                    c1.y as f32,
                    c2.x as f32,
                    c2.y as f32,
                    p.x as f32,
                    p.y as f32,
                );
                current = p;
            }
            Seg::Cubic(a, b, p) => {
                content.cubic_to(
                    a.x as f32, a.y as f32, b.x as f32, b.y as f32, p.x as f32, p.y as f32,
                );
                current = p;
            }
            Seg::Close => {
                content.close_path();
            }
        }
    }
}

fn polyline(content: &mut Content, points: &[Pt]) {
    let mut points = points.iter();
    if let Some(first) = points.next() {
        content.move_to(first.x as f32, first.y as f32);
        for p in points {
            content.line_to(p.x as f32, p.y as f32);
        }
    }
}

fn unit(c: Rgb) -> (f32, f32, f32) {
    let f = |v: u8| f32::from(v) / 255.0;
    (f(c.0), f(c.1), f(c.2))
}

fn fill_rgb(content: &mut Content, c: Rgb) {
    let (r, g, b) = unit(c);
    content.set_fill_rgb(r, g, b);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::tests::sample_scene;

    #[test]
    fn writes_a_one_page_pdf_at_paper_size() {
        let bytes = write(&sample_scene(), &Style::classic());
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-"));
        assert!(text.contains("/FlateDecode"));
        // 50 × 70 mm is 141.73 × 198.43 pt.
        assert!(
            text.contains("/MediaBox [0 0 141.73"),
            "{}",
            &text[..400.min(text.len())]
        );
        assert!(text.trim_end().ends_with("%%EOF"));
    }
}
