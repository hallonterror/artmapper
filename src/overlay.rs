//! Drawing the poster canvas frame on top of the map.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use walkers::{Projector, lat_lon};

use crate::canvas::PosterCanvas;

/// Where the canvas is on screen.
pub fn canvas_screen_rect(projector: &Projector, canvas: &PosterCanvas) -> Rect {
    let b = canvas.bounds();
    let north_west = projector.project(lat_lon(b.north, b.west)).to_pos2();
    let south_east = projector.project(lat_lon(b.south, b.east)).to_pos2();
    Rect::from_two_pos(north_west, south_east)
}

/// Shades the map outside the frame and outlines the frame.
pub fn paint_frame(ui: &egui::Ui, map_rect: Rect, frame: Rect, label: &str, active: bool) {
    let painter = ui.painter().with_clip_rect(map_rect);
    let shade = Color32::from_black_alpha(110);
    for outside in outside_rects(map_rect, frame) {
        painter.rect_filled(outside, 0.0, shade);
    }

    let color = if active {
        Color32::from_rgb(0, 110, 220)
    } else {
        Color32::from_gray(20)
    };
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
    fn frame_off_screen_shades_whole_map() {
        let outer = Rect::from_min_max(Pos2::ZERO, Pos2::new(100.0, 80.0));
        let inner = Rect::from_min_max(Pos2::new(200.0, 200.0), Pos2::new(300.0, 300.0));
        assert_eq!(outside_rects(outer, inner), vec![outer]);
    }
}
