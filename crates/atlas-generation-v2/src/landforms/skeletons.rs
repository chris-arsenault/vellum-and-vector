//! Crest-network builders for dendritic mountain massifs and broken cuesta arcs.
use super::*;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::landforms::{fields::LandformFields, mountain_form::MountainForm};
    use crate::scale::WorldFrame;
    use atlas_spatial::geometry::NativeGeos;

    fn form(kind: Shape) -> Form {
        Form {
            framework: None,
            id: Id::from_name("skeleton"),
            kind,
            center: [0., 0.],
            bearing: 0.,
            length: 120_000.,
            width: 32_000.,
            asymmetry: 0.,
            height: 2_000.,
            ridges: Graph::default(),
            pinned: false,
        }
    }

    #[test]
    fn dendrites_branch_from_spurs_as_well_as_from_the_main_crest() {
        let mut massif = form(Shape::Range);
        massif.ridges = Graph::drawn(massif.id, &[[-120_000., 0.], [120_000., 0.]], 1.).unwrap();
        let main: Vec<Id> = massif.ridges.nodes.keys().copied().collect();
        massif.dendrites(9, 3);
        let branch_points = massif
            .ridges
            .nodes
            .keys()
            .filter(|id| !main.contains(id) && massif.ridges.incident(**id).count() > 2)
            .count();
        assert!(branch_points > 0, "no second-order spurs");
        assert!(massif.ridges.edges.iter().any(|e| e.attribute < 0.7));
    }

    #[test]
    fn fold_thrust_belt_gabor_field_produces_interfering_anticlines_without_parallel_bars() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(-150_000., -80_000., 150_000., 80_000.);
        let mut folds = form(Shape::FoldBelt);
        folds.ridges = Graph::drawn(folds.id, &[[-110_000., 0.], [110_000., 0.]], 1.).unwrap();
        let outline = atlas_map::regions::rectangle(Bounds(-120_000., -32_000., 120_000., 32_000.));
        folds.framework = Some(Framework::Orogen {
            outline,
            bounds: Bounds(-120_000., -32_000., 120_000., 32_000.),
            form: MountainForm::FoldThrustBelt,
            coarsest_m: 24_000.,
            tilt: 0.,
            branching: 3,
            stations: std::collections::BTreeMap::new(),
        });
        let arc_f = Arc::new(folds);
        let spine = arc_f.ridge_index();
        let world = WorldFrame {
            bounds: frame,
            geography: None,
        };
        let fields = LandformFields::new(
            &k,
            17,
            world,
            frame,
            std::slice::from_ref(&arc_f),
            0.65,
            250.,
            None,
        )
        .unwrap();
        let heights: Vec<f64> = (-30..=30)
            .map(|i| {
                fields
                    .evaluate_relief(0, &arc_f, &spine, world, [0., f64::from(i) * 1_000.], 250.)
                    .unwrap()
            })
            .collect();
        let peaks = heights
            .windows(3)
            .filter(|w| w[1] > w[0] && w[1] > w[2] && w[1] > 350.)
            .count();
        assert!(
            peaks >= 3,
            "expected >= 3 interfering Gabor anticline crests across fold belt, got {peaks}"
        );
    }
}
