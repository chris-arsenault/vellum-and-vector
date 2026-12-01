//! The crest networks that distinguish kinds of mountain: a dendritic massif whose
//! spurs branch again, folds standing side by side in echelon along a curving strike,
//! fault blocks tilted alternately, and the broken arcs of cuestas about a basin.
use super::*;
use crate::spatial::smooth;

impl Form {
    fn heading_at(&self, id: Id) -> f64 {
        self.ridges
            .incident(id)
            .next()
            .map_or(self.bearing, |edge| {
                let a = self.ridges.nodes[&edge.from];
                let b = self.ridges.nodes[&edge.to];
                (b[1] - a[1]).atan2(b[0] - a[0])
            })
    }
    fn merge(&mut self, graph: Graph<f64>) {
        self.ridges.nodes.extend(graph.nodes);
        self.ridges.edges.extend(graph.edges);
    }
    /// Spurs off the main crest, then spurs off those, each shorter and lower.
    pub(super) fn dendrites(&mut self, seed: u64, branching: u8) {
        let draw = Chance::for_seed(seed, "landform.dendrite");
        let mut stems: Vec<Id> = self.ridges.nodes.keys().copied().collect();
        for level in 1..=2_u8 {
            let known: Vec<Id> = self.ridges.nodes.keys().copied().collect();
            let first = self.ridges.edges.len();
            let count = usize::from(branching) * usize::from(1 + level);
            for i in 0..count {
                let r = draw.nth(i32::from(level) * 100 + i as i32);
                let Some(&id) = stems.get(r.one_of([0., 0.], stems.len())) else {
                    break;
                };
                let side = if r.unit([1., 0.]) < 0.5 { 1. } else { -1. };
                let heading = self.heading_at(id) + side * r.between([2., 0.], [0.5, 1.4]);
                let root = Node {
                    id,
                    position: self.ridges.nodes[&id],
                };
                let step = self.length / (11. * f64::from(level));
                let steps = 3 + r.one_of([3., 0.], 3) as u8;
                self.branch(
                    root,
                    heading,
                    step,
                    seed ^ (u64::from(level) << 32) ^ i as u64,
                    steps,
                );
            }
            for e in &mut self.ridges.edges[first..] {
                e.attribute *= 0.8_f64.powi(i32::from(level));
            }
            stems = self
                .ridges
                .nodes
                .keys()
                .filter(|k| known.binary_search(k).is_err())
                .copied()
                .collect();
            if stems.is_empty() {
                break;
            }
        }
    }
    /// Crests side by side along a curving strike. Folds stand in echelon, each
    /// beginning and ending at its own place along the belt and wandering a little;
    /// fault blocks are straighter and tilt alternately one way and the other.
    pub(super) fn parallels(&mut self, seed: u64, blocks: bool) {
        let draw = Chance::for_seed(seed, "landform.parallels");
        let n = if blocks {
            3 + draw.one_of([0., 0.], 4)
        } else {
            4 + draw.one_of([0., 0.], 5)
        };
        let crest = self.width * if blocks { 0.45 } else { 0.3 };
        let spacing = crest * if blocks { 3.4 } else { 2.5 };
        // The strike as a walked axis through the centre.
        let stations = 14;
        let step = self.length * 2. / f64::from(stations);
        let (s, c) = self.bearing.sin_cos();
        let mut walker = crate::chance::Walker {
            point: [
                self.center[0] - c * self.length,
                self.center[1] - s * self.length,
            ],
            heading: self.bearing,
        };
        let mut axis = vec![(walker.point, walker.heading)];
        for k in 0..stations {
            walker.advance(0.22 * draw.signed([f64::from(k), 1.]), step);
            axis.push((walker.point, walker.heading));
        }
        let wander = draw.nth(3).noise(self.length * 0.5, 2);
        self.ridges = Graph::default();
        let middle = (n as f64 - 1.) / 2.;
        for k in 0..n {
            let r = draw.nth(10 + k as i32);
            let offset = (k as f64 - middle) * spacing + r.signed([0., 0.]) * spacing * 0.25;
            let span = [
                r.between([1., 0.], [0., 0.35]),
                r.between([2., 0.], [0.65, 1.]),
            ];
            let mut points: Vec<Point> = axis
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    let t = *i as f64 / f64::from(stations);
                    (span[0]..=span[1]).contains(&t)
                })
                .map(|(_, &(p, h))| {
                    let bend = if blocks {
                        0.
                    } else {
                        0.5 * spacing * wander.signed(p)
                    };
                    let lateral = offset + bend;
                    [p[0] - h.sin() * lateral, p[1] + h.cos() * lateral]
                })
                .collect();
            if blocks && k % 2 == 1 {
                points.reverse();
            }
            // Folds stand highest in the core of the belt.
            let height = r.between([3., 0.], [0.55, 1.])
                * if blocks {
                    1.
                } else {
                    1. - 0.4 * (k as f64 - middle).abs() / n as f64
                };
            let id = Id::v5(self.id, &(k as u64).to_be_bytes());
            if let Ok(graph) = Graph::drawn(id, &points, height) {
                self.merge(graph);
            }
        }
        self.width = crest;
    }
    /// The broken arcs of resistant beds dipping into a basin: each a ridge with a
    /// steep outward face, nested about the basin's centre.
    pub(super) fn arcs(&mut self, seed: u64) {
        let draw = Chance::for_seed(seed, "landform.cuesta");
        let n = 2 + draw.one_of([0., 0.], 3);
        let start = draw.angle([1., 0.]);
        let sweep = draw.between([2., 0.], [1.6, 3.8]);
        let wobble = draw.nth(4).noise(0.6, 4);
        let gaps = draw.nth(5).noise(0.5, 2);
        let radius = self.length * 0.9;
        let crest = self.width * 0.5;
        self.ridges = Graph::default();
        for k in 0..n {
            let r = draw.nth(10 + k as i32);
            let rho = radius * (0.45 + 0.22 * k as f64);
            let count = (sweep * rho / (crest * 1.6)).ceil().clamp(6., 60.) as usize;
            let ring = k as f64 + 1.;
            // Streams breach each ridge where the gap field is high, leaving segments.
            let mut piece: Vec<Point> = vec![];
            let mut pieces = vec![];
            for i in 0..=count {
                let a = start + 0.25 * k as f64 + sweep * i as f64 / count as f64;
                let q = [a.cos() * ring, a.sin() * ring];
                if gaps.signed(q) > 0.25 {
                    pieces.push(std::mem::take(&mut piece));
                    continue;
                }
                let rr = rho * (1. + 0.18 * wobble.signed(q));
                piece.push([self.center[0] + rr * a.cos(), self.center[1] + rr * a.sin()]);
            }
            pieces.push(piece);
            for (j, points) in pieces.into_iter().filter(|p| p.len() > 1).enumerate() {
                let id = Id::v5(
                    self.id,
                    &[(k as u64).to_be_bytes(), (j as u64).to_be_bytes()].concat(),
                );
                if let Ok(graph) = Graph::drawn(id, &points, r.between([0., 0.], [0.6, 1.])) {
                    self.merge(graph);
                }
            }
        }
        self.width = crest;
    }
}

/// An uplifted dome: a broad swell whose eroded layers stand as hogback rings, steep
/// toward the core, cut into segments by radial streams.
pub(super) fn dome(r: f64, theta: f64, grain: f64) -> f64 {
    let swell = (1. - r * r).max(0.).powf(1.5) * 0.55;
    let ring = |rho: f64| smooth((r - rho + 0.05) / 0.025) * smooth((rho + 0.07 - r) / 0.06);
    let hogbacks = 0.32 * (ring(0.52) + 0.8 * ring(0.72) + 0.6 * ring(0.88));
    let gaps = 1. - 0.6 * (0.5 + 0.5 * (7. * theta + 2. * grain).cos()).powi(6);
    swell * (0.9 + 0.15 * grain) + hogbacks * gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(kind: Shape) -> Form {
        Form {
            framework: None,
            id: Id::from_name("skeleton"),
            kind,
            center: [0., 0.],
            bearing: 0.,
            length: 200_000.,
            width: 60_000.,
            asymmetry: 0.,
            height: 2_000.,
            ridges: Graph::default(),
            pinned: false,
        }
    }

    /// Crest heights along a line across the strike through the centre.
    fn crossings(f: &Form) -> usize {
        let index = f.ridges.index();
        let heights: Vec<f64> = (-100..=100)
            .map(|i| f.sample_profile([0., f64::from(i) * 2_000.], &index, 1.))
            .collect();
        heights
            .windows(3)
            .filter(|w| w[1] > w[0] && w[1] > w[2] && w[1] > 200.)
            .count()
    }

    #[test]
    fn a_fold_belt_has_several_parallel_crests_where_a_range_has_one_axis() {
        let mut folds = form(Shape::FoldBelt);
        folds.parallels(5, false);
        let mut range = form(Shape::Range);
        range.ridges = Graph::drawn(range.id, &[[-200_000., 0.], [200_000., 0.]], 1.).unwrap();
        assert!(crossings(&folds) >= 3, "{} fold crests", crossings(&folds));
        assert!(crossings(&range) <= 2, "{} range crests", crossings(&range));
    }

    #[test]
    fn dendrites_branch_from_spurs_as_well_as_from_the_main_crest() {
        let mut massif = form(Shape::Range);
        massif.ridges = Graph::drawn(massif.id, &[[-200_000., 0.], [200_000., 0.]], 1.).unwrap();
        let main: Vec<Id> = massif.ridges.nodes.keys().copied().collect();
        massif.dendrites(9, 3);
        // Some spur starts on a node that was itself made by a spur.
        let branch_points = massif
            .ridges
            .nodes
            .keys()
            .filter(|id| !main.contains(id) && massif.ridges.incident(**id).count() > 2)
            .count();
        assert!(branch_points > 0, "no second-order spurs");
        assert!(massif.ridges.edges.iter().any(|e| e.attribute < 0.7));
    }
}
