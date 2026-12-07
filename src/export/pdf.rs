//! PDF export: one page at true paper size, all vectors.

use std::io::Write;

use pdf_writer::types::{LineCapStyle, LineJoinStyle};
use pdf_writer::{Content, Filter, Finish, Pdf, Rect, Ref, TextStr};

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

    let raw = content.finish();
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let compressed = encoder
        .write_all(&raw)
        .and_then(|()| encoder.finish())
        .expect("writing to memory cannot fail");

    let mut pdf = Pdf::new();
    pdf.catalog(catalog).pages(pages);
    pdf.pages(pages).kids([page]).count(1);
    let mut page_writer = pdf.page(page);
    page_writer
        .media_box(Rect::new(0.0, 0.0, w * PT_PER_MM, h * PT_PER_MM))
        .parent(pages)
        .contents(contents);
    page_writer.finish();
    pdf.stream(contents, &compressed)
        .filter(Filter::FlateDecode);
    pdf.document_info(info)
        .title(TextStr("Map poster"))
        .subject(TextStr("Map data © OpenStreetMap contributors"))
        .creator(TextStr("ArtMapper"));
    pdf.finish()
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
