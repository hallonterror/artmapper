//! Drawing the poster canvas frame, and the finished poster layout, on top
//! of the map.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};

use crate::canvas::PosterCanvas;
use crate::finish::{Finish, decorations};
use crate::render::Painter;
use crate::scene::Scene;
use crate::style::Style;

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

/// Shades the map outside the frame, outlines the frame and labels it.
pub fn paint_frame(ui: &egui::Ui, map_rect: Rect, frame: Rect, label: &str) {
    let painter = ui.painter().with_clip_rect(map_rect);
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

/// What the overlay image depends on. Panning and zooming do not change it.
#[derive(Clone, PartialEq)]
struct OverlayKey {
    paper: (f64, f64),
    caption: crate::canvas::CaptionPlacement,
    border: crate::canvas::BorderStyle,
    margin_mm: f64,
    background: crate::style::Rgb,
    ink: crate::style::Rgb,
    finish: Finish,
    size: [usize; 2],
}

/// The poster's paper, border, caption and fade, with the map area clear,
/// drawn over the live map so the frame shows the finished layout.
#[derive(Default)]
pub struct FrameOverlay {
    key: Option<OverlayKey>,
    texture: Option<egui::TextureHandle>,
}

impl FrameOverlay {
    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        frame: Rect,
        canvas: &PosterCanvas,
        style: &Style,
        finish: &Finish,
    ) {
        let ppp = ui.ctx().pixels_per_point();
        let size = [
            (frame.width() * ppp).round().max(1.0) as usize,
            (frame.height() * ppp).round().max(1.0) as usize,
        ];
        let key = OverlayKey {
            paper: (canvas.width_mm, canvas.height_mm),
            caption: canvas.caption,
            border: canvas.border,
            margin_mm: canvas.margin_mm,
            background: style.background,
            ink: style.ink,
            finish: finish.clone(),
            size,
        };
        if self.key.as_ref() != Some(&key) {
            let scene = Scene::empty(canvas).finished(decorations(canvas, style, finish));
            let px_per_mm = size[0] as f32 / canvas.width_mm as f32;
            if let Some(pixmap) = Painter::overlay(&scene, style).render_rows(
                px_per_mm,
                0,
                size[0] as u32,
                size[1] as u32,
            ) {
                let image = egui::ColorImage::from_rgba_premultiplied(size, pixmap.data());
                match &mut self.texture {
                    Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                    None => {
                        self.texture = Some(ui.ctx().load_texture(
                            "frame-overlay",
                            image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            }
            self.key = Some(key);
        }
        if let Some(texture) = &self.texture {
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            ui.painter().image(texture.id(), frame, uv, Color32::WHITE);
        }
    }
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
    fn frame_off_screen_shades_whole_map() {
        let outer = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 80.0));
        let inner = Rect::from_min_max(Pos2::new(200.0, 200.0), Pos2::new(300.0, 300.0));
        assert_eq!(outside_rects(outer, inner), vec![outer]);
    }
}
