//! Side-panel controls for the poster style: presets, layer visibility,
//! colours and line widths.

use eframe::egui;

use crate::osm::{Layer, RoadClass};
use crate::style::{LayerStyle, Preset, Rgb, Style};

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
    egui::ComboBox::from_label("Preset")
        .selected_text(current.map_or("Custom", Preset::name))
        .height(400.0)
        .show_ui(ui, |ui| {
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
    if let Some(preset) = current {
        ui.weak(preset.description());
    } else {
        ui.weak("Changed from a preset. Pick one to start over.");
    }

    egui::CollapsingHeader::new("Colours and layers")
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                color_button(ui, &mut style.background);
                ui.label("Paper");
                color_button(ui, &mut style.ink);
                ui.label("Text and border");
            });
            for (heading, layers) in GROUPS {
                ui.add_space(4.0);
                ui.strong(heading);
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

fn layer_row(ui: &mut egui::Ui, layer: Layer, style: &mut LayerStyle) {
    ui.checkbox(&mut style.visible, layer.label());
    if !style.visible {
        return;
    }
    ui.indent(layer.key(), |ui| {
        ui.horizontal(|ui| {
            if layer.is_area() {
                optional_color(ui, "Fill", &mut style.fill, Rgb::gray(220));
                optional_color(ui, "Outline", &mut style.stroke, Rgb::gray(40));
                if style.stroke.is_some() {
                    width_value(ui, &mut style.width_mm);
                }
            } else {
                let color = style.stroke.get_or_insert(Rgb::gray(20));
                color_button(ui, color);
                width_value(ui, &mut style.width_mm);
            }
        });
    });
}

/// A checkbox that turns a colour on or off, with a colour button when on.
fn optional_color(ui: &mut egui::Ui, label: &str, color: &mut Option<Rgb>, default: Rgb) {
    let mut enabled = color.is_some();
    if ui.checkbox(&mut enabled, label).changed() {
        *color = enabled.then_some(default);
    }
    if let Some(color) = color {
        color_button(ui, color);
    }
}

fn color_button(ui: &mut egui::Ui, color: &mut Rgb) {
    let mut srgb = [color.0, color.1, color.2];
    if ui.color_edit_button_srgb(&mut srgb).changed() {
        *color = Rgb(srgb[0], srgb[1], srgb[2]);
    }
}

fn width_value(ui: &mut egui::Ui, width_mm: &mut f32) {
    ui.add(
        egui::DragValue::new(width_mm)
            .range(0.02..=3.0)
            .speed(0.005)
            .max_decimals(2)
            .suffix(" mm"),
    )
    .on_hover_text("Line width on paper");
}
