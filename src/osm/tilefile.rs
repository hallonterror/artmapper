//! Compact on-disk storage for the features of one download tile.
//!
//! Coordinates are stored like OSM does, in units of 10⁻⁷ degrees, as
//! differences from the previous point. Neighbouring points are close, so the
//! differences are small and postcard's variable-length integers keep them to
//! one to three bytes. A dense city tile shrinks to a fraction of the
//! Overpass JSON.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{ElementId, Feature, Geometry, LatLon, Layer};

const FORMAT_VERSION: u32 = 1;
const SCALE: f64 = 1e7;

#[derive(Serialize, Deserialize)]
struct TileFile {
    version: u32,
    features: Vec<StoredFeature>,
}

#[derive(Serialize, Deserialize)]
struct StoredFeature {
    id: ElementId,
    layer: Layer,
    is_area: bool,
    parts: Vec<StoredLine>,
}

/// One line or ring, delta-encoded.
#[derive(Serialize, Deserialize)]
struct StoredLine {
    lat: Vec<i32>,
    lon: Vec<i32>,
}

fn encode(points: &[LatLon]) -> StoredLine {
    let mut line = StoredLine {
        lat: Vec::with_capacity(points.len()),
        lon: Vec::with_capacity(points.len()),
    };
    let (mut prev_lat, mut prev_lon) = (0i32, 0i32);
    for p in points {
        let lat = (p.lat * SCALE).round() as i32;
        let lon = (p.lon * SCALE).round() as i32;
        line.lat.push(lat.wrapping_sub(prev_lat));
        line.lon.push(lon.wrapping_sub(prev_lon));
        (prev_lat, prev_lon) = (lat, lon);
    }
    line
}

fn decode(line: &StoredLine) -> Vec<LatLon> {
    let (mut lat, mut lon) = (0i32, 0i32);
    line.lat
        .iter()
        .zip(&line.lon)
        .map(|(d_lat, d_lon)| {
            lat = lat.wrapping_add(*d_lat);
            lon = lon.wrapping_add(*d_lon);
            LatLon {
                lat: f64::from(lat) / SCALE,
                lon: f64::from(lon) / SCALE,
            }
        })
        .collect()
}

pub fn to_bytes<'a>(features: impl IntoIterator<Item = &'a Feature>) -> Result<Vec<u8>, String> {
    let file = TileFile {
        version: FORMAT_VERSION,
        features: features
            .into_iter()
            .map(|f| {
                let (is_area, parts) = match &f.geometry {
                    Geometry::Line(points) => (false, vec![encode(points)]),
                    Geometry::Area(rings) => (true, rings.iter().map(|r| encode(r)).collect()),
                };
                StoredFeature {
                    id: f.id,
                    layer: f.layer,
                    is_area,
                    parts,
                }
            })
            .collect(),
    };
    postcard::to_stdvec(&file).map_err(|e| format!("Could not encode tile: {e}"))
}

pub fn from_bytes(bytes: &[u8]) -> Result<Vec<Feature>, String> {
    let file: TileFile =
        postcard::from_bytes(bytes).map_err(|e| format!("Could not read tile: {e}"))?;
    if file.version != FORMAT_VERSION {
        return Err(format!("Unsupported tile format {}", file.version));
    }
    Ok(file
        .features
        .into_iter()
        .filter_map(|f| {
            let geometry = if f.is_area {
                Geometry::Area(f.parts.iter().map(decode).collect())
            } else {
                Geometry::Line(decode(f.parts.first()?))
            };
            Some(Feature {
                id: f.id,
                layer: f.layer,
                geometry,
            })
        })
        .collect())
}

/// Writes a tile atomically, so a crash never leaves half a file behind.
pub fn write<'a>(
    path: &Path,
    features: impl IntoIterator<Item = &'a Feature>,
) -> Result<(), String> {
    let bytes = to_bytes(features)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn read(path: &Path) -> Result<Vec<Feature>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    from_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osm::RoadClass;

    #[test]
    fn round_trips_features_to_osm_precision() {
        let p = |lat, lon| LatLon { lat, lon };
        let features = vec![
            Feature {
                id: ElementId::Way(7),
                layer: Layer::Road(RoadClass::Residential),
                geometry: Geometry::Line(vec![
                    p(44.977_812_3, -93.265_001_1),
                    p(44.9779, -93.2648),
                ]),
            },
            Feature {
                id: ElementId::Relation(9),
                layer: Layer::WaterArea,
                geometry: Geometry::Area(vec![vec![
                    p(-33.9, 151.2),
                    p(-33.8, 151.2),
                    p(-33.8, 151.3),
                    p(-33.9, 151.2),
                ]]),
            },
        ];
        let bytes = to_bytes(&features).unwrap();
        let back = from_bytes(&bytes).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].id, ElementId::Way(7));
        match (&features[0].geometry, &back[0].geometry) {
            (Geometry::Line(a), Geometry::Line(b)) => {
                for (x, y) in a.iter().zip(b) {
                    assert!((x.lat - y.lat).abs() < 1e-7 && (x.lon - y.lon).abs() < 1e-7);
                }
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&back[1].geometry, Geometry::Area(rings) if rings[0].len() == 4));
    }

    #[test]
    fn nearby_points_take_few_bytes() {
        let points: Vec<LatLon> = (0..1000)
            .map(|i| LatLon {
                lat: 44.9 + f64::from(i) * 1e-5,
                lon: -93.2 - f64::from(i) * 1e-5,
            })
            .collect();
        let feature = Feature {
            id: ElementId::Way(1),
            layer: Layer::Railway,
            geometry: Geometry::Line(points),
        };
        let bytes = to_bytes(&[feature]).unwrap();
        // Two 16-byte floats per point uncompressed; expect about 4 bytes.
        assert!(bytes.len() < 1000 * 5, "{} bytes", bytes.len());
    }
}
