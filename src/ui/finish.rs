//! Side-panel controls for the caption, border and fade.

use eframe::egui;

use crate::canvas::{BorderStyle, CaptionPlacement, PosterCanvas};
use crate::finish::{BackdropShape, Finish, LineSize, SCALE_MAX, SCALE_MIN, line_sizes};
use crate::text::fonts;
use crate::ui::kit;
use crate::units::Units;

pub fn caption_ui(ui: &mut egui::Ui, canvas: &mut PosterCanvas, finish: &mut Finish) {
    kit::row(ui, "Position", |ui| {
        kit::segmented(ui, &mut canvas.caption, &CaptionPlacement::ALL);
    });
    let caption = &mut finish.caption;
    let auto = &mut caption.auto;
    text_row(
        ui,
        "Title",
        &mut caption.title,
        &mut auto.title,
        "MINNEAPOLIS",
        "Use the city at the poster's centre",
    );
    text_row(
        ui,
        "Subtitle",
        &mut caption.subtitle,
        &mut auto.subtitle,
        "Coordinates",
        "Use the coordinates of the poster's centre",
    );
    text_row(
        ui,
        "Detail",
        &mut caption.detail,
        &mut auto.detail,
        "MINNESOTA",
        "Use the state (in the US) or country",
    );
    let fonts = fonts();
    let shown = if caption.font.is_empty() {
        format!("Default ({})", fonts.default_family())
    } else {
        caption.font.clone()
    };
    kit::row(ui, "Font", |ui| {
        kit::combo("caption-font", ui, shown).show_ui(ui, |ui| {
            ui.selectable_value(
                &mut caption.font,
                String::new(),
                format!("Default ({})", fonts.default_family()),
            );
            for family in fonts.families() {
                ui.selectable_value(&mut caption.font, family.clone(), family);
            }
        });
    });
    // Sizes as printed, measured before the sliders move this frame; a
    // moved slider draws again so they catch up.
    let sizes = line_sizes(canvas, caption);
    let unit = Units::of(ui.ctx()).paper();
    for ((label, scale), size) in [
        ("Title size", &mut caption.title_scale),
        ("Subtitle size", &mut caption.subtitle_scale),
        ("Detail size", &mut caption.detail_scale),
    ]
    .into_iter()
    .zip(sizes)
    {
        if size_slider(ui, label, scale) {
            ui.ctx().request_repaint();
        }
        if let Some(LineSize { width, cap }) = size {
            kit::note(
                ui,
                format!(
                    "{} wide, capitals {} tall",
                    unit.format(width),
                    unit.format(cap)
                ),
            );
        }
    }
}

/// Returns whether the size changed.
fn size_slider(ui: &mut egui::Ui, label: &str, scale: &mut f64) -> bool {
    kit::row(ui, label, |ui| {
        kit::slider(
            ui,
            egui::Slider::new(scale, SCALE_MIN..=SCALE_MAX)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
        )
        .changed()
    })
}

pub fn border_ui(ui: &mut egui::Ui, canvas: &mut PosterCanvas) {
    let shown = BorderStyle::ALL
        .iter()
        .find(|(b, _)| *b == canvas.border)
        .map_or("", |(_, name)| name);
    kit::row(ui, "Border", |ui| {
        kit::combo("border", ui, shown).show_ui(ui, |ui| {
            for (style, name) in BorderStyle::ALL {
                ui.selectable_value(&mut canvas.border, style, name);
            }
        });
    });
    kit::row(ui, "Margin", |ui| {
        ui.add_sized([ui.available_width(), kit::ROW_HEIGHT - 4.0], {
            let unit = Units::of(ui.ctx()).margin();
            unit.drag_value(&mut canvas.margin_mm, 0.0..=100.0 / unit.mm, 0.5 / unit.mm)
        })
        .on_hover_text("White paper around the border");
    });
}

/// Two independent fades: a narrow one around the edges and a stronger one
/// behind the caption. Sliders stay in place when a fade is off, so the
/// panel does not jump.
pub fn fade_ui(ui: &mut egui::Ui, finish: &mut Finish) {
    let percent = |v: f64, _| format!("{:.0}%", v * 100.0);
    let curve_tip = "Higher keeps the map clear longer, then fades quickly";
    let edges = &mut finish.edges;
    kit::row(ui, "Edges", |ui| {
        kit::segmented(ui, &mut edges.on, &[(false, "Off"), (true, "On")]);
    });
    ui.add_enabled_ui(edges.on, |ui| {
        kit::row(ui, "Reach", |ui| {
            kit::slider(
                ui,
                egui::Slider::new(&mut edges.reach, 0.01..=0.3).custom_formatter(percent),
            )
            .on_hover_text("How far into the map the fade goes, as a share of its short side");
        });
        kit::row(ui, "Curve", |ui| {
            kit::slider(ui, egui::Slider::new(&mut edges.curve, 0.5..=4.0))
                .on_hover_text(curve_tip);
        });
    });

    ui.add_space(6.0);
    let backdrop = &mut finish.backdrop;
    kit::row(ui, "Behind text", |ui| {
        kit::segmented(ui, &mut backdrop.shape, &BackdropShape::ALL).on_hover_text(
            "Band fades across the whole width. Glow fades around the text, \
             so the map stays visible to the sides.",
        );
    });
    ui.add_enabled_ui(backdrop.shape != BackdropShape::Off, |ui| {
        kit::row(ui, "Reach", |ui| {
            kit::slider(
                ui,
                egui::Slider::new(&mut backdrop.reach, 0.02..=0.5).custom_formatter(percent),
            )
            .on_hover_text("How far beyond the text the fade goes");
        });
        kit::row(ui, "Strength", |ui| {
            kit::slider(
                ui,
                egui::Slider::new(&mut backdrop.opacity, 0.3..=1.0).custom_formatter(percent),
            )
            .on_hover_text(
                "How much of the map it hides behind the text. Lower lets the map show through.",
            );
        });
        kit::row(ui, "Curve", |ui| {
            kit::slider(ui, egui::Slider::new(&mut backdrop.curve, 0.5..=4.0))
                .on_hover_text(curve_tip);
        });
    });
}

pub fn attribution_ui(ui: &mut egui::Ui, finish: &mut Finish) {
    kit::row(ui, "Credit", |ui| {
        ui.checkbox(&mut finish.attribution, "© OpenStreetMap")
            .on_hover_text(
                "Prints \"© OpenStreetMap contributors\" in a corner. The data licence \
                 asks for this on anything you show or share.",
            );
    });
}

/// A caption line with an "Auto" toggle. Typing turns Auto off; turning it
/// back on fills the line in from the map again.
///
/// Text fields get fixed ids. An automatic id depends on what is drawn
/// before the field, and status rows that come and go (such as "Drawing…")
/// would change it, dropping the keyboard focus after each keystroke.
fn text_row(
    ui: &mut egui::Ui,
    name: &str,
    text: &mut String,
    auto: &mut bool,
    hint: &str,
    auto_tip: &str,
) {
    // Toggle first, from the right, so the text box takes exactly what is
    // left. Asking for more than the panel has makes the panel grow.
    kit::row(ui, name, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.toggle_value(auto, "Auto").on_hover_text(auto_tip);
            let edit = ui.add(
                egui::TextEdit::singleline(text)
                    .id(egui::Id::unique(("caption", name)))
                    .hint_text(hint)
                    .desired_width(ui.available_width()),
            );
            if edit.changed() {
                *auto = false;
            }
        });
    });
}

/// "44.9778° N · 93.2650° W"
pub fn coordinates(lat: f64, lon: f64) -> String {
    format!(
        "{:.4}° {} · {:.4}° {}",
        lat.abs(),
        if lat >= 0.0 { 'N' } else { 'S' },
        lon.abs(),
        if lon >= 0.0 { 'E' } else { 'W' }
    )
}

/// A title from a place name: "Minneapolis, Hennepin County, …" → "MINNEAPOLIS".
pub fn title_from_place(name: &str) -> String {
    name.split(',').next().unwrap_or(name).trim().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The side panel is resizable and grows to fit what it holds, so a row
    /// that asks for more than the available width makes it grow on every
    /// frame. Each control must fit the width it is given.
    #[test]
    fn every_caption_line_shows_its_printed_size_in_the_chosen_units() {
        use egui_kittest::kittest::Queryable;
        let mut finish = Finish::default();
        finish.caption.auto = Default::default();
        finish.caption.title = "STOCKHOLM".into();
        finish.caption.subtitle = "GRUNDAT ÅR 1104".into();
        finish.caption.detail = "SVERIGE".into();
        let canvas = PosterCanvas::new(59.33, 18.07);
        for (units, suffix) in [(Units::Metric, " cm "), (Units::Imperial, " in ")] {
            let (mut canvas, mut finish) = (canvas.clone(), finish.clone());
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(320.0, 600.0))
                .with_accessibility_check(false)
                .build_ui(move |ui| {
                    units.publish(ui.ctx());
                    caption_ui(ui, &mut canvas, &mut finish);
                });
            harness.run_steps(2);
            let notes = std::cell::RefCell::new(Vec::new());
            let _ = harness
                .query_all_by(|node| {
                    let label = [node.label(), node.value()]
                        .into_iter()
                        .flatten()
                        .find(|l| l.contains("wide, capitals"));
                    notes.borrow_mut().extend(label);
                    false
                })
                .count();
            let mut notes = notes.into_inner();
            // A label can appear as both its node's label and value.
            notes.dedup();
            assert_eq!(notes.len(), 3, "{notes:?}");
            assert!(notes.iter().all(|n| n.contains(suffix)), "{notes:?}");
        }
    }

    #[test]
    fn caption_controls_fit_the_panel_width() {
        let ctx = egui::Context::default();
        let mut finish = Finish::default();
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        for width in [220.0, 280.0, 400.0] {
            let mut used = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.allocate_ui(egui::vec2(width, 2000.0), |ui| {
                    ui.set_max_width(width);
                    caption_ui(ui, &mut canvas, &mut finish);
                    border_ui(ui, &mut canvas);
                    fade_ui(ui, &mut finish);
                    attribution_ui(ui, &mut finish);
                    used = ui.min_rect().width();
                });
            });
            output.textures_delta.clear();
            assert!(used <= width + 0.5, "{used} > {width}");
        }
    }

    #[test]
    fn formats_coordinates_and_titles() {
        assert_eq!(coordinates(44.97781, -93.26501), "44.9778° N · 93.2650° W");
        assert_eq!(coordinates(-33.9, 151.2), "33.9000° S · 151.2000° E");
        assert_eq!(
            title_from_place("Saint Paul, Ramsey County, Minnesota, United States"),
            "SAINT PAUL"
        );
    }
}
