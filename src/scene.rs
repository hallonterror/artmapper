//! The poster scene: map features projected onto paper, clipped to the map
//! area and simplified, in millimetres.

use std::collections::BTreeMap;

use crate::canvas::PosterCanvas;
use crate::finish::Decor;
use crate::geom::{self, Bounds, Pt};
use crate::osm::{ElementId, Geometry, Layer, MapData};

/// Points closer than this to a line are dropped; far below what a printer
/// or eye can resolve on a poster.
const SIMPLIFY_MM: f64 = 0.05;
/// Areas smaller than this vanish (about a 0.7 mm square).
const MIN_AREA_MM2: f64 = 0.5;
/// Lines shorter than this vanish.
const MIN_LINE_MM: f64 = 0.2;

#[derive(Debug, Default, Clone)]
pub struct LayerShapes {
    pub lines: Vec<Vec<Pt>>,
    /// Each area is a set of rings drawn with the even-odd rule.
    pub areas: Vec<Vec<Vec<Pt>>>,
    /// Areas filled but never outlined: the sea, cut along tile edges. Its
    /// shore, the coastline, is among the lines.
    pub fills: Vec<Vec<Vec<Pt>>>,
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub width_mm: f64,
    pub height_mm: f64,
    pub map_rect: Bounds,
    pub layers: BTreeMap<Layer, LayerShapes>,
    /// Border, caption and fade, drawn over the map.
    pub decor: Vec<Decor>,
}

impl Scene {
    pub fn build(data: &MapData, canvas: &PosterCanvas) -> Self {
        let map_rect = canvas.map_rect_mm();
        // A little slack so lines that end at the edge are cut by the
        // renderer's clip, not by geometry (keeps line caps off the edge).
        let clip = Bounds::new(
            map_rect.min.x - 1.0,
            map_rect.min.y - 1.0,
            map_rect.max.x + 1.0,
            map_rect.max.y + 1.0,
        );
        let project = |points: &[crate::osm::LatLon]| -> Vec<Pt> {
            points
                .iter()
                .map(|p| canvas.project_mm(p.lat, p.lon))
                .collect()
        };

        let mut layers: BTreeMap<Layer, LayerShapes> = BTreeMap::new();
        for feature in &data.features {
            match &feature.geometry {
                Geometry::Line(points) => {
                    let projected = project(points);
                    for piece in geom::clip_polyline(&projected, &clip) {
                        let piece = geom::simplify(&piece, SIMPLIFY_MM);
                        if geom::line_length(&piece) >= MIN_LINE_MM {
                            layers.entry(feature.layer).or_default().lines.push(piece);
                        }
                    }
                }
                Geometry::Area(rings) => {
                    let rings: Vec<Vec<Pt>> = rings
                        .iter()
                        .map(|ring| geom::clip_ring(&project(ring), &clip))
                        .map(|ring| geom::simplify(&ring, SIMPLIFY_MM))
                        .filter(|ring| ring.len() >= 4 && geom::ring_area(ring) >= MIN_AREA_MM2)
                        .collect();
                    if !rings.is_empty() {
                        let shapes = layers.entry(feature.layer).or_default();
                        if matches!(feature.id, ElementId::Sea(_)) {
                            shapes.fills.push(rings);
                        } else {
                            shapes.areas.push(rings);
                        }
                    }
                }
            }
        }

        Self {
            width_mm: canvas.width_mm,
            height_mm: canvas.height_mm,
            map_rect,
            layers,
            decor: Vec::new(),
        }
    }

    /// A poster with no map features, for the frame overlay.
    pub fn empty(canvas: &PosterCanvas) -> Self {
        Self {
            width_mm: canvas.width_mm,
            height_mm: canvas.height_mm,
            map_rect: canvas.map_rect_mm(),
            layers: BTreeMap::new(),
            decor: Vec::new(),
        }
    }

    /// Adds the border, caption and fade.
    pub fn finished(mut self, decor: Vec<Decor>) -> Self {
        self.decor = decor;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::{ElementId, Feature, LatLon, RoadClass};

    fn ll(lat: f64, lon: f64) -> LatLon {
        LatLon { lat, lon }
    }

    #[test]
    fn keeps_features_inside_and_drops_the_rest() {
        let canvas = PosterCanvas::new(45.0, -93.0);
        let road = Layer::Road(RoadClass::Primary);
        let data = MapData {
            features: vec![
                Feature {
                    id: ElementId::Way(1),
                    layer: road,
                    geometry: Geometry::Line(vec![ll(45.0, -93.05), ll(45.0, -92.95)]),
                },
                Feature {
                    id: ElementId::Way(2),
                    layer: road,
                    geometry: Geometry::Line(vec![ll(50.0, -93.0), ll(50.1, -93.0)]),
                },
                Feature {
                    id: ElementId::Way(3),
                    layer: Layer::WaterArea,
                    geometry: Geometry::Area(vec![vec![
                        ll(44.99, -93.01),
                        ll(44.99, -92.99),
                        ll(45.01, -92.99),
                        ll(45.01, -93.01),
                        ll(44.99, -93.01),
                    ]]),
                },
            ],
        };
        let scene = Scene::build(&data, &canvas);
        assert_eq!(scene.layers[&road].lines.len(), 1);
        assert_eq!(scene.layers[&Layer::WaterArea].areas.len(), 1);
        let line = &scene.layers[&road].lines[0];
        assert!(line.iter().all(|p| (p.y - 350.0).abs() < 1e-6));
    }
}
