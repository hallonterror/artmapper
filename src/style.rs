//! How each layer is drawn. Line widths are in paper millimetres, so a poster
//! looks the same whatever area it covers.

use std::collections::BTreeMap;

use crate::osm::{Layer, RoadClass};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const WHITE: Rgb = Rgb(255, 255, 255);

    pub fn gray(level: u8) -> Self {
        Rgb(level, level, level)
    }
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub background: Rgb,
    pub layers: BTreeMap<Layer, LayerStyle>,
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

impl Style {
    /// Black lines on white, after the Stockholm reference poster: no fills,
    /// water shown only by its shoreline, a clear hierarchy of road widths.
    pub fn classic() -> Self {
        let ink = Rgb::gray(20);
        let road = |class, width| (Layer::Road(class), LayerStyle::line(ink, width));
        let layers = BTreeMap::from([
            (Layer::BuiltUp, LayerStyle::area(Rgb::gray(228)).hidden()),
            (Layer::Park, LayerStyle::area(Rgb::gray(240)).hidden()),
            (
                Layer::WaterArea,
                LayerStyle {
                    visible: true,
                    fill: None,
                    stroke: Some(Rgb::gray(40)),
                    width_mm: 0.12,
                },
            ),
            (Layer::Waterway, LayerStyle::line(Rgb::gray(40), 0.14)),
            road(RoadClass::Motorway, 0.55),
            road(RoadClass::Primary, 0.42),
            road(RoadClass::Secondary, 0.34),
            road(RoadClass::Tertiary, 0.27),
            road(RoadClass::Residential, 0.17),
            (
                Layer::Road(RoadClass::Service),
                LayerStyle::line(Rgb::gray(60), 0.11),
            ),
            (
                Layer::Road(RoadClass::Path),
                LayerStyle::line(Rgb::gray(110), 0.08),
            ),
            (Layer::Railway, LayerStyle::line(Rgb::gray(70), 0.14)),
        ]);
        Self {
            background: Rgb::WHITE,
            layers,
        }
    }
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
    fn classic_roads_get_lighter_down_the_hierarchy() {
        let style = Style::classic();
        let widths: Vec<f32> = RoadClass::ALL
            .iter()
            .map(|&c| style.layers[&Layer::Road(c)].width_mm)
            .collect();
        assert!(widths.windows(2).all(|w| w[0] > w[1]), "{widths:?}");
    }
}
