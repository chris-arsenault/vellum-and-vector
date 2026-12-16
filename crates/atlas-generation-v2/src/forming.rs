//! Places formed the way continents are. A process that places areas on the map — natural
//! regions, loess sheets, wildlife ranges, lair territories, dangerous country — gives
//! this library its style of place and gets back a list of places.
//!
//! Seeds stand where an earlier feature put them or where chance scattered them. Fronts
//! set out from every seed at once and advance over the ground by least travel time: a
//! step costs its length, dragged as its direction makes it, over how readily the ground
//! is taken and sped or slowed by a noise field fixed to the world, plus the toll of any
//! boundary it crosses. In a partition every point of the ground goes to the front that
//! reaches it first, so on even ground the edge between two seeds is their bisector, and
//! a boundary tolled T metres holds a front's edge up to T / 2 back toward its own side,
//! so the edge settles on the boundary where the seeds stand within T of it; budgeted places
//! each take ground in the order they reach it until they hold their area, and most
//! ground lies in none. A place's edge is where its arrival time meets its neighbour's,
//! or its own at the moment it stopped, interpolated between the points of a working
//! mesh — never along the mesh — then moved by a fractal warp fixed to the world. The
//! ground's edge and the fixed parts it is divided into are edges exactly.
//!
//! The working mesh is a jittered lattice laid for the call alone: nothing is stored on it
//! and no other process sees it. Every draw is keyed by a position on the world or by a
//! seed's cause, so moving the ground's bounds moves nothing.
use crate::chance::{Chance, Noise, Warp};
use crate::spatial::Point;
use atlas_map::{spatial::SpatialKernel, Geometry, Id};

mod forms;
mod grow;
pub use forms::{
    around, band, corridor, corridor_by_share, halo, level, plume, reach, shore, Carry, Contour,
    Edge, Network, Way,
};
mod lattice;
mod outline;
mod refine;
mod stats;
mod tracer;
pub use outline::without_specks;
pub use stats::{statistics, Statistics};
pub use tracer::FieldTracer;

/// The ground places may take: its area, and the parts it is already divided into — a
/// parent map's places, or lines a process holds as edges outright. A place grows inside
/// one part. No parts: the area is one part.
pub struct Ground<'a> {
    pub area: &'a Geometry,
    pub parts: &'a [Geometry],
}
/// How much of the ground places take.
#[derive(Clone, Copy, Debug)]
pub enum Extent {
    /// Every point of the ground lies in one place; a place smaller than `least_km2`
    /// joins the neighbour across its weakest edge, and ground no seed reaches — an
    /// island — is a place of its own however small.
    Partition { least_km2: f64 },
    /// Each place grows to its seed's area and stops; most ground lies in none.
    Budget,
}
/// A seed an earlier feature set: where it stands, the feature that caused it, and, for
/// a budgeted place, the square kilometres it grows to and the travel in metres beyond
/// which it takes nothing — how far what it carries goes. Infinite: no such limit.
#[derive(Clone, Copy, Debug)]
pub struct Seed {
    pub at: Point,
    pub cause: Option<Id>,
    pub km2: f64,
    pub reach_m: f64,
}
/// Seeds chance scatters over each part: about one for every `km2` of it, no two closer
/// than half the side of that area, and at least one in a part no given seed stands in.
#[derive(Clone, Copy, Debug)]
pub struct Scattered {
    pub km2: f64,
}
/// A noise fixed to the world: how strong, and the breadth of its broadest swell in
/// metres; finer swells follow down to the working mesh, each half as broad and strong.
#[derive(Clone, Copy, Debug)]
pub struct Swell {
    pub strength: f64,
    pub scale_m: f64,
}
/// The process's reading of a point, taken once per mesh point.
pub type Sample<'a, S> = &'a dyn Fn(Point) -> Result<S, String>;
/// How readily a front takes ground with a reading, from nought (never) to one: the
/// process's density.
pub type Favour<'a, S> = &'a dyn Fn(&S) -> f64;
/// Per-seed favour multiplier at a reading, given the seed's index in `Style::seeds`.
/// Return `0.` to bar that seed from entering the point; values `> 0.` scale front pace
/// alongside `Style::favour`.
pub type SeedFavour<'a, S> = &'a dyn Fn(usize, &S) -> f64;
/// The toll in metres a front pays to cross from one reading to the next: nought on open
/// ground, more across a boundary the process cares about, infinite a barrier.
pub type Toll<'a, S> = &'a dyn Fn(&S, &S) -> f64;
/// How much longer a step is to a front for its direction, from the reading it leaves:
/// one when direction does not matter, more against the wind.
pub type Drag<'a, S> = &'a dyn Fn(&S, Point) -> f64;
/// The style of place a process forms. `S` is the process's own reading of a point.
pub struct Style<'a, S> {
    /// What the places are, naming the chance they draw.
    pub purpose: &'a str,
    pub seed: u64,
    /// The working mesh's coarse spacing; if zero and `detail` is set, uses `detail.base_m()`.
    pub mesh_m: f64,
    /// Optional dyadic adaptive detail map refining tolled interface squares and edge warps.
    pub detail: Option<&'a crate::detail::DetailMap>,
    pub sample: Sample<'a, S>,
    pub favour: Favour<'a, S>,
    pub toll: Toll<'a, S>,
    /// None: direction does not matter.
    pub drag: Option<Drag<'a, S>>,
    pub seeds: Vec<Seed>,
    pub scattered: Option<Scattered>,
    pub extent: Extent,
    /// How much the world's noise speeds and slows fronts: ± `strength` of their pace.
    pub pace: Swell,
    /// The warp of edges: `strength` is its greatest pull in metres. Its pull is held to a
    /// quarter of its scale so an edge never folds over itself.
    pub warp: Swell,
}
/// A place formed: its ground, the seed it grew from and the feature that set the seed,
/// a key for ties and identities, and the places it meets with the mesh steps they share.
#[derive(Clone, Debug)]
pub struct Place {
    pub geometry: Geometry,
    pub km2: f64,
    pub seed: Point,
    pub cause: Option<Id>,
    pub key: u64,
    pub neighbours: Vec<(usize, u32)>,
}

impl<S> Style<'_, S> {
    pub(crate) fn base_mesh_m(&self) -> f64 {
        if self.mesh_m.is_finite() && self.mesh_m > 0. {
            self.mesh_m
        } else {
            self.detail.map_or(0., crate::detail::DetailMap::base_m)
        }
    }
}

/// The places `style` forms on `ground`.
pub fn form<S>(
    k: &dyn SpatialKernel,
    ground: &Ground<'_>,
    style: &Style<'_, S>,
) -> Result<Vec<Place>, String> {
    form_inner(k, ground, style, None)
}

/// The places `style` forms on `ground`, multiplying each seed's favour/pace at every
/// reading by `seed_favour(seed_index, reading)` (0 bars that seed from the point).
pub fn form_by_seed<S>(
    k: &dyn SpatialKernel,
    ground: &Ground<'_>,
    style: &Style<'_, S>,
    seed_favour: SeedFavour<'_, S>,
) -> Result<Vec<Place>, String> {
    form_inner(k, ground, style, Some(seed_favour))
}

fn form_inner<S>(
    k: &dyn SpatialKernel,
    ground: &Ground<'_>,
    style: &Style<'_, S>,
    seed_favour: Option<SeedFavour<'_, S>>,
) -> Result<Vec<Place>, String> {
    let base_mesh = style.base_mesh_m();
    if !(base_mesh.is_finite() && base_mesh > 0.) {
        return Err("A working mesh needs a finite positive spacing".into());
    }
    let whole = [ground.area.clone()];
    let single_area = ground.parts.is_empty();
    let parts: &[Geometry] = if single_area { &whole } else { ground.parts };
    let area_mask = (!single_area)
        .then(|| k.prepare_area(ground.area))
        .transpose()?;
    let fields = Fields::new(style);
    let mut out: Vec<Place> = vec![];
    for part in parts {
        let clipped = match area_mask.as_ref() {
            Some(mask) => mask.intersection(part)?,
            None => Some(part.clone()),
        };
        let Some(part) = clipped.and_then(atlas_map::regions::polygon) else {
            continue;
        };
        let base = out.len();
        let mesh = lattice::Lattice::over(k, &part, style, &fields)?;
        let (grown, samples) = grow::grow(&mesh, style, &fields, seed_favour)?;
        for mut place in outline::places(
            k,
            &part,
            &mesh,
            (&grown, &samples),
            (style, seed_favour),
            &fields,
        )? {
            for n in place.neighbours.iter_mut() {
                n.0 += base;
            }
            out.push(place);
        }
    }
    Ok(out)
}

/// The noise fields fixed to the world that one style reads.
pub(crate) struct Fields {
    pace: Option<Noise>,
    warp: Option<(Warp, f64)>,
    /// Optional sub-mesh warp active inside `DetailMap` trigger bands (`detail.max_octaves() > 0`).
    fine_warp: Option<(Warp, f64)>,
    /// Draws for the lattice's jitter and scattered seeds, by world position.
    jitter: Chance,
    scatter: Chance,
}
impl Fields {
    fn new<S>(style: &Style<'_, S>) -> Self {
        let mesh_m = style.base_mesh_m();
        let chance = Chance::for_seed(style.seed, style.purpose);
        let octaves =
            |scale: f64| ((scale / mesh_m).log2().floor() as i64 + 1).clamp(1, 8) as usize;
        let pace = (style.pace.strength > 0. && style.pace.scale_m > 0.).then(|| {
            Noise::new(
                chance.nth(1),
                style.pace.scale_m,
                octaves(style.pace.scale_m),
            )
        });
        let warp = (style.warp.strength > 0. && style.warp.scale_m > 0.).then(|| {
            // Swells down to the mesh step, five at most: the slope `WARP_SLOPE` holds
            // globally injective while keeping macro warp invariant across adaptive multipliers.
            let octaves = ((style.warp.scale_m / mesh_m).log2().floor() as i64 + 1)
                .clamp(1, WARP_SWELLS) as usize;
            (
                Warp::new([chance.nth(2), chance.nth(3)], style.warp.scale_m, octaves),
                style.warp.strength.min(WARP_SLOPE * style.warp.scale_m),
            )
        });
        let fine_warp = style
            .detail
            .filter(|d| d.max_octaves() > 0 && style.warp.strength > 0. && mesh_m > 0.)
            .map(|d| {
                let fine_octaves = (d.max_octaves() as usize).clamp(1, WARP_SWELLS as usize);
                let fine_pull = (style.warp.strength * 0.35).min(WARP_SLOPE * 0.5 * mesh_m);
                (
                    Warp::new([chance.nth(5), chance.nth(6)], mesh_m, fine_octaves),
                    fine_pull,
                )
            });
        Self {
            pace,
            warp,
            fine_warp,
            jitter: Chance::for_seed(style.seed, "forming lattice"),
            scatter: chance.nth(4),
        }
    }
    /// The pace the world's noise gives a front at `p`, about one.
    fn pace<S>(&self, style: &Style<'_, S>, p: Point) -> f64 {
        self.pace.map_or(1., |n| {
            (1. + style.pace.strength * n.signed(p)).max(MIN_PACE)
        })
    }
}
/// The most swells the edge warp has.
const WARP_SWELLS: i64 = 5;
/// The warp's greatest pull over its broadest swell. The warp's steepest slope is under
/// five times its pull over its scale for up to `WARP_SWELLS` swells (the test below), so at a tenth it moves no two points apart or together by more than half
/// their distance; its hold fading over two pulls near a part's edge adds at most
/// another half. Moving every point by less than it moves away from its neighbours, the
/// warp never folds an edge over itself.
const WARP_SLOPE: f64 = 0.1;
/// The slowest the world's noise makes a front, as a share of its pace.
const MIN_PACE: f64 = 0.05;

#[cfg(test)]
mod tests {
    use super::*;
    /// The premise of `WARP_SLOPE`: a warp of unit pull over a unit swell is nowhere
    /// steeper than five, however many swells, up to `WARP_SWELLS`, it has.
    #[test]
    fn the_warp_is_never_steeper_than_five_times_its_pull_over_its_scale() {
        for octaves in 1..=WARP_SWELLS as usize {
            let warp = Warp::new([Chance::of(1, 2), Chance::of(1, 3)], 1.0, octaves);
            let h = 1e-4;
            let mut most: f64 = 0.;
            for i in 0..100_000 {
                let p = [(i % 450) as f64 * 0.0137, (i / 450) as f64 * 0.0219];
                let a = warp.pull(p);
                for d in [[h, 0.], [0., h]] {
                    let b = warp.pull([p[0] + d[0], p[1] + d[1]]);
                    most = most.max((b[0] - a[0]).hypot(b[1] - a[1]) / h);
                }
            }
            assert!(most < 5., "{octaves} swells: steepest {most:.2}");
        }
    }

    #[test]
    fn adaptive_forming_closes_cleanly_at_dense_transitions_and_adds_fine_warp_detail() {
        use crate::detail::{DetailMap, DetailTrigger};
        use crate::scale::WorldFrame;
        use atlas_map::{regions::rectangle, Bounds, Id};
        use atlas_spatial::geometry::NativeGeos;

        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 10_000., 10_000.);
        let area = rectangle(frame);
        let world = WorldFrame {
            bounds: frame,
            geography: None,
        };
        // Dense narrow triggers intersecting the middle seam to exercise mixed n_q / side_n=1
        // transitions and exact-midpoint crossings.
        let triggers = vec![
            DetailTrigger::path(vec![[5_000., 0.], [5_000., 10_000.]], 0.),
            DetailTrigger::path(vec![[0., 5_000.], [10_000., 5_000.]], 0.),
            DetailTrigger::disc([5_000., 5_000.], 1_500.),
        ];
        let uniform_detail = DetailMap::uniform(frame, 1_000.);
        let fine_detail = DetailMap::build(world, frame, 1_000., 8, triggers);

        // 1. Stress AdaptiveLevel across symmetric zero-crossings on coarse/fine boundaries.
        let level_field = |p: Point| {
            let d = (p[0] - 5_000.) + 600. * (p[1] / 1_400.).sin();
            Ok(d)
        };
        let contour = Contour {
            level: 0.,
            above: true,
            mesh_m: 1_000.,
        };
        let edge_fine = Edge::of_detail(42, "adaptive level test", &fine_detail);
        let leveled = level(&k, &area, &level_field, contour, &edge_fine)
            .expect("adaptive level must close cleanly without unclosed-outline errors")
            .expect("level must cover half the frame");
        let leveled_area = k.area(&leveled).unwrap();
        assert!(
            (leveled_area - 5e7).abs() < 1e7,
            "unexpected leveled area: {leveled_area}"
        );

        // 2. Stress AdaptivePlaces across symmetric seeds + triple junction + narrow parts,
        //    and confirm fine_warp adds geometric boundary detail inside trigger bands.
        let seeds = vec![
            Seed {
                cause: Some(Id::from_name("a")),
                at: [2_500., 5_000.],
                km2: 0.,
                reach_m: f64::INFINITY,
            },
            Seed {
                cause: Some(Id::from_name("b")),
                at: [7_500., 5_000.],
                km2: 0.,
                reach_m: f64::INFINITY,
            },
            Seed {
                cause: Some(Id::from_name("c")),
                at: [5_000., 8_200.],
                km2: 0.,
                reach_m: f64::INFINITY,
            },
        ];
        let run_places = |dm: &DetailMap| -> Vec<Place> {
            let style = Style {
                seed: 713,
                purpose: "adaptive places test",
                mesh_m: 1_000.,
                detail: Some(dm),
                pace: Swell {
                    strength: 0.,
                    scale_m: 0.,
                },
                warp: Swell {
                    strength: 240.,
                    scale_m: 2_500.,
                },
                sample: &|p: Point| Ok((p[0] > 5_000.) as u8),
                favour: &|_| 1.,
                toll: &|a: &u8, b: &u8| if a != b { 600. } else { 0. },
                drag: None,
                seeds: seeds.clone(),
                scattered: None,
                extent: Extent::Partition { least_km2: 0. },
            };
            let ground = Ground {
                area: &area,
                parts: std::slice::from_ref(&area),
            };
            form(&k, &ground, &style)
                .expect("adaptive form must close cleanly without unclosed-outline errors")
        };
        let coarse_places = run_places(&uniform_detail);
        let fine_places = run_places(&fine_detail);
        assert_eq!(coarse_places.len(), 3);
        assert_eq!(fine_places.len(), 3);
        let perimeter = |places: &[Place]| -> f64 {
            places.iter().map(|p| k.length(&p.geometry).unwrap()).sum()
        };
        assert!(
            perimeter(&fine_places) > perimeter(&coarse_places),
            "fine warp inside DetailMap trigger bands should increase boundary richness: fine={} vs coarse={}",
            perimeter(&fine_places),
            perimeter(&coarse_places)
        );
    }
}
