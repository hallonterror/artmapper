//! How each layer is drawn. Line widths are in paper millimetres, so a poster
//! looks the same whatever area it covers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::osm::{Layer, RoadClass};

/// A colour, stored in project files as `"#rrggbb"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Rgb(pub u8, pub u8, pub u8);

impl From<Rgb> for String {
    fn from(c: Rgb) -> Self {
        format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
    }
}

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let hex = text.strip_prefix('#').unwrap_or(&text);
        let channel = |i: usize| {
            hex.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("invalid colour \"{text}\""))
        };
        if hex.len() != 6 {
            return Err(format!("invalid colour \"{text}\""));
        }
        Ok(Rgb(channel(0)?, channel(2)?, channel(4)?))
    }
}

impl Rgb {
    pub const WHITE: Rgb = Rgb(255, 255, 255);

    pub fn gray(level: u8) -> Self {
        Rgb(level, level, level)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerStyle {
    pub visible: bool,
    pub fill: Option<Rgb>,
    pub stroke: Option<Rgb>,
    pub width_mm: f32,
}

impl LayerStyle {
    fn line(color: Rgb, width_mm: f32) -> Self {
        Self {
            visible: true,
            fill: None,
            stroke: Some(color),
            width_mm,
        }
    }

    fn area(fill: Rgb) -> Self {
        Self {
            visible: true,
            fill: Some(fill),
            stroke: None,
            width_mm: 0.0,
        }
    }

    fn hidden(mut self) -> Self {
        self.visible = false;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub background: Rgb,
    /// Colour of the caption text and border lines.
    #[serde(default = "default_ink")]
    pub ink: Rgb,
    pub layers: BTreeMap<Layer, LayerStyle>,
}

fn default_ink() -> Rgb {
    Rgb::gray(20)
}

/// Layers from bottom to top. Heavier roads are drawn over lighter ones.
pub const DRAW_ORDER: [Layer; 12] = [
    Layer::BuiltUp,
    Layer::Park,
    Layer::WaterArea,
    Layer::Waterway,
    Layer::Road(RoadClass::Path),
    Layer::Road(RoadClass::Service),
    Layer::Railway,
    Layer::Road(RoadClass::Residential),
    Layer::Road(RoadClass::Tertiary),
    Layer::Road(RoadClass::Secondary),
    Layer::Road(RoadClass::Primary),
    Layer::Road(RoadClass::Motorway),
];

/// Built-in starting points for a style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Classic,
    Night,
    Ink,
    Blocks,
}

impl Preset {
    pub const ALL: [Preset; 4] = [Preset::Classic, Preset::Night, Preset::Ink, Preset::Blocks];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Classic => "Classic",
            Preset::Night => "White on black",
            Preset::Ink => "Ink on cream",
            Preset::Blocks => "Built-up blocks",
        }
    }

    pub fn style(self) -> Style {
        match self {
            Preset::Classic => Style::lines(Rgb::WHITE, Rgb::gray(20)),
            Preset::Night => Style::lines(Rgb(18, 20, 24), Rgb::gray(235)),
            Preset::Ink => Style::lines(Rgb(244, 239, 228), Rgb(30, 40, 58)),
            Preset::Blocks => Style::blocks(),
        }
    }
}

impl Style {
    /// Black lines on white, after the Stockholm reference poster.
    pub fn classic() -> Self {
        Preset::Classic.style()
    }

    /// Lines only, as on the reference poster: no fills, water shown only by
    /// its shoreline, a clear hierarchy of road widths. Minor lines are mixed
    /// a little toward the paper colour so they read lighter.
    fn lines(paper: Rgb, ink: Rgb) -> Self {
        let soft = |amount: f32| mix(ink, paper, amount);
        let road = |class, width| (Layer::Road(class), LayerStyle::line(ink, width));
        let layers = BTreeMap::from([
            (
                Layer::BuiltUp,
                LayerStyle::area(mix(paper, ink, 0.12)).hidden(),
            ),
            (
                Layer::Park,
                LayerStyle::area(mix(paper, ink, 0.06)).hidden(),
            ),
            (
                Layer::WaterArea,
                LayerStyle {
                    visible: true,
                    fill: None,
                    stroke: Some(soft(0.1)),
                    width_mm: 0.12,
                },
            ),
            (Layer::Waterway, LayerStyle::line(soft(0.1), 0.14)),
            road(RoadClass::Motorway, 0.55),
            road(RoadClass::Primary, 0.42),
            road(RoadClass::Secondary, 0.34),
            road(RoadClass::Tertiary, 0.27),
            road(RoadClass::Residential, 0.17),
            (
                Layer::Road(RoadClass::Service),
                LayerStyle::line(soft(0.2), 0.11),
            ),
            (
                Layer::Road(RoadClass::Path),
                LayerStyle::line(soft(0.4), 0.08),
            ),
            (Layer::Railway, LayerStyle::line(soft(0.25), 0.14)),
        ]);
        Self {
            background: paper,
            ink,
            layers,
        }
    }

    /// Grey built-up blocks and filled water under thin black streets, for a
    /// calmer look where the city reads as shapes instead of a line mesh.
    fn blocks() -> Self {
        let mut style = Self::lines(Rgb::WHITE, Rgb::gray(25));
        let set = |style: &mut Style, layer, f: &dyn Fn(&mut LayerStyle)| {
            if let Some(s) = style.layers.get_mut(&layer) {
                f(s);
            }
        };
        set(&mut style, Layer::BuiltUp, &|s| {
            s.visible = true;
            s.fill = Some(Rgb::gray(222));
        });
        set(&mut style, Layer::Park, &|s| {
            s.visible = true;
            s.fill = Some(Rgb::gray(240));
        });
        set(&mut style, Layer::WaterArea, &|s| {
            s.fill = Some(Rgb::gray(150));
            s.stroke = None;
        });
        set(&mut style, Layer::Road(RoadClass::Path), &|s| {
            s.visible = false
        });
        set(&mut style, Layer::Road(RoadClass::Service), &|s| {
            s.visible = false
        });
        for class in [RoadClass::Residential, RoadClass::Tertiary] {
            set(&mut style, Layer::Road(class), &|s| s.width_mm *= 0.8);
        }
        style
    }
}

/// Moves `from` toward `to` by `amount` (0 to 1).
fn mix(from: Rgb, to: Rgb, amount: f32) -> Rgb {
    let lerp = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * amount).round() as u8;
    Rgb(lerp(from.0, to.0), lerp(from.1, to.1), lerp(from.2, to.2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_styles_every_layer_in_draw_order() {
        let style = Style::classic();
        for layer in DRAW_ORDER {
            assert!(style.layers.contains_key(&layer), "{layer:?}");
        }
        assert_eq!(style.layers.len(), DRAW_ORDER.len());
    }

    #[test]
    fn every_preset_styles_every_layer() {
        for preset in Preset::ALL {
            assert_eq!(preset.style().layers.len(), DRAW_ORDER.len(), "{preset:?}");
        }
    }

    #[test]
    fn style_round_trips_through_json() {
        let style = Preset::Ink.style();
        let json = serde_json::to_string_pretty(&style).unwrap();
        assert!(json.contains("\"road.motorway\""), "{json}");
        assert!(json.contains("\"#f4efe4\""), "{json}");
        let back: Style = serde_json::from_str(&json).unwrap();
        assert_eq!(back, style);
    }

    #[test]
    fn rejects_bad_colours() {
        assert!(Rgb::try_from("#12345".to_string()).is_err());
        assert!(Rgb::try_from("#zz0000".to_string()).is_err());
        assert_eq!(Rgb::try_from("ff8000".to_string()), Ok(Rgb(255, 128, 0)));
    }

    #[test]
    fn classic_roads_get_lighter_down_the_hierarchy() {
        let style = Style::classic();
        let widths: Vec<f32> = RoadClass::ALL
            .iter()
            .map(|&c| style.layers[&Layer::Road(c)].width_mm)
            .collect();
        assert!(widths.windows(2).all(|w| w[0] > w[1]), "{widths:?}");
    }
}
