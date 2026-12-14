//! Plane geometry the shore model needs: arc positions, normals, resampling and a
//! segment index for crossing and clearance tests.
use atlas_map::{spatial::BoundsIndex, Bounds};

pub type Point = [f64; 2];

pub fn distance(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

/// Arc length from the start to each vertex.
pub fn arcs(c: &[Point]) -> Vec<f64> {
    let mut out = Vec::with_capacity(c.len());
    let mut s = 0.;
    for (i, &p) in c.iter().enumerate() {
        if i > 0 {
            s += distance(c[i - 1], p);
        }
        out.push(s);
    }
    out
}

/// The point at arc position `s` and the index of the vertex before it.
pub fn at_arc(c: &[Point], arcs: &[f64], s: f64) -> (Point, usize) {
    let i = arcs.partition_point(|&a| a <= s).clamp(1, c.len() - 1) - 1;
    let span = arcs[i + 1] - arcs[i];
    let t = if span > 0. {
        ((s - arcs[i]) / span).clamp(0., 1.)
    } else {
        0.
    };
    (
        [
            c[i][0] + (c[i + 1][0] - c[i][0]) * t,
            c[i][1] + (c[i + 1][1] - c[i][1]) * t,
        ],
        i,
    )
}

/// The unit normal to the left of the direction from `a` to `b`.
pub fn left_of(a: Point, b: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = dx.hypot(dy).max(1e-12);
    [-dy / l, dx / l]
}

/// The course with extra vertices so no step exceeds `step`; existing vertices stay.
pub fn densify(c: &[Point], step: f64) -> Vec<Point> {
    let mut out = Vec::with_capacity(c.len());
    for (i, &p) in c.iter().enumerate() {
        if i > 0 {
            let a = c[i - 1];
            let n = (distance(a, p) / step).ceil() as usize;
            for k in 1..n {
                let t = k as f64 / n as f64;
                out.push([a[0] + (p[0] - a[0]) * t, a[1] + (p[1] - a[1]) * t]);
            }
        }
        out.push(p);
    }
    out
}

fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Segments [a, b] and [c, d] cross or touch away from shared endpoints.
pub fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (d1, d2) = (cross(c, d, a), cross(c, d, b));
    let (d3, d4) = (cross(a, b, c), cross(a, b, d));
    ((d1 > 0.) != (d2 > 0.))
        && ((d3 > 0.) != (d4 > 0.))
        && d1 != 0.
        && d2 != 0.
        && d3 != 0.
        && d4 != 0.
}

/// The distance from `p` to the segment [a, b].
pub fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let q = d[0] * d[0] + d[1] * d[1];
    let t = if q > 0. {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / q).clamp(0., 1.)
    } else {
        0.
    };
    distance(p, [a[0] + d[0] * t, a[1] + d[1] * t])
}

/// Whether `p` lies inside the closed polygon `ring` (even-odd).
pub fn inside(ring: &[Point], p: Point) -> bool {
    let mut odd = false;
    let mut j = ring.len() - 1;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// Whether [a, b] crosses any of `near` that `skip` does not exclude.
pub fn crosses_any(near: &[Segment], a: Point, b: Point, skip: impl Fn(&Segment) -> bool) -> bool {
    near.iter().any(|s| !skip(s) && crosses(a, b, s.a, s.b))
}

/// Whether any of `near` that `skip` does not exclude lies within `reach` of `p`.
pub fn within_reach(
    near: &[Segment],
    p: Point,
    reach: f64,
    skip: impl Fn(&Segment) -> bool,
) -> bool {
    near.iter()
        .any(|s| !skip(s) && to_segment(p, s.a, s.b) < reach)
}

/// One indexed segment: the `order`th of polyline `owner`.
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    pub owner: usize,
    pub order: usize,
    pub a: Point,
    pub b: Point,
}

/// Segments of many polylines in the shared spatial kernel's R-tree.
#[derive(Default)]
pub struct Segments {
    index: BoundsIndex,
    items: Vec<Segment>,
    /// Per owner: first item, segment count and whether it closes on itself.
    owners: Vec<(usize, usize, bool)>,
}

fn bounds(a: Point, b: Point, pad: f64) -> Bounds {
    Bounds(
        a[0].min(b[0]) - pad,
        a[1].min(b[1]) - pad,
        a[0].max(b[0]) + pad,
        a[1].max(b[1]) + pad,
    )
}

impl Segments {
    /// Index polylines in order; a closed one also joins its last vertex to its first.
    pub fn of<'a>(lines: impl IntoIterator<Item = (&'a [Point], bool)>) -> Self {
        let mut items = Vec::new();
        let mut owners = Vec::new();
        for (line, closed) in lines {
            let owner = owners.len();
            let n = line.len();
            let count = if closed { n } else { n.saturating_sub(1) };
            owners.push((items.len(), count, closed));
            items.extend((0..count).map(|order| Segment {
                owner,
                order,
                a: line[order],
                b: line[(order + 1) % n],
            }));
        }
        Self {
            index: BoundsIndex::bulk(items.iter().map(|s| bounds(s.a, s.b, 0.)).collect()),
            items,
            owners,
        }
    }
    /// Add one polyline as the next owner and return its owner number.
    pub fn add(&mut self, line: &[Point], closed: bool) -> usize {
        let owner = self.owners.len();
        let n = line.len();
        let count = if closed { n } else { n.saturating_sub(1) };
        self.owners.push((self.items.len(), count, closed));
        for order in 0..count {
            let (a, b) = (line[order], line[(order + 1) % n]);
            self.index.push(bounds(a, b, 0.));
            self.items.push(Segment { owner, order, a, b });
        }
        owner
    }
    fn near(&self, b: Bounds) -> impl Iterator<Item = &Segment> {
        self.index.query(b).into_iter().map(|i| &self.items[i])
    }
    /// Whether two segments of one owner share a vertex.
    pub fn adjacent(&self, x: &Segment, y: &Segment) -> bool {
        if x.owner != y.owner {
            return false;
        }
        let (_, count, closed) = self.owners[x.owner];
        let d = x.order.abs_diff(y.order);
        d <= 1 || (closed && d == count - 1)
    }
    /// Whether [a, b] crosses a segment `skip` does not exclude.
    pub fn crossed(&self, a: Point, b: Point, skip: impl Fn(&Segment) -> bool) -> bool {
        self.near(bounds(a, b, 0.))
            .any(|s| !skip(s) && crosses(a, b, s.a, s.b))
    }
    /// The distance from `p` to the nearest segment `skip` does not exclude, if one lies
    /// within `reach`.
    pub fn nearest(
        &self,
        p: Point,
        reach: f64,
        skip: impl Fn(&Segment) -> bool,
    ) -> Option<(f64, Segment)> {
        self.near(bounds(p, p, reach))
            .filter(|s| !skip(s))
            .map(|s| (to_segment(p, s.a, s.b), *s))
            .filter(|(d, _)| *d <= reach)
            .min_by(|x, y| x.0.total_cmp(&y.0))
    }
    /// The nearest segment `skip` does not exclude, searching outward from `start` up to
    /// `reach`.
    pub fn nearest_widening(
        &self,
        p: Point,
        start: f64,
        reach: f64,
        skip: impl Fn(&Segment) -> bool,
    ) -> Option<(f64, Segment)> {
        let mut r = start.min(reach);
        loop {
            if let Some(found) = self.nearest(p, r, &skip) {
                return Some(found);
            }
            if r >= reach {
                return None;
            }
            r = (r * 2.).min(reach);
        }
    }
    /// Whether `p` lies to the right of the nearest line within `reach`, the side away
    /// from a line's left. Lines are taken to keep one thing on their left throughout.
    /// The search widens from `start`.
    pub fn right_of(&self, p: Point, reach: f64, start: f64) -> Option<bool> {
        self.right_of_owners(p, reach, start, |_| true)
    }
    /// As [`Segments::right_of`], among the lines whose owner `keep` holds.
    pub fn right_of_owners(
        &self,
        p: Point,
        reach: f64,
        start: f64,
        keep: impl Fn(usize) -> bool,
    ) -> Option<bool> {
        let (_, s) = self.nearest_widening(p, start, reach, |s| !keep(s.owner))?;
        let right = |s: &Segment| cross(s.a, s.b, p) < 0.;
        let d = [s.b[0] - s.a[0], s.b[1] - s.a[1]];
        let q = d[0] * d[0] + d[1] * d[1];
        let t = if q > 0. {
            ((p[0] - s.a[0]) * d[0] + (p[1] - s.a[1]) * d[1]) / q
        } else {
            0.
        };
        let (start, count, closed) = self.owners[s.owner];
        let neighbour = if t <= 0. && (s.order > 0 || closed) {
            Some((s.order + count - 1) % count)
        } else if t >= 1. && (s.order + 1 < count || closed) {
            Some((s.order + 1) % count)
        } else {
            None
        };
        let Some(other) = neighbour.map(|o| self.items[start + o]) else {
            return Some(right(&s));
        };
        let (before, after) = if t <= 0. { (other, s) } else { (s, other) };
        let left_turn = cross(before.a, before.b, after.b) > 0.;
        Some(if left_turn {
            right(&before) || right(&after)
        } else {
            right(&before) && right(&after)
        })
    }
    /// The segments near `b`, gathered once for many tests in one place.
    pub fn gather(&self, b: Bounds) -> Vec<Segment> {
        self.near(b).copied().collect()
    }
    /// Every pair of crossing segments that do not share a vertex.
    pub fn crossings(&self) -> Vec<(Segment, Segment)> {
        let mut out = Vec::new();
        let mut found = Vec::new();
        for (i, x) in self.items.iter().enumerate() {
            self.index.query_into(bounds(x.a, x.b, 0.), &mut found);
            for &j in &found {
                let y = &self.items[j];
                if j > i && !self.adjacent(x, y) && crosses(x.a, x.b, y.a, y.b) {
                    out.push((*x, *y));
                }
            }
        }
        out
    }
    /// Crossings of the listed segments, given as (owner, order), with any segment that
    /// shares no vertex with them.
    pub fn crossings_of(&self, which: &[(usize, usize)]) -> Vec<(Segment, Segment)> {
        let mut out = Vec::new();
        let mut found = Vec::new();
        for &(owner, order) in which {
            let x = &self.items[self.owners[owner].0 + order];
            self.index.query_into(bounds(x.a, x.b, 0.), &mut found);
            for &j in &found {
                let y = &self.items[j];
                if !self.adjacent(x, y) && crosses(x.a, x.b, y.a, y.b) {
                    out.push((*x, *y));
                }
            }
        }
        out
    }
    /// Segments with an endpoint inside `bounds`.
    pub fn within(&self, b: Bounds) -> impl Iterator<Item = &Segment> {
        self.near(b)
    }
}
