//! OpenStreetMap data: the feature model, tag classification and download.

pub mod multipolygon;
pub mod overpass;

use std::collections::{HashMap, HashSet};

/// A geographic point in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LatLon {
    pub lat: f64,
    pub lon: f64,
}

/// Road classes, from heaviest to lightest line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoadClass {
    Motorway,
    Primary,
    Secondary,
    Tertiary,
    Residential,
    Service,
    Path,
}

impl RoadClass {
    #[cfg(test)]
    pub const ALL: [RoadClass; 7] = [
        RoadClass::Motorway,
        RoadClass::Primary,
        RoadClass::Secondary,
        RoadClass::Tertiary,
        RoadClass::Residential,
        RoadClass::Service,
        RoadClass::Path,
    ];

    fn from_highway(value: &str) -> Option<Self> {
        Some(match value {
            "motorway" | "motorway_link" | "trunk" | "trunk_link" => Self::Motorway,
            "primary" | "primary_link" => Self::Primary,
            "secondary" | "secondary_link" => Self::Secondary,
            "tertiary" | "tertiary_link" => Self::Tertiary,
            "residential" | "unclassified" | "living_street" | "road" => Self::Residential,
            "service" => Self::Service,
            "footway" | "path" | "cycleway" | "pedestrian" | "track" | "steps" | "bridleway" => {
                Self::Path
            }
            _ => return None,
        })
    }
}

/// What a feature is, which decides how it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    /// Lakes, ponds, river areas.
    WaterArea,
    /// Rivers, streams and canals drawn as lines.
    Waterway,
    /// Parks, woods, golf courses, cemeteries.
    Park,
    /// Built-up land: residential, commercial, industrial, retail.
    BuiltUp,
    Road(RoadClass),
    Railway,
}

impl Layer {
    /// Whether the layer is made of closed areas (as opposed to lines).
    pub fn is_area(self) -> bool {
        matches!(self, Layer::WaterArea | Layer::Park | Layer::BuiltUp)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Line(Vec<LatLon>),
    /// Outer and inner rings together; drawn with the even-odd fill rule.
    Area(Vec<Vec<LatLon>>),
}

/// Identifies an OSM element, used to drop duplicates across download tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElementId {
    Way(u64),
    Relation(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    pub id: ElementId,
    pub layer: Layer,
    pub geometry: Geometry,
}

/// Map features for an area, merged from one or more download tiles.
#[derive(Debug, Default, Clone)]
pub struct MapData {
    pub features: Vec<Feature>,
}

impl MapData {
    /// Merges features from several sources, keeping one copy of each element.
    pub fn merge<'a>(parts: impl IntoIterator<Item = &'a [Feature]>) -> Self {
        let mut seen = HashSet::new();
        let features = parts
            .into_iter()
            .flatten()
            .filter(|f| seen.insert(f.id))
            .cloned()
            .collect();
        Self { features }
    }
}

pub type Tags = HashMap<String, String>;

/// Decides which layer an element belongs to, or `None` to skip it.
pub fn classify(tags: &Tags) -> Option<Layer> {
    let tag = |key: &str| tags.get(key).map(String::as_str);

    if let Some(highway) = tag("highway") {
        if tag("area") == Some("yes") {
            return None;
        }
        return RoadClass::from_highway(highway).map(Layer::Road);
    }
    if let Some(railway) = tag("railway") {
        return matches!(
            railway,
            "rail" | "light_rail" | "subway" | "tram" | "narrow_gauge"
        )
        .then_some(Layer::Railway);
    }
    if tag("natural") == Some("water")
        || tag("waterway") == Some("riverbank")
        || matches!(tag("landuse"), Some("reservoir" | "basin"))
    {
        return Some(Layer::WaterArea);
    }
    if let Some(waterway) = tag("waterway") {
        let culvert = tag("tunnel") == Some("culvert");
        return (matches!(waterway, "river" | "stream" | "canal") && !culvert)
            .then_some(Layer::Waterway);
    }
    if matches!(
        tag("leisure"),
        Some("park" | "nature_reserve" | "golf_course")
    ) || matches!(
        tag("landuse"),
        Some("forest" | "grass" | "meadow" | "cemetery" | "recreation_ground")
    ) || tag("natural") == Some("wood")
    {
        return Some(Layer::Park);
    }
    if matches!(
        tag("landuse"),
        Some("residential" | "commercial" | "industrial" | "retail")
    ) {
        return Some(Layer::BuiltUp);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn classifies_roads_by_highway_value() {
        assert_eq!(
            classify(&tags(&[("highway", "motorway_link")])),
            Some(Layer::Road(RoadClass::Motorway))
        );
        assert_eq!(
            classify(&tags(&[("highway", "unclassified")])),
            Some(Layer::Road(RoadClass::Residential))
        );
        assert_eq!(
            classify(&tags(&[("highway", "footway")])),
            Some(Layer::Road(RoadClass::Path))
        );
        assert_eq!(classify(&tags(&[("highway", "proposed")])), None);
        assert_eq!(
            classify(&tags(&[("highway", "pedestrian"), ("area", "yes")])),
            None
        );
    }

    #[test]
    fn classifies_water() {
        assert_eq!(
            classify(&tags(&[("natural", "water"), ("water", "lake")])),
            Some(Layer::WaterArea)
        );
        assert_eq!(
            classify(&tags(&[("waterway", "river")])),
            Some(Layer::Waterway)
        );
        assert_eq!(
            classify(&tags(&[("waterway", "stream"), ("tunnel", "culvert")])),
            None
        );
    }

    #[test]
    fn classifies_land() {
        assert_eq!(classify(&tags(&[("leisure", "park")])), Some(Layer::Park));
        assert_eq!(
            classify(&tags(&[("landuse", "residential")])),
            Some(Layer::BuiltUp)
        );
        assert_eq!(classify(&tags(&[("building", "yes")])), None);
    }

    #[test]
    fn merge_drops_duplicate_elements() {
        let feature = |id| Feature {
            id: ElementId::Way(id),
            layer: Layer::Railway,
            geometry: Geometry::Line(vec![]),
        };
        let a = vec![feature(1), feature(2)];
        let b = vec![feature(2), feature(3)];
        let merged = MapData::merge([a.as_slice(), b.as_slice()]);
        assert_eq!(merged.features.len(), 3);
    }
}
