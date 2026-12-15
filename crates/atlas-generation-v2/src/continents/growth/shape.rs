//! The growth flood realising constructed continental bodies on small meshes. Each
//! check compares a body with and without one of its mechanisms.
use super::super::body::{Body, Limb};
use super::*;
use crate::chance::Warp;
use atlas_spatial::geometry::NativeGeos;

const KM: f64 = 1_000.;
const FRAME: Bounds = Bounds(0., 0., 1_600. * KM, 800. * KM);

fn world() -> WorldFrame {
    WorldFrame {
        bounds: FRAME,
        geography: None,
    }
}

fn body(limbs: Vec<Limb>) -> Body {
    let roll = Chance::for_seed(9, "constructed body");
    Body {
        limbs,
        warp: Warp::new([roll.nth(1), roll.nth(2)], 900. * KM, 2),
        bend: 0.,
        form: roll.nth(3).noise(140. * KM, 3),
        form_amplitude: 0.7,
    }
}

struct Grown {
    mesh: Mesh,
    front: Front,
}
impl Grown {
    fn new(k: &NativeGeos, dims: (usize, usize), area: f64, body: Body) -> Self {
        let mut mesh = Mesh::new(
            k,
            world(),
            Chance::for_seed(5, "continental allocation"),
            dims,
        )
        .unwrap();
        let centre = at(FRAME, 0.5, 0.5);
        let core = (0..mesh.sites.len())
            .min_by(|&a, &b| {
                distance(mesh.sites[a], centre).total_cmp(&distance(mesh.sites[b], centre))
            })
            .unwrap();
        let mut fronts = vec![Front {
            id: Id::NIL,
            key: 0,
            core: centre,
            target: area / mesh.cell_area,
            cells: vec![],
            candidates: BinaryHeap::new(),
            radius: area.sqrt(),
            ocean_weight: 0.,
            body,
            spent: false,
        }];
        fronts[0].annex(&mut mesh, core, 0);
        flood(&mut mesh, &mut fronts);
        let front = fronts.pop().unwrap();
        Self { mesh, front }
    }
    fn land(&self, k: &NativeGeos) -> Geometry {
        let cells: Vec<_> = self
            .front
            .cells
            .iter()
            .map(|&i| self.mesh.cells[i as usize].clone().unwrap())
            .collect();
        k.union_all(&cells).unwrap().unwrap()
    }
    fn covers(&self, p: Point) -> bool {
        self.front
            .cells
            .iter()
            .any(|&i| distance(self.mesh.sites[i as usize], p) < self.mesh.cell_area.sqrt())
    }
    fn reach(&self) -> f64 {
        self.front
            .cells
            .iter()
            .map(|&i| distance(self.mesh.sites[i as usize], at(FRAME, 0.5, 0.5)))
            .fold(0., f64::max)
    }
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn offset(dx: f64, dy: f64) -> Point {
    [dx * KM, dy * KM]
}

fn from_centre(dx: f64) -> Point {
    let c = at(FRAME, 0.5, 0.5);
    [c[0] + dx * KM, c[1]]
}

fn parts(k: &NativeGeos, land: &Geometry, erosion: f64) -> usize {
    k.buffer(land, -erosion)
        .unwrap()
        .map_or(0, |g| polygons(&g).unwrap().len())
}

#[test]
fn a_bridge_joins_two_blocks_into_one_continent_through_a_narrow_neck() {
    let k = NativeGeos::new(0.01).unwrap();
    let blocks = [
        Limb::even(offset(-100., 0.), offset(-100., 0.), 150. * KM),
        Limb::even(offset(500., 0.), offset(500., 0.), 150. * KM),
    ];
    let bridge = Limb::even(offset(50., 0.), offset(350., 0.), 18. * KM);
    let area = 2. * std::f64::consts::PI * (150. * KM).powi(2) + 300. * KM * 36. * KM;
    let joined = Grown::new(
        &k,
        (160, 80),
        area,
        body(vec![blocks[0], blocks[1], bridge]),
    );
    let land = joined.land(&k);
    assert!(joined.covers(from_centre(500.)));
    assert!(joined.covers(from_centre(-100.)));
    assert_eq!(polygons(&land).unwrap().len(), 1);
    assert!(parts(&k, &land, 45. * KM) >= 2, "the bridge is a neck");
    // A single block of the same area has no neck to cut.
    let single = Grown::new(
        &k,
        (160, 80),
        area,
        body(vec![Limb::even(
            [0., 0.],
            [0., 0.],
            (area / std::f64::consts::PI).sqrt(),
        )]),
    );
    assert_eq!(parts(&k, &single.land(&k), 45. * KM), 1);
}

#[test]
fn an_arm_carries_land_far_beyond_a_compact_block_of_the_same_area() {
    let k = NativeGeos::new(0.01).unwrap();
    let block = Limb::even([0., 0.], [0., 0.], 160. * KM);
    let arm = Limb {
        a: offset(100., 0.),
        b: offset(560., 120.),
        wa: 60. * KM,
        wb: 20. * KM,
    };
    let area = std::f64::consts::PI * (160. * KM).powi(2) + 470. * KM * 80. * KM;
    let armed = Grown::new(&k, (160, 80), area, body(vec![block, arm]));
    let compact = Grown::new(
        &k,
        (160, 80),
        area,
        body(vec![Limb::even(
            [0., 0.],
            [0., 0.],
            (area / std::f64::consts::PI).sqrt(),
        )]),
    );
    assert!(armed.reach() > 480. * KM, "armed reach {}", armed.reach());
    assert!(
        compact.reach() < 320. * KM,
        "compact reach {}",
        compact.reach()
    );
}
