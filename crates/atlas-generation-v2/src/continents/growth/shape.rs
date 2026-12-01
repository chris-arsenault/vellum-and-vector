//! The growth flood realising constructed continental bodies on small meshes. Each
//! check compares a body with and without one of its mechanisms.
use super::super::body::{detail, Body, Coast, Limb};
use super::*;
use crate::chance::{Patches, Warp};
use atlas_gis::geometry::NativeGeos;

const KM: f64 = 1_000.;
const FRAME: Bounds = Bounds(0., 0., 1_600. * KM, 800. * KM);

fn world() -> WorldFrame {
    WorldFrame {
        bounds: FRAME,
        geography: None,
    }
}

fn body(limbs: Vec<Limb>, cell: f64, jagged: f64, rough: f64) -> Body {
    let roll = Chance::for_seed(9, "constructed body");
    Body {
        limbs,
        warp: Warp::new([roll.nth(1), roll.nth(2)], 900. * KM, 2),
        bend: 0.,
        form: roll.nth(3).noise(140. * KM, 3),
        coast: Coast {
            character: Patches::of(roll.nth(4).noise(300. * KM, 2)),
            jagged,
            rough,
            smooth: 0.,
            detail: detail(roll.nth(5), (rough * 3.).max(cell)),
        },
        cell,
    }
}

struct Grown {
    mesh: Mesh,
    front: Front,
}
impl Grown {
    fn new(k: &NativeGeos, dims: (usize, usize), area: f64, shape: impl Fn(f64) -> Body) -> Self {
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
            body: shape(mesh.cell_area.sqrt()),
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
    let joined = Grown::new(&k, (160, 80), area, |cell| {
        body(vec![blocks[0], blocks[1], bridge], cell, 0., 0.)
    });
    let land = joined.land(&k);
    assert!(joined.covers(from_centre(500.)));
    assert!(joined.covers(from_centre(-100.)));
    assert_eq!(polygons(&land).unwrap().len(), 1);
    assert!(parts(&k, &land, 45. * KM) >= 2, "the bridge is a neck");
    // A single block of the same area has no neck to cut.
    let single = Grown::new(&k, (160, 80), area, |cell| {
        body(
            vec![Limb::even(
                [0., 0.],
                [0., 0.],
                (area / std::f64::consts::PI).sqrt(),
            )],
            cell,
            0.,
            0.,
        )
    });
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
    let armed = Grown::new(&k, (160, 80), area, |cell| {
        body(vec![block, arm], cell, 0., 0.)
    });
    let compact = Grown::new(&k, (160, 80), area, |cell| {
        body(
            vec![Limb::even(
                [0., 0.],
                [0., 0.],
                (area / std::f64::consts::PI).sqrt(),
            )],
            cell,
            0.,
            0.,
        )
    });
    assert!(armed.reach() > 480. * KM, "armed reach {}", armed.reach());
    assert!(
        compact.reach() < 320. * KM,
        "compact reach {}",
        compact.reach()
    );
}

#[test]
fn finer_growth_cells_add_coastal_detail_where_the_coast_is_jagged() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = std::f64::consts::PI * (220. * KM).powi(2);
    let shape = |rough: f64| {
        move |cell| {
            body(
                vec![Limb::even([0., 0.], [0., 0.], 220. * KM)],
                cell,
                2.,
                rough,
            )
        }
    };
    let growth = |rough: f64| {
        let length = |dims| {
            let grown = Grown::new(&k, dims, area, shape(rough));
            k.length(&k.boundary(&grown.land(&k)).unwrap().unwrap())
                .unwrap()
        };
        length((240, 120)) / length((80, 40))
    };
    let jagged = growth(45. * KM);
    let smooth = growth(0.);
    assert!(
        jagged > smooth + 0.2,
        "coast growth with resolution: jagged {jagged}, smooth {smooth}"
    );
}

#[test]
fn coast_character_confines_rough_displacement_to_jagged_reaches() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = std::f64::consts::PI * (250. * KM).powi(2);
    let shape = |rough: f64| {
        move |cell| {
            body(
                vec![Limb::even([0., 0.], [0., 0.], 250. * KM)],
                cell,
                0.5,
                rough,
            )
        }
    };
    let smooth = Grown::new(&k, (240, 120), area, shape(0.));
    let rough = Grown::new(&k, (240, 120), area, shape(45. * KM));
    let mesh = &smooth.mesh;
    let owned = |g: &Grown| {
        let mut set = vec![false; mesh.sites.len()];
        for &i in &g.front.cells {
            set[i as usize] = true;
        }
        set
    };
    let (a, b) = (owned(&smooth), owned(&rough));
    let jag = |i: usize| rough.front.body.jaggedness(world(), mesh.sites[i]) > 0.5;
    // Changed ground per cell of coast, on jagged and on smooth reaches.
    let mut changed = [0.; 2];
    let mut coast = [0.; 2];
    for i in 0..mesh.sites.len() {
        let class = usize::from(jag(i));
        if a[i] != b[i] {
            changed[class] += 1.;
        }
        if a[i] && mesh.neighbours(i).any(|n| !a[n]) {
            coast[class] += 1.;
        }
    }
    assert!(coast[0] > 10. && coast[1] > 10., "coast cells {coast:?}");
    let [smooth_rate, jagged_rate] = [changed[0] / coast[0], changed[1] / coast[1]];
    assert!(
        jagged_rate > 3. * smooth_rate,
        "changed per coast cell: jagged {jagged_rate}, smooth {smooth_rate}"
    );
}
