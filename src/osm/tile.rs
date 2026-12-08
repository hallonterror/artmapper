//! The global grid of 0.1° tiles that map data is stored and loaded in, so
//! nearby posters share tiles.

use serde::{Deserialize, Serialize};

/// Tile size in degrees.
pub const TILE_DEG: f64 = 0.1;

/// A tile on the global grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TileKey {
    pub lat_index: i32,
    pub lon_index: i32,
}

impl TileKey {
    /// (south, west, north, east) in degrees.
    pub fn bbox(self) -> (f64, f64, f64, f64) {
        let south = f64::from(self.lat_index) * TILE_DEG;
        let west = f64::from(self.lon_index) * TILE_DEG;
        (south, west, south + TILE_DEG, west + TILE_DEG)
    }

    /// A 5 × 5 grid of points over the tile, pulled in a hair from its
    /// edges, for checking which regions it lies in.
    pub fn sample_points(self) -> impl Iterator<Item = (f64, f64)> {
        const STEPS: usize = 5;
        let (s, w, n, e) = self.bbox();
        let inset = 1e-6;
        let at = move |from: f64, to: f64, i: usize| {
            from + inset + (to - from - 2.0 * inset) * i as f64 / (STEPS - 1) as f64
        };
        (0..STEPS).flat_map(move |i| (0..STEPS).map(move |j| (at(s, n, i), at(w, e, j))))
    }
}

/// All tiles that touch the given box.
pub fn tiles_covering(south: f64, west: f64, north: f64, east: f64) -> Vec<TileKey> {
    let index = |deg: f64| (deg / TILE_DEG).floor() as i32;
    let mut tiles = Vec::new();
    for lat_index in index(south)..=index(north) {
        for lon_index in index(west)..=index(east) {
            tiles.push(TileKey {
                lat_index,
                lon_index,
            });
        }
    }
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_a_box_on_the_grid() {
        let tiles = tiles_covering(44.95, -93.35, 45.05, -93.15);
        assert_eq!(tiles.len(), 2 * 3);
        assert!(tiles.contains(&TileKey {
            lat_index: 449,
            lon_index: -934
        }));
        let points: Vec<_> = tiles[0].sample_points().collect();
        assert_eq!(points.len(), 25);
        let (s, w, n, e) = tiles[0].bbox();
        assert!(
            points
                .iter()
                .all(|&(lat, lon)| lat > s && lat < n && lon > w && lon < e)
        );
    }
}
