//! Joins the member ways of a multipolygon relation into closed rings.
//!
//! OSM splits large lakes and rivers into many ways that share end nodes.
//! Rings are returned without outer/inner roles: drawing them with the
//! even-odd fill rule gives the right holes either way.

use super::LatLon;

/// Joins way geometries end to end into closed rings. Ways that cannot be
/// closed (for example because a member is missing) are dropped.
pub fn assemble_rings(ways: Vec<Vec<LatLon>>) -> Vec<Vec<LatLon>> {
    let mut rings = Vec::new();
    let mut open: Vec<Vec<LatLon>> = Vec::new();
    for way in ways {
        if way.len() < 2 {
            continue;
        }
        if is_closed(&way) {
            rings.push(way);
        } else {
            open.push(way);
        }
    }

    while let Some(mut ring) = open.pop() {
        loop {
            if is_closed(&ring) {
                rings.push(ring);
                break;
            }
            let end = *ring.last().expect("rings have at least two points");
            let next = open
                .iter()
                .position(|way| way[0] == end || *way.last().expect("non-empty") == end);
            let Some(index) = next else {
                break; // Cannot be closed.
            };
            let mut way = open.swap_remove(index);
            if way[0] != end {
                way.reverse();
            }
            ring.extend_from_slice(&way[1..]);
        }
    }

    rings.retain(|ring| ring.len() >= 4);
    rings
}

pub fn is_closed(points: &[LatLon]) -> bool {
    points.len() >= 4 && points.first() == points.last()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(lat: f64, lon: f64) -> LatLon {
        LatLon { lat, lon }
    }

    #[test]
    fn keeps_closed_ways_as_rings() {
        let square = vec![p(0., 0.), p(0., 1.), p(1., 1.), p(1., 0.), p(0., 0.)];
        assert_eq!(assemble_rings(vec![square.clone()]), vec![square]);
    }

    #[test]
    fn joins_ways_including_reversed_ones() {
        let a = vec![p(0., 0.), p(0., 1.), p(1., 1.)];
        let b = vec![p(0., 0.), p(1., 0.), p(1., 1.)]; // runs the "wrong" way
        let rings = assemble_rings(vec![a, b]);
        assert_eq!(rings.len(), 1);
        assert!(is_closed(&rings[0]));
        assert_eq!(rings[0].len(), 5);
    }

    #[test]
    fn drops_rings_that_cannot_close() {
        let a = vec![p(0., 0.), p(0., 1.), p(1., 1.)];
        let b = vec![p(5., 5.), p(6., 6.)];
        assert!(assemble_rings(vec![a, b]).is_empty());
    }

    #[test]
    fn builds_outer_and_inner_rings() {
        let outer_top = vec![p(0., 0.), p(0., 10.), p(10., 10.)];
        let outer_bottom = vec![p(10., 10.), p(10., 0.), p(0., 0.)];
        let inner = vec![p(4., 4.), p(4., 6.), p(6., 6.), p(6., 4.), p(4., 4.)];
        assert_eq!(
            assemble_rings(vec![outer_top, inner, outer_bottom]).len(),
            2
        );
    }
}
