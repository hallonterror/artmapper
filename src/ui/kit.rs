//! The look of the side panel, in the style of a design tool's inspector:
//! flat controls, quiet greys and one light accent, with every control in a
//! row of "label column + control column" so rows line up.

use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense,
    Stroke, StrokeKind, TextStyle, Ui, vec2,
};
use eframe::epaint::text::{FontData, FontDefinitions, FontTweak, VariationCoords};

/// Width of the label column.
pub const LABEL_WIDTH: f32 = 78.0;
/// Height of a control row.
pub const ROW_HEIGHT: f32 = 24.0;
const RADIUS: u8 = 3;

pub const PANEL: Color32 = Color32::from_gray(0x23);
pub const FIELD: Color32 = Color32::from_gray(0x2c);
pub const BORDER: Color32 = Color32::from_gray(0x3a);
pub const HOVER: Color32 = Color32::from_gray(0x35);
pub const ON: Color32 = Color32::from_gray(0x4a);
pub const TEXT: Color32 = Color32::from_gray(0xe6);
pub const LABEL: Color32 = Color32::from_gray(0x9a);
pub const FAINT: Color32 = Color32::from_gray(0x80);
pub const ACCENT: Color32 = Color32::from_gray(0xe6);
const SELECTION: Color32 = Color32::from_rgb(0x3d, 0x55, 0x75);

const SEMIBOLD: &str = "semibold";

/// The semibold family, for headings and the main buttons.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Installs the fonts and the theme. Dark only: the poster is the one thing
/// in the window that should draw the eye.
pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(style);
}

/// The system UI font where it can be read (San Francisco on macOS, Segoe UI
/// on Windows), with egui's own fonts behind it for anything it lacks.
fn fonts() -> FontDefinitions {
    const SYSTEM_FONTS: [&str; 2] = [
        "/System/Library/Fonts/SFNS.ttf",
        "C:\\Windows\\Fonts\\segoeui.ttf",
    ];
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut semibold = fallback.clone();
    if let Some(bytes) = SYSTEM_FONTS.iter().find_map(|p| std::fs::read(p).ok()) {
        let blob: eframe::epaint::text::Blob = Arc::new(bytes);
        fonts.font_data.insert(
            "ui".into(),
            Arc::new(FontData::from_blob(Arc::clone(&blob), 0)),
        );
        // A variable font: the same file at a heavier weight.
        let heavy = FontTweak {
            coords: VariationCoords::new([("wght", 600.0)]),
            ..Default::default()
        };
        fonts.font_data.insert(
            "ui-semibold".into(),
            Arc::new(FontData::from_blob(blob, 0).tweak(heavy)),
        );
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            family.insert(0, "ui".into());
        }
        semibold.insert(0, "ui-semibold".into());
    }
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), semibold);
    fonts
}

fn style(style: &mut egui::Style) {
    let radius = CornerRadius::same(RADIUS);
    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(15.0)),
        (TextStyle::Body, FontId::proportional(12.5)),
        (TextStyle::Button, FontId::proportional(12.5)),
        (TextStyle::Small, FontId::proportional(11.0)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();

    let s = &mut style.spacing;
    s.item_spacing = vec2(6.0, 5.0);
    s.button_padding = vec2(8.0, 3.0);
    s.interact_size = vec2(44.0, ROW_HEIGHT - 4.0);
    s.slider_rail_height = 3.0;
    s.indent = 14.0;
    s.combo_height = 400.0;
    // A scroll bar beside the controls instead of over their right edge.
    s.scroll = egui::style::ScrollStyle::solid();
    s.scroll.bar_width = 6.0;
    s.scroll.bar_inner_margin = 6.0;

    let v = &mut style.visuals;
    v.dark_mode = true;
    v.panel_fill = PANEL;
    v.window_fill = Color32::from_gray(0x29);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(5);
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = Color32::from_gray(0x28);
    v.weak_text_color = Some(FAINT);
    v.selection.bg_fill = SELECTION;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.45 };
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_gray(0x33));
    w.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_gray(0xd2));
    let states = [
        (
            &mut w.inactive,
            FIELD,
            Color32::from_gray(0x48),
            BORDER,
            TEXT,
        ),
        (
            &mut w.hovered,
            HOVER,
            Color32::from_gray(0x5a),
            Color32::from_gray(0x50),
            Color32::WHITE,
        ),
        (
            &mut w.active,
            ON,
            Color32::from_gray(0x6a),
            Color32::from_gray(0x5a),
            Color32::WHITE,
        ),
        (
            &mut w.open,
            HOVER,
            Color32::from_gray(0x5a),
            Color32::from_gray(0x50),
            Color32::WHITE,
        ),
    ];
    for (state, weak_fill, fill, stroke, text) in states {
        state.weak_bg_fill = weak_fill;
        state.bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, stroke);
        state.fg_stroke = Stroke::new(1.0, text);
        state.expansion = 0.0;
    }
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = radius;
    }
}

/// A collapsible section: a rule, then a small upper-case heading that opens
/// and closes it.
pub fn section(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(6.0);
    ui.separator();
    let id = ui.make_persistent_id(("section", title));
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::click());
    if response.clicked() {
        state.toggle(ui);
    }
    let color = if response.hovered() { TEXT } else { LABEL };
    let galley = ui
        .painter()
        .layout_no_wrap(spaced(&title.to_uppercase()), semibold(10.5), color);
    ui.painter().galley(
        rect.left_center() - vec2(0.0, galley.size().y / 2.0),
        galley,
        color,
    );
    let icon = Rect::from_center_size(rect.right_center() - vec2(6.0, 0.0), vec2(8.0, 8.0));
    chevron(ui, icon, state.openness(ui.ctx()), color);
    state.show_body_unindented(ui, |ui| {
        ui.add_space(2.0);
        add(ui);
    });
}

/// Letter-spaced text for small headings.
fn spaced(text: &str) -> String {
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i > 0 {
            out.push('\u{200A}');
        }
        out.push(c);
    }
    out
}

/// A small triangle pointing right when closed and down when open.
fn chevron(ui: &Ui, rect: Rect, openness: f32, color: Color32) {
    let angle = openness * std::f32::consts::FRAC_PI_2;
    let rot = egui::emath::Rot2::from_angle(angle);
    let c = rect.center();
    let r = rect.width() / 2.0;
    let points = [vec2(-0.5, -0.9), vec2(0.6, 0.0), vec2(-0.5, 0.9)].map(|p| c + rot * (p * r));
    ui.painter().add(egui::Shape::convex_polygon(
        points.to_vec(),
        color,
        Stroke::NONE,
    ));
}

/// A row with a label in the label column and controls after it. The
/// controls get exactly the width that is left, so nothing wraps.
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(ROW_HEIGHT);
        ui.allocate_ui_with_layout(
            vec2(LABEL_WIDTH, ROW_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_width(LABEL_WIDTH);
                ui.add(
                    egui::Label::new(RichText::new(label).color(LABEL))
                        .truncate()
                        .selectable(false),
                );
            },
        );
        add(ui)
    })
    .inner
}

/// A faint note under the controls, lined up with the control column.
pub fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.horizontal(|ui| {
        ui.add_space(LABEL_WIDTH + ui.spacing().item_spacing.x);
        ui.vertical(|ui| {
            ui.label(RichText::new(text.into()).size(11.0).color(FAINT));
        });
    });
}

/// A faint note across the whole width.
pub fn hint(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(11.0).color(FAINT));
}

/// A row of buttons of equal width where exactly one is chosen.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> egui::Response {
    let size = vec2(ui.available_width(), ROW_HEIGHT - 2.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
    let enabled = ui.is_enabled();
    let fade = |c: Color32| {
        if enabled { c } else { c.gamma_multiply(0.45) }
    };
    let painter = ui.painter().clone();
    painter.rect_filled(rect, RADIUS, FIELD);
    let cell_width = rect.width() / options.len().max(1) as f32;
    for (i, (option, name)) in options.iter().enumerate() {
        let cell = Rect::from_min_size(
            rect.min + vec2(cell_width * i as f32, 0.0),
            vec2(cell_width, rect.height()),
        );
        let cell_response = ui.interact(cell, response.id.with(i), Sense::click());
        let selected = *value == *option;
        if cell_response.clicked() && !selected {
            *value = *option;
            response.mark_changed();
        }
        cell_response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, *name)
        });
        let fill = if selected {
            Some(ON)
        } else if cell_response.hovered() {
            Some(HOVER)
        } else {
            None
        };
        if let Some(fill) = fill {
            painter.rect_filled(cell.shrink(2.0), RADIUS - 1, fade(fill));
        }
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            *name,
            FontId::proportional(12.0),
            fade(if selected { Color32::WHITE } else { LABEL }),
        );
    }
    painter.rect_stroke(
        rect,
        RADIUS,
        Stroke::new(1.0, fade(BORDER)),
        StrokeKind::Inside,
    );
    response
}

/// A slider filling the control column, with its value at the right.
pub fn slider(ui: &mut Ui, slider: egui::Slider<'_>) -> egui::Response {
    let value_width = 54.0;
    ui.spacing_mut().interact_size.x = value_width;
    ui.spacing_mut().slider_width =
        (ui.available_width() - value_width - ui.spacing().item_spacing.x).max(40.0);
    ui.add(slider)
}

/// A combo box filling the control column.
pub fn combo(id: &str, ui: &Ui, selected: impl Into<egui::WidgetText>) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .width(ui.available_width())
}

/// The main button of a section: light, full width.
pub fn primary_button(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    let text = RichText::new(text)
        .font(semibold(12.5))
        .color(Color32::from_gray(0x16));
    ui.add_enabled(
        enabled,
        egui::Button::new(text)
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .min_size(vec2(ui.available_width(), ROW_HEIGHT + 2.0)),
    )
}

/// A plain full-width button.
pub fn wide_button(ui: &mut Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(text).min_size(vec2(ui.available_width(), ROW_HEIGHT)),
    )
}

/// A spinner drawn inside the right end of `rect` (a button), so showing it
/// never moves anything.
pub fn spinner_in(ui: &Ui, rect: Rect, color: Color32) {
    let size = rect.height() - 10.0;
    let at = Rect::from_center_size(
        rect.right_center() - vec2(size / 2.0 + 8.0, 0.0),
        vec2(size, size),
    );
    egui::Spinner::new().color(color).paint_at(ui, at);
}
