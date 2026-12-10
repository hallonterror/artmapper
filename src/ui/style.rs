//! Side-panel controls for the poster style: presets, layer visibility,
//! colours and line widths.

use eframe::egui;

use crate::osm::{Layer, RoadClass};
use crate::style::{LayerStyle, Preset, Rgb, Style};
use crate::ui::kit;
use crate::units::Units;

/// Layers in the order they are listed in the panel, grouped by heading.
const GROUPS: [(&str, &[Layer]); 4] = [
    ("Water", &[Layer::WaterArea, Layer::Waterway]),
    ("Land", &[Layer::Park, Layer::BuiltUp]),
    (
        "Roads",
        &[
            Layer::Road(RoadClass::Motorway),
            Layer::Road(RoadClass::Primary),
            Layer::Road(RoadClass::Secondary),
            Layer::Road(RoadClass::Tertiary),
            Layer::Road(RoadClass::Residential),
            Layer::Road(RoadClass::Service),
            Layer::Road(RoadClass::Path),
        ],
    ),
    ("Other", &[Layer::Railway]),
];

/// Shows the style controls. Changes are made directly on `style`. The
/// preset list is always shown; colours and per-layer settings are folded
/// away until wanted.
pub fn style_ui(ui: &mut egui::Ui, style: &mut Style) {
    let current = Preset::ALL.into_iter().find(|p| p.style() == *style);
    kit::row(ui, "Preset", |ui| {
        kit::combo("style-preset", ui, current.map_or("Custom", Preset::name)).show_ui(ui, |ui| {
            for preset in Preset::ALL {
                ui.horizontal(|ui| {
                    swatch(ui, preset);
                    if ui
                        .selectable_label(current == Some(preset), preset.name())
                        .on_hover_text(preset.description())
                        .clicked()
                    {
                        *style = preset.style();
                    }
                });
            }
        });
    });
    kit::note(
        ui,
        current.map_or(
            "Changed from a preset. Pick one to start over.",
            Preset::description,
        ),
    );

    ui.add_space(2.0);
    egui::CollapsingHeader::new(egui::RichText::new("Colours and layers").color(kit::LABEL))
        .id_salt("colours-and-layers")
        .default_open(false)
        .show_unindented(ui, |ui| {
            kit::row(ui, "Paper", |ui| color_button(ui, &mut style.background));
            kit::row(ui, "Text, border", |ui| color_button(ui, &mut style.ink));
            for (heading, layers) in GROUPS {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(heading)
                        .font(kit::semibold(11.5))
                        .color(kit::LABEL),
                );
                for &layer in layers {
                    if let Some(layer_style) = style.layers.get_mut(&layer) {
                        layer_row(ui, layer, layer_style);
                    }
                }
            }
        });
}

/// Three small squares: the preset's paper, its ink and its main fill.
fn swatch(ui: &mut egui::Ui, preset: Preset) {
    let style = preset.style();
    let accent = [Layer::WaterArea, Layer::Park, Layer::BuiltUp]
        .into_iter()
        .filter_map(|l| {
            style
                .layers
                .get(&l)
                .filter(|s| s.visible)
                .and_then(|s| s.fill)
        })
        .find(|c| *c != style.background)
        .unwrap_or(style.ink);
    let size = egui::vec2(11.0, 11.0);
    for c in [style.background, style.ink, accent] {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 2.0, egui::Color32::from_rgb(c.0, c.1, c.2));
        ui.painter().rect_stroke(
            rect,
            2.0,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
    }
}

/// Right-click menu with a visibility checkbox per layer.
pub fn layer_toggle_menu(ui: &mut egui::Ui, style: &mut Style) {
    for (index, (heading, layers)) in GROUPS.iter().enumerate() {
        if index > 0 {
            ui.separator();
        }
        ui.weak(*heading);
        for layer in *layers {
            if let Some(layer_style) = style.layers.get_mut(layer) {
                ui.checkbox(&mut layer_style.visible, layer.label());
            }
        }
    }
}

/// A layer: its visibility and name on the left, its colours and line
/// width lined up on the right.
///
/// The controls are laid out first, from the right, and the name gets what
/// is left, shortened with "…" if need be. Laid out the other way round, a
/// long name pushes the controls over itself in a narrow panel. Returns
/// where the name and the controls went.
fn layer_row(ui: &mut egui::Ui, layer: Layer, style: &mut LayerStyle) -> (egui::Rect, egui::Rect) {
    ui.horizontal(|ui| {
        ui.set_min_height(kit::ROW_HEIGHT);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Narrow swatches, so the name keeps room in a narrow panel.
            ui.spacing_mut().interact_size.x = SWATCH_WIDTH;
            let start = ui.cursor().max.x;
            if style.visible {
                if layer.is_area() {
                    if style.stroke.is_some() {
                        width_value(ui, &mut style.width_mm);
                    } else {
                        // Keep the colour columns in place.
                        ui.add_space(WIDTH_FIELD + ui.spacing().item_spacing.x);
                    }
                    optional_color(ui, "Outline", &mut style.stroke, Rgb::gray(40));
                    optional_color(ui, "Fill", &mut style.fill, Rgb::gray(220));
                } else {
                    width_value(ui, &mut style.width_mm);
                    let color = style.stroke.get_or_insert(Rgb::gray(20));
                    color_button(ui, color);
                }
            }
            let controls =
                egui::Rect::from_x_y_ranges(ui.cursor().max.x..=start, ui.min_rect().y_range());
            let name = ui
                .with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    ui.checkbox(&mut style.visible, layer.label())
                        .on_hover_text(layer.label())
                        .rect
                })
                .inner;
            (name, controls)
        })
        .inner
    })
    .inner
}

/// A colour swatch that can be turned off; hover says what it is.
fn optional_color(ui: &mut egui::Ui, label: &str, color: &mut Option<Rgb>, default: Rgb) {
    let mut enabled = color.is_some();
    if let Some(color) = color {
        ui.scope(|ui| {
            color_button(ui, color);
        })
        .response
        .on_hover_text(label);
    }
    if ui
        .checkbox(&mut enabled, "")
        .on_hover_text(format!("{label} on or off"))
        .changed()
    {
        *color = enabled.then_some(default);
    }
}

fn color_button(ui: &mut egui::Ui, color: &mut Rgb) {
    let mut srgb = [color.0, color.1, color.2];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        *color = Rgb(srgb[0], srgb[1], srgb[2]);
    }
}

const WIDTH_FIELD: f32 = 62.0;
const SWATCH_WIDTH: f32 = 28.0;

fn width_value(ui: &mut egui::Ui, width_mm: &mut f32) {
    let unit = Units::of(ui.ctx()).line();
    let mut mm = f64::from(*width_mm);
    let response = ui
        .add_sized(
            [WIDTH_FIELD, kit::ROW_HEIGHT - 4.0],
            unit.drag_value(&mut mm, 0.02 / unit.mm..=3.0 / unit.mm, 0.005 / unit.mm),
        )
        .on_hover_text("Line width on paper");
    if response.changed() {
        *width_mm = mm as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A layer's name must never run under its colour controls, however
    /// narrow the panel, with every control showing.
    #[test]
    fn layer_names_stay_clear_of_the_controls() {
        let ctx = egui::Context::default();
        crate::ui::kit::apply(&ctx);
        let mut style = Preset::Classic.style();
        for layer_style in style.layers.values_mut() {
            layer_style.visible = true;
            layer_style.fill.get_or_insert(Rgb::gray(200));
            layer_style.stroke.get_or_insert(Rgb::gray(40));
        }
        // The narrowest panel (280) leaves about 240 for its contents.
        for width in [240.0, 280.0, 360.0] {
            let mut rows = Vec::new();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.allocate_ui(egui::vec2(width, 2000.0), |ui| {
                    ui.set_max_width(width);
                    for (layer, layer_style) in style.layers.iter_mut() {
                        rows.push((*layer, layer_row(ui, *layer, layer_style)));
                    }
                });
            });
            output.textures_delta.clear();
            for (layer, (name, controls)) in rows {
                assert!(
                    controls.left() >= 0.0,
                    "{} at {width}: controls overflow",
                    layer.label()
                );
                assert!(
                    name.right() <= controls.left() + 0.5,
                    "{} at {width}: name ends at {}, controls start at {}",
                    layer.label(),
                    name.right(),
                    controls.left()
                );
            }
        }
    }
}
