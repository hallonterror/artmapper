//! Planar geometry on the poster, in millimetres: clipping and simplification.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

impl Pt {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Pt,
    pub max: Pt,
}

impl Bounds {
    pub fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Self {
        Self {
            min: Pt::new(min_x, min_y),
            max: Pt::new(max_x, max_y),
        }
    }

    pub fn width(&self) -> f64 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f64 {
        self.max.y - self.min.y
    }

    fn of_points(points: &[Pt]) -> Option<Self> {
        let first = *points.first()?;
        Some(points.iter().fold(
            Self {
                min: first,
                max: first,
            },
            |b, p| {
                Self::new(
                    b.min.x.min(p.x),
                    b.min.y.min(p.y),
                    b.max.x.max(p.x),
                    b.max.y.max(p.y),
                )
            },
        ))
    }

    fn intersects(&self, other: &Self) -> bool {
        self.min.x <= other.max.x
            && other.min.x <= self.max.x
            && self.min.y <= other.max.y
            && other.min.y <= self.max.y
    }

    fn contains_bounds(&self, other: &Self) -> bool {
        self.min.x <= other.min.x
            && self.min.y <= other.min.y
            && other.max.x <= self.max.x
            && other.max.y <= self.max.y
    }
}

/// Clips a polyline to a rectangle. A line that leaves and re-enters comes
/// back as several pieces.
pub fn clip_polyline(points: &[Pt], clip: &Bounds) -> Vec<Vec<Pt>> {
    let Some(bounds) = Bounds::of_points(points) else {
        return Vec::new();
    };
    if !clip.intersects(&bounds) {
        return Vec::new();
    }
    if clip.contains_bounds(&bounds) {
        return vec![points.to_vec()];
    }

    let mut pieces = Vec::new();
    let mut current: Vec<Pt> = Vec::new();
    for pair in points.windows(2) {
        match clip_segment(pair[0], pair[1], clip) {
            Some((a, b)) => {
                if current.last() != Some(&a) {
                    if current.len() >= 2 {
                        pieces.push(std::mem::take(&mut current));
                    }
                    current.clear();
                    current.push(a);
                }
                current.push(b);
            }
            None => {
                if current.len() >= 2 {
                    pieces.push(std::mem::take(&mut current));
                }
                current.clear();
            }
        }
    }
    if current.len() >= 2 {
        pieces.push(current);
    }
    pieces
}

/// Liang–Barsky segment clipping.
fn clip_segment(a: Pt, b: Pt, clip: &Bounds) -> Option<(Pt, Pt)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-dx, a.x - clip.min.x),
        (dx, clip.max.x - a.x),
        (-dy, a.y - clip.min.y),
        (dy, clip.max.y - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    let at = |t: f64| Pt::new(a.x + t * dx, a.y + t * dy);
    Some((
        if t0 > 0.0 { at(t0) } else { a },
        if t1 < 1.0 { at(t1) } else { b },
    ))
}

/// Clips a closed ring to a rectangle (Sutherland–Hodgman). The result may
/// run along the rectangle edge where the shape was cut, which is fine for
/// filling.
pub fn clip_ring(ring: &[Pt], clip: &Bounds) -> Vec<Pt> {
    let Some(bounds) = Bounds::of_points(ring) else {
        return Vec::new();
    };
    if !clip.intersects(&bounds) {
        return Vec::new();
    }
    if clip.contains_bounds(&bounds) {
        return ring.to_vec();
    }

    let mut points: Vec<Pt> = ring.to_vec();
    if points.first() == points.last() {
        points.pop();
    }
    type Inside = fn(Pt, &Bounds) -> bool;
    type Cross = fn(Pt, Pt, &Bounds) -> Pt;
    let edges: [(Inside, Cross); 4] = [
        (|p, c| p.x >= c.min.x, |a, b, c| lerp_x(a, b, c.min.x)),
        (|p, c| p.x <= c.max.x, |a, b, c| lerp_x(a, b, c.max.x)),
        (|p, c| p.y >= c.min.y, |a, b, c| lerp_y(a, b, c.min.y)),
        (|p, c| p.y <= c.max.y, |a, b, c| lerp_y(a, b, c.max.y)),
    ];
    for (inside, cross) in edges {
        if points.is_empty() {
            break;
        }
        let input = std::mem::take(&mut points);
        let mut prev = *input.last().expect("non-empty");
        for &p in &input {
            match (inside(prev, clip), inside(p, clip)) {
                (true, true) => points.push(p),
                (true, false) => points.push(cross(prev, p, clip)),
                (false, true) => {
                    points.push(cross(prev, p, clip));
                    points.push(p);
                }
                (false, false) => {}
            }
            prev = p;
        }
    }
    if points.len() < 3 {
        return Vec::new();
    }
    points.push(points[0]);
    points
}

fn lerp_x(a: Pt, b: Pt, x: f64) -> Pt {
    let t = (x - a.x) / (b.x - a.x);
    Pt::new(x, a.y + t * (b.y - a.y))
}

fn lerp_y(a: Pt, b: Pt, y: f64) -> Pt {
    let t = (y - a.y) / (b.y - a.y);
    Pt::new(a.x + t * (b.x - a.x), y)
}

/// Douglas–Peucker simplification: drops points closer than `tolerance` to
/// the simplified line. Keeps the first and last point.
pub fn simplify(points: &[Pt], tolerance: f64) -> Vec<Pt> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((first, last)) = stack.pop() {
        let mut max_dist = 0.0;
        let mut index = first;
        for i in first + 1..last {
            let d = segment_distance(points[i], points[first], points[last]);
            if d > max_dist {
                max_dist = d;
                index = i;
            }
        }
        if max_dist > tolerance {
            keep[index] = true;
            stack.push((first, index));
            stack.push((index, last));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

fn segment_distance(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    };
    let (cx, cy) = (a.x + t * dx, a.y + t * dy);
    ((p.x - cx).powi(2) + (p.y - cy).powi(2)).sqrt()
}

/// Absolute area of a ring (shoelace formula).
pub fn ring_area(ring: &[Pt]) -> f64 {
    let sum: f64 = ring
        .windows(2)
        .map(|w| w[0].x * w[1].y - w[1].x * w[0].y)
        .sum();
    (sum / 2.0).abs()
}

/// Length of a polyline.
pub fn line_length(points: &[Pt]) -> f64 {
    points
        .windows(2)
        .map(|w| ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Bounds {
        Bounds::new(0.0, 0.0, 10.0, 10.0)
    }

    #[test]
    fn line_inside_is_unchanged() {
        let line = vec![Pt::new(1., 1.), Pt::new(5., 5.), Pt::new(9., 2.)];
        assert_eq!(clip_polyline(&line, &clip()), vec![line]);
    }

    #[test]
    fn line_crossing_is_cut_at_the_edge() {
        let line = vec![Pt::new(-5., 5.), Pt::new(5., 5.)];
        assert_eq!(
            clip_polyline(&line, &clip()),
            vec![vec![Pt::new(0., 5.), Pt::new(5., 5.)]]
        );
    }

    #[test]
    fn line_leaving_and_returning_gives_two_pieces() {
        let line = vec![
            Pt::new(2., 5.),
            Pt::new(15., 5.),
            Pt::new(15., 8.),
            Pt::new(2., 8.),
        ];
        let pieces = clip_polyline(&line, &clip());
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[0], vec![Pt::new(2., 5.), Pt::new(10., 5.)]);
        assert_eq!(pieces[1], vec![Pt::new(10., 8.), Pt::new(2., 8.)]);
    }

    #[test]
    fn line_outside_disappears() {
        let line = vec![Pt::new(20., 20.), Pt::new(30., 30.)];
        assert!(clip_polyline(&line, &clip()).is_empty());
    }

    #[test]
    fn ring_overlapping_edge_is_cut() {
        let square = vec![
            Pt::new(5., 5.),
            Pt::new(15., 5.),
            Pt::new(15., 15.),
            Pt::new(5., 15.),
            Pt::new(5., 5.),
        ];
        let clipped = clip_ring(&square, &clip());
        assert!((ring_area(&clipped) - 25.0).abs() < 1e-9);
        assert_eq!(clipped.first(), clipped.last());
    }

    #[test]
    fn ring_outside_disappears() {
        let square = vec![
            Pt::new(20., 20.),
            Pt::new(30., 20.),
            Pt::new(30., 30.),
            Pt::new(20., 20.),
        ];
        assert!(clip_ring(&square, &clip()).is_empty());
    }

    #[test]
    fn simplify_drops_nearly_straight_points() {
        let line = vec![
            Pt::new(0., 0.),
            Pt::new(1., 0.01),
            Pt::new(2., 0.),
            Pt::new(3., 5.),
        ];
        assert_eq!(
            simplify(&line, 0.1),
            vec![Pt::new(0., 0.), Pt::new(2., 0.), Pt::new(3., 5.)]
        );
    }

    #[test]
    fn measures_area_and_length() {
        let square = vec![
            Pt::new(0., 0.),
            Pt::new(2., 0.),
            Pt::new(2., 2.),
            Pt::new(0., 2.),
            Pt::new(0., 0.),
        ];
        assert_eq!(ring_area(&square), 4.0);
        assert_eq!(line_length(&square), 8.0);
    }
}
