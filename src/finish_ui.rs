//! Side-panel controls for the caption, border and fade.

use eframe::egui;

use crate::canvas::{BorderStyle, PosterCanvas};
use crate::finish::{BackdropShape, Finish};
use crate::text::fonts;

pub fn caption_ui(ui: &mut egui::Ui, finish: &mut Finish) {
    let caption = &mut finish.caption;
    let auto = &mut caption.auto;
    text_row(
        ui,
        "Title",
        &mut caption.title,
        &mut auto.title,
        "Title, e.g. MINNEAPOLIS",
        "Use the city at the poster's centre",
    );
    text_row(
        ui,
        "Subtitle",
        &mut caption.subtitle,
        &mut auto.subtitle,
        "Subtitle, e.g. coordinates",
        "Use the coordinates of the poster's centre",
    );
    text_row(
        ui,
        "Detail",
        &mut caption.detail,
        &mut auto.detail,
        "Detail, e.g. MINNESOTA",
        "Use the state (in the US) or country",
    );
    let fonts = fonts();
    let shown = if caption.font.is_empty() {
        format!("Default ({})", fonts.default_family())
    } else {
        caption.font.clone()
    };
    egui::ComboBox::from_label("Font")
        .selected_text(shown)
        .height(400.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut caption.font,
                String::new(),
                format!("Default ({})", fonts.default_family()),
            );
            for family in fonts.families() {
                ui.selectable_value(&mut caption.font, family.clone(), family);
            }
        });
    ui.add(
        egui::Slider::new(&mut caption.title_scale, 0.5..=1.5)
            .text("Title size")
            .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
    );
}

pub fn border_ui(ui: &mut egui::Ui, canvas: &mut PosterCanvas) {
    egui::ComboBox::from_label("Border")
        .selected_text(
            BorderStyle::ALL
                .iter()
                .find(|(b, _)| *b == canvas.border)
                .map_or("", |(_, name)| name),
        )
        .show_ui(ui, |ui| {
            for (style, name) in BorderStyle::ALL {
                ui.selectable_value(&mut canvas.border, style, name);
            }
        });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut canvas.margin_mm)
                .range(0.0..=100.0)
                .speed(0.5)
                .max_decimals(0)
                .suffix(" mm"),
        );
        ui.label("White margin");
    });
}

/// Two independent fades: a narrow one around the edges and a stronger one
/// behind the caption. Sliders stay in place when a fade is off, so the
/// panel does not jump.
pub fn fade_ui(ui: &mut egui::Ui, finish: &mut Finish) {
    let percent = |v: f64, _| format!("{:.0}%", v * 100.0);
    let edges = &mut finish.edges;
    ui.checkbox(&mut edges.on, "Fade the edges");
    ui.add_enabled_ui(edges.on, |ui| {
        ui.add(
            egui::Slider::new(&mut edges.reach, 0.01..=0.3)
                .text("Reach")
                .custom_formatter(percent),
        )
        .on_hover_text("How far into the map the fade goes, as a share of its short side");
        ui.add(egui::Slider::new(&mut edges.curve, 0.5..=4.0).text("Curve"))
            .on_hover_text("Higher keeps the map clear longer, then fades quickly");
    });

    ui.add_space(4.0);
    let backdrop = &mut finish.backdrop;
    ui.horizontal_wrapped(|ui| {
        ui.label("Behind caption");
        for (shape, name) in BackdropShape::ALL {
            ui.selectable_value(&mut backdrop.shape, shape, name);
        }
    })
    .response
    .on_hover_text(
        "Band fades across the whole width. Glow fades around the text, \
         so the map stays visible to the sides.",
    );
    ui.add_enabled_ui(backdrop.shape != BackdropShape::Off, |ui| {
        ui.add(
            egui::Slider::new(&mut backdrop.reach, 0.02..=0.5)
                .text("Reach")
                .custom_formatter(percent),
        )
        .on_hover_text("How far beyond the text the fade goes");
        ui.add(
            egui::Slider::new(&mut backdrop.opacity, 0.3..=1.0)
                .text("Strength")
                .custom_formatter(percent),
        )
        .on_hover_text(
            "How much of the map it hides behind the text. Lower lets the map show through.",
        );
        ui.add(egui::Slider::new(&mut backdrop.curve, 0.5..=4.0).text("Curve"))
            .on_hover_text("Higher keeps the map clear longer, then fades quickly");
    });
}

pub fn attribution_ui(ui: &mut egui::Ui, finish: &mut Finish) {
    ui.checkbox(&mut finish.attribution, "Credit OpenStreetMap")
        .on_hover_text(
            "Prints \"© OpenStreetMap contributors\" in a corner. The data licence \
             asks for this on anything you show or share.",
        );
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
    ui.horizontal(|ui| {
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
    fn caption_controls_fit_the_panel_width() {
        let ctx = egui::Context::default();
        let mut finish = Finish::default();
        let mut canvas = PosterCanvas::new(45.0, -93.0);
        for width in [220.0, 280.0, 400.0] {
            let mut used = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.allocate_ui(egui::vec2(width, 2000.0), |ui| {
                    ui.set_max_width(width);
                    caption_ui(ui, &mut finish);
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
