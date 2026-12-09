//! The sea, built from the coastline.
//!
//! OpenStreetMap has no areas for the sea. It has `natural=coastline` ways,
//! drawn with the land on their left and the water on their right, and the
//! sea is whatever lies on the water side. Here the coastline is cut into
//! tiles and closed along each tile's edges into sea areas, as OSM's own
//! water polygons are made:
//!
//! * where the coastline crosses a tile, each piece runs from one edge of
//!   the tile to another, and the sea is closed by walking clockwise along
//!   the edges from where a piece leaves to where the next one enters;
//! * a tile the coastline doesn't cross is all sea or all land, which the
//!   nearest coastline tells: the tile is sea if it lies on its right.
//!
//! Islands wholly inside a tile become holes. Each tile's sea reaches a
//! little past the tile so neighbouring tiles overlap and no seam shows.

use std::collections::HashMap;

use rayon::prelude::*;

use super::local::Coverage;
use super::tile::{TILE_DEG, TileKey, tiles_covering};
use super::{ElementId, Feature, Geometry, LatLon, Layer};

/// How far each tile's sea reaches past the tile, in degrees (about 50 m).
const OVERLAP: f64 = 0.0005;
/// How far to look for the coastline from a tile it doesn't cross, in
/// tiles. Farther out a tile counts as land.
const SEARCH_TILES: i32 = 20;

#[derive(Debug, Clone, Copy, PartialEq)]
struct P {
    x: f64,
    y: f64,
}

impl P {
    fn of(p: LatLon) -> Self {
        Self { x: p.lon, y: p.lat }
    }

    fn lat_lon(self) -> LatLon {
        LatLon {
            lat: self.y,
            lon: self.x,
        }
    }

    fn lerp(self, to: P, t: f64) -> P {
        P {
            x: self.x + (to.x - self.x) * t,
            y: self.y + (to.y - self.y) * t,
        }
    }
}

/// Positive when `p` is left of the line from `a` to `b`.
fn cross(a: P, b: P, p: P) -> f64 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// Coastline ways joined end to end.
struct Chain {
    points: Vec<P>,
    closed: bool,
}

impl Chain {
    fn segments(&self) -> usize {
        self.points.len() - 1
    }

    fn segment(&self, i: usize) -> (P, P) {
        (self.points[i], self.points[i + 1])
    }
}

fn join(ways: Vec<Vec<LatLon>>) -> Vec<Chain> {
    let key = |p: &LatLon| (p.lat.to_bits(), p.lon.to_bits());
    let ways: Vec<Vec<LatLon>> = ways.into_iter().filter(|w| w.len() >= 2).collect();
    let mut by_start: HashMap<_, Vec<usize>> = HashMap::new();
    let mut by_end: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, way) in ways.iter().enumerate() {
        by_start.entry(key(&way[0])).or_default().push(i);
        by_end.entry(key(way.last().unwrap())).or_default().push(i);
    }
    let mut used = vec![false; ways.len()];
    let take = |map: &HashMap<_, Vec<usize>>, k, used: &mut Vec<bool>| {
        let next = map.get(&k)?.iter().copied().find(|&j| !used[j])?;
        used[next] = true;
        Some(next)
    };
    let mut chains = Vec::new();
    for i in 0..ways.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut points = ways[i].clone();
        while points.first() != points.last() {
            let Some(j) = take(&by_start, key(points.last().unwrap()), &mut used) else {
                break;
            };
            points.extend_from_slice(&ways[j][1..]);
        }
        while points.first() != points.last() {
            let Some(j) = take(&by_end, key(&points[0]), &mut used) else {
                break;
            };
            let mut before = ways[j].clone();
            before.pop();
            before.extend(points);
            points = before;
        }
        let closed = points.len() >= 4 && points.first() == points.last();
        chains.push(Chain {
            points: points.into_iter().map(P::of).collect(),
            closed,
        });
    }
    chains
}

/// A tile grown by [`OVERLAP`].
#[derive(Debug, Clone, Copy)]
struct Box {
    w: f64,
    s: f64,
    e: f64,
    n: f64,
}

impl Box {
    fn of(tile: TileKey) -> Self {
        let (s, w, n, e) = tile.bbox();
        Self {
            w: w - OVERLAP,
            s: s - OVERLAP,
            e: e + OVERLAP,
            n: n + OVERLAP,
        }
    }

    /// The part of the segment from `a` to `b` inside, as a range of the
    /// segment from 0 to 1 (Liang–Barsky).
    fn clip(&self, a: P, b: P) -> Option<(f64, f64)> {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, q) in [
            (-dx, a.x - self.w),
            (dx, self.e - a.x),
            (-dy, a.y - self.s),
            (dy, self.n - a.y),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    return None;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    t0 = t0.max(r);
                } else {
                    t1 = t1.min(r);
                }
            }
        }
        (t1 - t0 > 1e-12).then_some((t0, t1))
    }

    /// Distance from the edges of the box.
    fn edge_distances(&self, p: P) -> [f64; 4] {
        [
            (p.y - self.n).abs(),
            (p.x - self.e).abs(),
            (p.y - self.s).abs(),
            (p.x - self.w).abs(),
        ]
    }

    fn on_edge(&self, p: P) -> bool {
        self.edge_distances(p).iter().any(|&d| d < 1e-12)
    }

    /// Where a point on the edge lies going clockwise from the north-west
    /// corner: 0 to 1 along the north edge, 1 to 2 down the east edge, and
    /// so on round to 4.
    fn around(&self, p: P) -> f64 {
        let d = self.edge_distances(p);
        let edge = (0..4).min_by(|&i, &j| d[i].total_cmp(&d[j])).unwrap();
        let (width, height) = (self.e - self.w, self.n - self.s);
        let along = match edge {
            0 => (p.x - self.w) / width,
            1 => (self.n - p.y) / height,
            2 => (self.e - p.x) / width,
            _ => (p.y - self.s) / height,
        };
        edge as f64 + along.clamp(0.0, 1.0)
    }

    /// The corner at the start of edge `k` of [`Box::around`].
    fn corner(&self, k: i64) -> P {
        match k.rem_euclid(4) {
            0 => P {
                x: self.w,
                y: self.n,
            },
            1 => P {
                x: self.e,
                y: self.n,
            },
            2 => P {
                x: self.e,
                y: self.s,
            },
            _ => P {
                x: self.w,
                y: self.s,
            },
        }
    }

    /// Clockwise, so the sea (on the right) is inside.
    fn ring(&self) -> Vec<P> {
        (0..=4).map(|k| self.corner(k)).collect()
    }
}

/// A run of coastline inside a box, from one edge to another.
struct Piece {
    points: Vec<P>,
    enter: f64,
    leave: f64,
}

/// What the coastline does inside one box.
#[derive(Default)]
struct Inside {
    pieces: Vec<Piece>,
    /// Closed coastlines wholly inside: islands, or rarely enclosed sea.
    rings: Vec<Vec<P>>,
    /// A coastline that ends inside the box, where the extract cut it off.
    broken: bool,
}

impl Inside {
    /// Cuts out the parts of `chain` inside the box, given the segments
    /// that may reach into it (in ascending order).
    fn add(&mut self, chain: &Chain, segments: &[usize], bx: &Box) {
        let n = chain.segments();
        let next = |i: usize| {
            if i + 1 < n {
                Some(i + 1)
            } else {
                chain.closed.then_some(0)
            }
        };
        // Start a closed chain after a gap, so no piece is split in two.
        let start = if chain.closed {
            (0..segments.len())
                .find(|&k| {
                    let prev = segments[(k + segments.len() - 1) % segments.len()];
                    next(prev) != Some(segments[k])
                })
                .unwrap_or(0)
        } else {
            0
        };
        let order = segments[start..].iter().chain(&segments[..start]).copied();

        let mut current: Option<(Vec<P>, Option<f64>)> = None;
        let mut prev: Option<usize> = None;
        let mut finish = |current: &mut Option<(Vec<P>, Option<f64>)>, leave: Option<f64>| {
            let Some((points, enter)) = current.take() else {
                return;
            };
            match (enter, leave) {
                (Some(enter), Some(leave)) => self.pieces.push(Piece {
                    points,
                    enter,
                    leave,
                }),
                (None, None) if chain.closed && points.len() == chain.points.len() => {
                    self.rings.push(points);
                }
                _ => self.broken = true,
            }
        };
        for i in order {
            let follows = prev.and_then(next) == Some(i);
            prev = Some(i);
            let (a, b) = chain.segment(i);
            let Some((t0, t1)) = bx.clip(a, b) else {
                let leave = current.as_ref().and_then(|(points, _)| {
                    let last = *points.last().unwrap();
                    bx.on_edge(last).then(|| bx.around(last))
                });
                finish(&mut current, leave);
                continue;
            };
            if current.is_some() && (!follows || t0 > 0.0) {
                let leave = current.as_ref().and_then(|(points, _)| {
                    let last = *points.last().unwrap();
                    bx.on_edge(last).then(|| bx.around(last))
                });
                finish(&mut current, leave);
            }
            let (pa, pb) = (a.lerp(b, t0), a.lerp(b, t1));
            let (points, _) = current.get_or_insert_with(|| {
                let enter = (t0 > 0.0 || bx.on_edge(pa)).then(|| bx.around(pa));
                (vec![pa], enter)
            });
            points.push(pb);
            if t1 < 1.0 {
                finish(&mut current, Some(bx.around(pb)));
            }
        }
        let leave = current.as_ref().and_then(|(points, _)| {
            let last = *points.last().unwrap();
            bx.on_edge(last).then(|| bx.around(last))
        });
        finish(&mut current, leave);
    }

    /// Closes the pieces into sea rings by walking clockwise along the box
    /// from where each piece leaves to where the next one enters.
    fn close(&self, bx: &Box) -> Vec<Vec<P>> {
        let mut used = vec![false; self.pieces.len()];
        let mut rings = Vec::new();
        for first in 0..self.pieces.len() {
            if used[first] {
                continue;
            }
            used[first] = true;
            let mut ring = self.pieces[first].points.clone();
            let mut at = first;
            // Each step joins one more piece, so this ends.
            for _ in 0..=self.pieces.len() {
                let leave = self.pieces[at].leave;
                let ahead = |j: usize| (self.pieces[j].enter - leave).rem_euclid(4.0);
                let Some(next) = (0..self.pieces.len())
                    .filter(|&j| j == first || !used[j])
                    .min_by(|&i, &j| ahead(i).total_cmp(&ahead(j)))
                else {
                    break;
                };
                let distance = ahead(next);
                let mut corner = leave.floor() as i64 + 1;
                while (corner as f64) < leave + distance {
                    ring.push(bx.corner(corner));
                    corner += 1;
                }
                if next == first {
                    ring.push(ring[0]);
                    break;
                }
                used[next] = true;
                ring.extend_from_slice(&self.pieces[next].points);
                at = next;
            }
            rings.push(ring);
        }
        rings
    }
}

/// Twice the signed area; negative for clockwise rings.
fn signed_area(ring: &[P]) -> f64 {
    ring.windows(2)
        .map(|w| w[0].x * w[1].y - w[1].x * w[0].y)
        .sum()
}

/// The coastline, with its segments filed by the tiles they reach into.
struct Coastline {
    chains: Vec<Chain>,
    cells: HashMap<TileKey, Vec<(u32, u32)>>,
}

impl Coastline {
    fn new(chains: Vec<Chain>) -> Self {
        let mut cells: HashMap<TileKey, Vec<(u32, u32)>> = HashMap::new();
        for (c, chain) in chains.iter().enumerate() {
            for i in 0..chain.segments() {
                let (a, b) = chain.segment(i);
                for tile in tiles_covering(
                    a.y.min(b.y) - OVERLAP,
                    a.x.min(b.x) - OVERLAP,
                    a.y.max(b.y) + OVERLAP,
                    a.x.max(b.x) + OVERLAP,
                ) {
                    cells.entry(tile).or_default().push((c as u32, i as u32));
                }
            }
        }
        Self { chains, cells }
    }

    /// Whether `p` is on the water side of the nearest coastline, or `None`
    /// when there is no coastline near.
    fn is_sea(&self, p: P) -> Option<bool> {
        let k = p.y.to_radians().cos().max(0.01);
        let scaled = |q: P| P { x: q.x * k, y: q.y };
        let sp = scaled(p);
        let home = (
            (p.y / TILE_DEG).floor() as i32,
            (p.x / TILE_DEG).floor() as i32,
        );
        // (distance², chain, segment, position along it)
        let mut best: Option<(f64, usize, usize, f64)> = None;
        for r in 0..=SEARCH_TILES {
            if let Some((d2, ..)) = best
                && d2.sqrt() < f64::from(r - 1).max(0.0) * TILE_DEG * k
            {
                break;
            }
            for lat_index in home.0 - r..=home.0 + r {
                for lon_index in home.1 - r..=home.1 + r {
                    let ring = (lat_index - home.0).abs() == r || (lon_index - home.1).abs() == r;
                    if !ring {
                        continue;
                    }
                    let tile = TileKey {
                        lat_index,
                        lon_index,
                    };
                    for &(c, i) in self.cells.get(&tile).into_iter().flatten() {
                        let (a, b) = self.chains[c as usize].segment(i as usize);
                        let (sa, sb) = (scaled(a), scaled(b));
                        let (dx, dy) = (sb.x - sa.x, sb.y - sa.y);
                        let len2 = dx * dx + dy * dy;
                        let t = if len2 > 0.0 {
                            (((sp.x - sa.x) * dx + (sp.y - sa.y) * dy) / len2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let q = sa.lerp(sb, t);
                        let d2 = (sp.x - q.x).powi(2) + (sp.y - q.y).powi(2);
                        if best.is_none_or(|(b2, ..)| d2 < b2) {
                            best = Some((d2, c as usize, i as usize, t));
                        }
                    }
                }
            }
        }
        let (_, c, i, t) = best?;
        let chain = &self.chains[c];
        let n = chain.segments();
        let right = |(a, b): (P, P)| cross(a, b, p) < 0.0;
        // Nearest to a corner of the coastline: the two segments meeting
        // there decide together.
        let (incoming, outgoing) = if t <= 0.0 {
            let before = if i > 0 {
                Some(i - 1)
            } else {
                chain.closed.then(|| n - 1)
            };
            (before, Some(i))
        } else if t >= 1.0 {
            let after = if i + 1 < n {
                Some(i + 1)
            } else {
                chain.closed.then_some(0)
            };
            (Some(i), after)
        } else {
            return Some(right(chain.segment(i)));
        };
        Some(match (incoming, outgoing) {
            (Some(a), Some(b)) => {
                let (sa, sb) = (chain.segment(a), chain.segment(b));
                let (ra, rb) = (right(sa), right(sb));
                if ra == rb {
                    ra
                } else if cross(sa.0, sa.1, sb.1) > 0.0 {
                    // A left turn leaves the wider side on the right.
                    ra || rb
                } else {
                    ra && rb
                }
            }
            (Some(a), None) | (None, Some(a)) => right(chain.segment(a)),
            (None, None) => unreachable!(),
        })
    }

    /// The sea in one tile, as rings for the even-odd rule.
    fn sea(&self, tile: TileKey) -> Vec<Vec<P>> {
        let bx = Box::of(tile);
        let mut by_chain: HashMap<u32, Vec<usize>> = HashMap::new();
        for &(c, i) in self.cells.get(&tile).into_iter().flatten() {
            by_chain.entry(c).or_default().push(i as usize);
        }
        let mut inside = Inside::default();
        for (c, mut segments) in by_chain {
            segments.sort_unstable();
            inside.add(&self.chains[c as usize], &segments, &bx);
        }
        if inside.broken {
            // Better no sea than a flooded tile.
            return Vec::new();
        }
        if !inside.pieces.is_empty() {
            let mut rings = inside.close(&bx);
            rings.extend(inside.rings);
            return rings;
        }
        // A corner can't be inside a ring wholly within the box.
        let corner = P { x: bx.w, y: bx.s };
        if self.is_sea(corner) == Some(true) {
            let mut rings = vec![bx.ring()];
            rings.extend(inside.rings);
            rings
        } else {
            // Water enclosed by coastline on land.
            inside
                .rings
                .into_iter()
                .filter(|r| signed_area(r) < 0.0)
                .collect()
        }
    }
}

/// Sea areas for every tile of `coverage`, from the coastline ways in it.
/// Each feature belongs to one tile, named by its id.
pub fn sea(coastline: Vec<Vec<LatLon>>, coverage: &Coverage) -> Vec<Feature> {
    if coastline.is_empty() {
        return Vec::new();
    }
    let coast = Coastline::new(join(coastline));
    let points = coverage.rings.iter().flatten();
    let (mut s, mut w, mut n, mut e) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for &[lon, lat] in points {
        (s, w, n, e) = (s.min(lat), w.min(lon), n.max(lat), e.max(lon));
    }
    if s > n {
        return Vec::new();
    }
    tiles_covering(s, w, n, e)
        .into_par_iter()
        .filter(|tile| {
            tile.sample_points()
                .any(|(lat, lon)| coverage.contains(lat, lon))
        })
        .filter_map(|tile| {
            let rings = coast.sea(tile);
            (!rings.is_empty()).then(|| Feature {
                id: ElementId::Sea(tile),
                layer: Layer::WaterArea,
                geometry: Geometry::Area(
                    rings
                        .into_iter()
                        .map(|r| r.into_iter().map(P::lat_lon).collect())
                        .collect(),
                ),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ll(lat: f64, lon: f64) -> LatLon {
        LatLon { lat, lon }
    }

    /// The first ring less the rest, as drawn with the even-odd rule.
    fn area_of(feature: &Feature) -> f64 {
        let Geometry::Area(rings) = &feature.geometry else {
            panic!("not an area");
        };
        let area = |r: &Vec<LatLon>| {
            let r: Vec<P> = r.iter().copied().map(P::of).collect();
            signed_area(&r).abs() / 2.0
        };
        area(&rings[0]) - rings[1..].iter().map(area).sum::<f64>()
    }

    fn tile_at(lat: f64, lon: f64) -> TileKey {
        tiles_covering(lat, lon, lat, lon)[0]
    }

    fn sea_at(features: &[Feature], lat: f64, lon: f64) -> Option<&Feature> {
        features
            .iter()
            .find(|f| f.id == ElementId::Sea(tile_at(lat, lon)))
    }

    /// A straight coast running east along 59.25°: land to the north (on
    /// the left), sea to the south. Split in two ways to test joining.
    fn straight_coast() -> Vec<Vec<LatLon>> {
        vec![
            vec![ll(59.25, 18.0), ll(59.25, 18.25)],
            vec![ll(59.25, 18.25), ll(59.25, 18.5)],
        ]
    }

    #[test]
    fn the_sea_lies_right_of_the_coastline() {
        let coverage = Coverage::from_bounds(59.0, 18.0, 59.5, 18.5);
        let sea = sea(straight_coast(), &coverage);
        // The tile the coast crosses is half sea: 59.2–59.25 of 59.2–59.3.
        let crossed = sea_at(&sea, 59.25, 18.25).expect("sea in the crossed tile");
        let half = (0.05 + OVERLAP) * (0.1 + 2.0 * OVERLAP);
        assert!(
            (area_of(crossed) - half).abs() < 1e-9,
            "{}",
            area_of(crossed)
        );
        // Tiles to the south are all sea, to the north all land.
        assert!(sea_at(&sea, 59.05, 18.25).is_some());
        assert!(sea_at(&sea, 59.45, 18.25).is_none());
    }

    #[test]
    fn a_reversed_coastline_swaps_land_and_sea() {
        let coverage = Coverage::from_bounds(59.0, 18.0, 59.5, 18.5);
        let reversed: Vec<Vec<LatLon>> = straight_coast()
            .into_iter()
            .rev()
            .map(|w| w.into_iter().rev().collect())
            .collect();
        let sea = sea(reversed, &coverage);
        assert!(sea_at(&sea, 59.05, 18.25).is_none());
        assert!(sea_at(&sea, 59.45, 18.25).is_some());
    }

    #[test]
    fn an_island_is_a_hole_in_the_sea() {
        // An island (land inside, so anticlockwise) wholly inside one tile,
        // far from any other coast: the tiles around it are sea.
        let island = vec![
            ll(59.22, 18.22),
            ll(59.22, 18.28),
            ll(59.28, 18.28),
            ll(59.28, 18.22),
            ll(59.22, 18.22),
        ];
        let coverage = Coverage::from_bounds(59.0, 18.0, 59.5, 18.5);
        let sea = sea(vec![island], &coverage);
        let tile = sea_at(&sea, 59.25, 18.25).expect("sea around the island");
        let Geometry::Area(rings) = &tile.geometry else {
            panic!()
        };
        assert_eq!(rings.len(), 2);
        let full = (0.1 + 2.0 * OVERLAP).powi(2);
        assert!((area_of(tile) - (full - 0.06 * 0.06)).abs() < 1e-9);
        assert!(sea_at(&sea, 59.05, 18.05).is_some());
    }

    #[test]
    fn a_bay_closes_along_the_tile_edges() {
        // A coast entering from the west, turning south and leaving to the
        // west again. The sea lies right of it: inside the U.
        let coast = vec![vec![
            ll(59.28, 18.0),
            ll(59.28, 18.27),
            ll(59.22, 18.27),
            ll(59.22, 18.0),
        ]];
        let bx = Box::of(tile_at(59.25, 18.25));
        let chain = join(coast);
        let mut inside = Inside::default();
        let segments: Vec<usize> = (0..chain[0].segments()).collect();
        inside.add(&chain[0], &segments, &bx);
        assert!(!inside.broken);
        assert_eq!(inside.pieces.len(), 1);
        let rings = inside.close(&bx);
        assert_eq!(rings.len(), 1);
        // Inside the U: 0.07 (lon, from the west edge at 18.2 - overlap)
        // by 0.06 (lat), clockwise.
        let area = signed_area(&rings[0]) / 2.0;
        assert!(area < 0.0);
        assert!(
            (area.abs() - (0.07 + OVERLAP) * 0.06).abs() < 1e-9,
            "{area}"
        );
    }

    #[test]
    fn a_coastline_cut_off_inside_a_tile_draws_no_sea_there() {
        let coast = vec![vec![ll(59.25, 18.0), ll(59.25, 18.25)]];
        let coverage = Coverage::from_bounds(59.0, 18.0, 59.5, 18.5);
        let sea = sea(coast, &coverage);
        assert!(sea_at(&sea, 59.25, 18.25).is_none());
        assert!(sea_at(&sea, 59.25, 18.15).is_some());
    }

    #[test]
    fn no_coastline_no_sea() {
        let coverage = Coverage::from_bounds(59.0, 18.0, 59.5, 18.5);
        assert!(sea(Vec::new(), &coverage).is_empty());
    }
}
