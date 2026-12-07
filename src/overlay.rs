//! Drawing the poster canvas frame on top of the map.

use eframe::egui::{self, Color32, Mesh, Pos2, Rect, Stroke};

use crate::canvas::{CAPTION_FRACTION, CaptionPlacement};

/// Space kept free around the frame so the area outside it stays visible.
const FRAME_MARGIN: f32 = 48.0;
/// Extra room above the frame for its label.
const LABEL_ROOM: f32 = 22.0;

/// Places a frame with the paper's aspect ratio in the middle of the map view.
pub fn frame_layout(map_rect: Rect, width_mm: f64, height_mm: f64) -> Rect {
    let available = Rect::from_min_max(
        map_rect.min + egui::vec2(FRAME_MARGIN, FRAME_MARGIN + LABEL_ROOM),
        map_rect.max - egui::vec2(FRAME_MARGIN, FRAME_MARGIN),
    );
    let aspect = (width_mm / height_mm) as f32;
    let (mut w, mut h) = (available.width().max(1.0), available.height().max(1.0));
    if w / h > aspect {
        w = h * aspect;
    } else {
        h = w / aspect;
    }
    // Keep the frame centered on the map view, so the view center is the poster center.
    Rect::from_center_size(map_rect.center(), egui::vec2(w, h))
}

/// Shades the map outside the frame, marks the caption area and outlines the frame.
pub fn paint_frame(
    ui: &egui::Ui,
    map_rect: Rect,
    frame: Rect,
    caption: CaptionPlacement,
    label: &str,
) {
    let painter = ui.painter().with_clip_rect(map_rect);
    paint_caption_band(&painter, frame, caption);

    let shade = Color32::from_black_alpha(110);
    for outside in outside_rects(map_rect, frame) {
        painter.rect_filled(outside, 0.0, shade);
    }

    let color = Color32::from_gray(20);
    painter.rect_stroke(
        frame,
        0.0,
        Stroke::new(2.0, color),
        egui::StrokeKind::Outside,
    );

    let font = egui::FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    let pos = frame.left_top() - egui::vec2(-1.0, galley.size().y + 6.0);
    let bg = Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(5.0, 2.0));
    painter.rect_filled(bg, 2.0, color);
    painter.galley(pos, galley, Color32::WHITE);
}

/// Where the caption sits inside the frame.
pub fn caption_band(frame: Rect, caption: CaptionPlacement) -> Rect {
    let height = frame.height() * CAPTION_FRACTION as f32;
    match caption {
        CaptionPlacement::Above => {
            Rect::from_min_max(frame.min, Pos2::new(frame.max.x, frame.min.y + height))
        }
        CaptionPlacement::Below | CaptionPlacement::OnMap => {
            Rect::from_min_max(Pos2::new(frame.min.x, frame.max.y - height), frame.max)
        }
    }
}

/// Paper-white band with placeholder lines for the title and subtitle.
/// On the map, the band fades in so the map shows it will fade behind the text.
fn paint_caption_band(painter: &egui::Painter, frame: Rect, caption: CaptionPlacement) {
    let band = caption_band(frame, caption);
    match caption {
        CaptionPlacement::Below | CaptionPlacement::Above => {
            painter.rect_filled(band, 0.0, Color32::from_gray(250));
        }
        CaptionPlacement::OnMap => {
            let veil = Color32::from_white_alpha(225);
            let fade = Rect::from_min_max(
                Pos2::new(band.min.x, band.min.y - band.height() * 0.6),
                Pos2::new(band.max.x, band.min.y),
            );
            painter.add(vertical_gradient(fade, Color32::TRANSPARENT, veil));
            painter.rect_filled(band, 0.0, veil);
        }
    }

    let placeholder = Color32::from_gray(170);
    let title = Rect::from_center_size(
        band.center() - egui::vec2(0.0, band.height() * 0.12),
        egui::vec2(frame.width() * 0.5, band.height() * 0.2),
    );
    let subtitle = Rect::from_center_size(
        band.center() + egui::vec2(0.0, band.height() * 0.2),
        egui::vec2(frame.width() * 0.25, band.height() * 0.07),
    );
    painter.rect_filled(title, 2.0, placeholder);
    painter.rect_filled(subtitle, 1.0, placeholder);
}

fn vertical_gradient(rect: Rect, top: Color32, bottom: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    mesh
}

/// The parts of `outer` not covered by `inner`, as up to four rectangles.
fn outside_rects(outer: Rect, inner: Rect) -> Vec<Rect> {
    let inner = inner.intersect(outer);
    if !inner.is_positive() {
        return vec![outer];
    }
    [
        Rect::from_min_max(outer.min, Pos2::new(outer.max.x, inner.min.y)),
        Rect::from_min_max(Pos2::new(outer.min.x, inner.max.y), outer.max),
        Rect::from_min_max(
            Pos2::new(outer.min.x, inner.min.y),
            Pos2::new(inner.min.x, inner.max.y),
        ),
        Rect::from_min_max(
            Pos2::new(inner.max.x, inner.min.y),
            Pos2::new(outer.max.x, inner.max.y),
        ),
    ]
    .into_iter()
    .filter(|r| r.is_positive())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(rects: &[Rect]) -> f32 {
        rects.iter().map(|r| r.area()).sum()
    }

    #[test]
    fn outside_rects_cover_everything_but_the_frame() {
        let outer = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 80.0));
        let inner = Rect::from_min_max(Pos2::new(20.0, 10.0), Pos2::new(70.0, 60.0));
        let rects = outside_rects(outer, inner);
        assert_eq!(area(&rects), outer.area() - inner.area());
    }

    #[test]
    fn frame_keeps_paper_aspect_and_stays_centered() {
        let map = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 800.0));
        let frame = frame_layout(map, 500.0, 700.0);
        assert!((frame.width() / frame.height() - 500.0 / 700.0).abs() < 1e-4);
        assert_eq!(frame.center(), map.center());
        assert!(map.shrink(FRAME_MARGIN - 0.01).contains_rect(frame));
    }

    #[test]
    fn caption_band_is_at_the_chosen_edge() {
        let frame = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 200.0));
        let below = caption_band(frame, CaptionPlacement::Below);
        let above = caption_band(frame, CaptionPlacement::Above);
        assert_eq!(below.max, frame.max);
        assert_eq!(above.min, frame.min);
        assert!((below.height() - 30.0).abs() < 1e-4);
    }

    #[test]
    fn frame_off_screen_shades_whole_map() {
        let outer = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 80.0));
        let inner = Rect::from_min_max(Pos2::new(200.0, 200.0), Pos2::new(300.0, 300.0));
        assert_eq!(outside_rects(outer, inner), vec![outer]);
    }
}
