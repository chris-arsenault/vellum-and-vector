//! The plan of one continent: the blocks it is assembled from, the spine and walked
//! arms that carry its peninsulas, the bridges that join separate blocks, and the
//! noise that bends and roughens all of them. Growth floods the plan's field from the
//! core; the flood alone decides how much land there is.
use super::*;
use crate::chance::{Noise, Patches, Stride, Walker, Warp, Whims};

/// A tapered capsule about a segment, in metres from the continent's core.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limb {
    pub a: Point,
    pub b: Point,
    pub wa: f64,
    pub wb: f64,
}
impl Limb {
    pub fn even(a: Point, b: Point, width: f64) -> Self {
        Self {
            a,
            b,
            wa: width,
            wb: width,
        }
    }
    /// Distance from the axis, as a share of the half-width at the nearest axis point,
    /// and that half-width.
    fn reach(&self, q: Point) -> (f64, f64) {
        let d = [self.b[0] - self.a[0], self.b[1] - self.a[1]];
        let length = d[0] * d[0] + d[1] * d[1];
        let t = if length > 0. {
            (((q[0] - self.a[0]) * d[0] + (q[1] - self.a[1]) * d[1]) / length).clamp(0., 1.)
        } else {
            0.
        };
        let off = [q[0] - self.a[0] - d[0] * t, q[1] - self.a[1] - d[1] * t];
        let width = self.wa + (self.wb - self.wa) * t;
        (off[0].hypot(off[1]) / width, width)
    }
}

/// How the coast of a body is roughened. Smooth reaches keep only the broad form;
/// jagged reaches carry a rough fractal displacement down to the growth cell.
pub(super) struct Coast {
    /// Patches of the coast ranked for jaggedness; the lowest `jagged` share is rough.
    pub character: Patches,
    pub jagged: f64,
    /// Displacement in metres of a jagged and of a smooth reach.
    pub rough: f64,
    pub smooth: f64,
    pub detail: Fractal,
}

pub(super) struct Body {
    pub limbs: Vec<Limb>,
    /// Bends every limb by up to `bend` metres so axes hook and blocks lean.
    pub warp: Warp,
    pub bend: f64,
    /// Regional variation of the body's edge in metres, read as a share of the local
    /// half-width.
    pub form: Noise,
    pub coast: Coast,
    pub cell: f64,
}

impl Body {
    /// How favourable a point is for this continent: zero on the skeleton, about minus
    /// one at the nominal edge, shifted by the broad form and the local coast.
    pub fn score(&self, world: WorldFrame, core: Point, p: Point) -> f64 {
        let east = world.sample(p, |x| self.warp.east.signed(x));
        let north = world.sample(p, |x| self.warp.north.signed(x));
        let q = [
            world.dx(p[0] - core[0]) + self.bend * east,
            p[1] - core[1] + self.bend * north,
        ];
        let (reach, width) = self
            .limbs
            .iter()
            .map(|l| l.reach(q))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((f64::INFINITY, 1.));
        let form = world.sample(p, |x| self.form.signed(x));
        let jag = self.jaggedness(world, p);
        let amplitude =
            (self.coast.smooth + (self.coast.rough - self.coast.smooth) * jag).min(0.6 * width);
        let detail = world.sample(p, |x| self.coast.detail.sample(x, self.cell)) / DETAIL_SPREAD;
        -reach - amplitude * detail / width + 0.7 * form
    }
    /// The skeleton's reach at a point, unbent and unroughened: under one inside the
    /// body's nominal outline. Other continents keep their plans out of it.
    pub fn reach(&self, world: WorldFrame, core: Point, p: Point) -> f64 {
        let q = [world.dx(p[0] - core[0]), p[1] - core[1]];
        self.limbs
            .iter()
            .map(|l| l.reach(q).0)
            .fold(f64::INFINITY, f64::min)
    }
    /// From nought on a smooth reach to one on a jagged reach, with a short transition.
    pub fn jaggedness(&self, world: WorldFrame, p: Point) -> f64 {
        let rank = world.sample(p, |x| self.coast.character.rank(x));
        crate::spatial::smooth(((self.coast.jagged - rank) / 0.08 * 0.5 + 0.5).clamp(0., 1.))
    }
    /// High-frequency coastal displacement in metres between `coarse_m` and `finest_m`:
    /// zero on smooth reaches, full `rough` fractal residual on jagged reaches.
    pub fn fine_shore_shift(
        &self,
        world: WorldFrame,
        p: Point,
        coarse_m: f64,
        finest_m: f64,
    ) -> f64 {
        if finest_m >= coarse_m * 0.95 {
            return 0.;
        }
        let jag = self.jaggedness(world, p);
        if jag <= 0.02 {
            return 0.;
        }
        let fine = world.sample(p, |x| self.coast.detail.sample(x, finest_m));
        let coarse = world.sample(p, |x| self.coast.detail.sample(x, coarse_m));
        jag * self.coast.rough * (fine - coarse) / DETAIL_SPREAD
    }
}

/// One block's proportions in units of its own half-width.
struct Block {
    center: Point,
    width: f64,
    heading: f64,
    spine: f64,
    arms: Vec<[f64; 3]>,
}
impl Block {
    fn drawn(roll: Chance, i: usize) -> ([f64; 2], Vec<[f64; 3]>) {
        let key = i as f64;
        let spine = roll.between([1., key], [0., 1.3]);
        let count = roll
            .weighted(
                0..4usize,
                |&n| [2., key + 10. * n as f64],
                |&n| [2., 4., 3., 2.][n],
            )
            .unwrap_or(0);
        let arms = (0..count)
            .map(|a| {
                let r = roll.nth(100 + 10 * i as i32 + a as i32);
                let root = r.between([0., 0.], [0.18, 0.38]);
                // Length, root and tip half-widths.
                [
                    r.between([1., 0.], [0.9, 2.8]),
                    root,
                    root * r.between([2., 0.], [0.2, 0.6]),
                ]
            })
            .collect();
        ([spine, roll.angle([3., key])], arms)
    }
    /// The area of the block's limbs per square half-width.
    fn extent(spine: f64, arms: &[[f64; 3]]) -> f64 {
        std::f64::consts::PI + 4. * spine + arms.iter().map(|[l, a, b]| l * (a + b)).sum::<f64>()
    }
}

/// Draw the plan of a continent of `area` square metres whose primary block centres on
/// `core`. `ground` gives the room to open water in metres where a point is free.
pub(super) fn plan(
    core: Point,
    area: f64,
    roll: Chance,
    cell: f64,
    roughness: f64,
    ground: impl Fn(Point) -> Option<f64>,
) -> Body {
    let absolute = |q: Point| [core[0] + q[0], core[1] + q[1]];
    let count = 1 + roll
        .weighted(0..4usize, |&n| [60., n as f64], |&n| [2., 4., 3., 1.][n])
        .unwrap_or(0);
    let shares: Vec<f64> = (0..count)
        .map(|i| {
            if i == 0 {
                1.
            } else {
                roll.between([61., i as f64], [0.2, 0.9])
            }
        })
        .collect();
    let total: f64 = shares.iter().sum();
    let mut blocks: Vec<Block> = vec![];
    let mut limbs = vec![];
    let near = |q: Point| ground(absolute(q));
    for (i, share) in shares.iter().enumerate() {
        let ([spine, heading], arms) = Block::drawn(roll, i);
        let budget = area * share / total;
        let natural = (budget / Block::extent(spine, &arms)).sqrt();
        let center = if i == 0 {
            Some([0., 0.])
        } else {
            place(roll, i, natural, &blocks, absolute, &ground)
        };
        let Some(center) = center else { continue };
        // A block is no broader than the open ground about it. The rest of its area
        // runs along a longer spine laid toward the most room.
        let room = near(center).unwrap_or(natural).max(0.);
        let width = natural.min(0.6 * room).max(2. * cell);
        let spine = ((budget / width.powi(2) - Block::extent(0., &arms)) / 4.).max(0.);
        let heading = if width < natural {
            roomiest(heading, center, width * (1. + spine), near)
        } else {
            heading
        };
        if let Some(parent) = blocks
            .iter()
            .min_by(|a, b| distance(a.center, center).total_cmp(&distance(b.center, center)))
        {
            limbs.extend(bridge(roll.nth(63 + i as i32), parent, center, width, cell));
        }
        blocks.push(Block {
            center,
            width,
            heading,
            spine,
            arms,
        });
    }
    let mut courses = vec![];
    for (i, b) in blocks.iter().enumerate() {
        // The spine wanders out both ways from the block's centre.
        let r = roll.nth(300 + i as i32);
        let mut course = vec![];
        for (side, heading) in [b.heading, b.heading + std::f64::consts::PI]
            .into_iter()
            .enumerate()
        {
            let spine = Arm {
                start: b.center,
                heading,
                width: b.width,
                length: b.spine,
                root: 1.,
                tip: 1.,
            };
            let half = spine.walk(r, side as f64, near);
            course.extend(half.iter().map(|l| l.b));
            limbs.extend(half);
        }
        limbs.push(Limb::even(b.center, b.center, b.width));
        course.push(b.center);
        for (a, &[length, root, tip]) in b.arms.iter().enumerate() {
            let r = roll.nth(200 + 10 * i as i32 + a as i32);
            let turn = b.heading
                + a as f64 * std::f64::consts::TAU / b.arms.len() as f64
                + 0.6 * r.signed([0., 0.]);
            let start = course[r.one_of([1., 0.], course.len())];
            let peninsula = Arm {
                start,
                heading: turn,
                width: b.width,
                length,
                root,
                tip,
            };
            limbs.extend(peninsula.walk(r, a as f64, near));
        }
        courses.push(course);
    }
    // Ground lost to blocks with no room and to arms cut short by water or by other
    // continents becomes further arms, so the plan still holds its share as limbs
    // rather than the flood fattening what remains.
    for extra in 0..8 {
        if blocks.is_empty() || held(&limbs, cell, near) >= 0.9 * area {
            break;
        }
        let r = roll.nth(400 + extra);
        let k = r.one_of([0., 0.], blocks.len());
        let root = r.between([1., 0.], [0.18, 0.38]);
        let spur = Arm {
            start: courses[k][r.one_of([2., 0.], courses[k].len())],
            heading: r.angle([3., 0.]),
            width: blocks[k].width,
            length: r.between([4., 0.], [0.9, 2.8]),
            root,
            tip: root * r.between([5., 0.], [0.2, 0.6]),
        };
        limbs.extend(spur.walk(r, 20. + f64::from(extra), near));
    }
    let main = blocks.first().map_or(area.sqrt(), |b| b.width);
    let extent = (area / std::f64::consts::PI).sqrt();
    // Drowned valleys, fjords and skerries have a physical reach in metres whatever the
    // size of the continent they cut; a narrow limb limits them in `Body::score`.
    let rough = roll.between([52., 0.], [60_000., 180_000.]).max(1.5 * cell);
    Body {
        limbs,
        warp: Warp::new([roll.nth(30), roll.nth(31)], extent * 0.9, 3),
        bend: 0.3 * main,
        // Regional embayments and promontories keep their physical reach as the
        // continent's area and the number of growth sites change.
        form: roll
            .nth(40)
            .noise(roll.between([5., 8.], [140_000., 320_000.]), 3),
        coast: Coast {
            character: Patches::of(
                roll.nth(50)
                    .noise(roll.between([51., 0.], [400_000., 1_200_000.]), 2),
            ),
            jagged: 0.12 + 0.6 * roughness,
            rough,
            smooth: 0.015 * main,
            detail: detail(roll.nth(41), rough * 3.),
        },
        cell,
    }
}

/// A rough fractal from `length` down to 250 m. Sampling at the local detail drops
/// the octaves finer than the cell, so a finer partition adds bends to the same coast
/// without weakening the broader ones.
pub(super) fn detail(chance: Chance, length: f64) -> Fractal {
    let octaves = ((length / 250.).log2().ceil().max(0.) as usize + 1).min(16);
    Fractal::new(chance, length, octaves, 2., 0.5, FractalShape::Fbm)
        .expect("positive coast detail spectrum")
}
/// The typical spread of [`detail`] sampled at a growth cell, measured over many points.
pub(super) const DETAIL_SPREAD: f64 = 0.08;

/// The free ground inside the limbs' nominal outline, in square metres, counted on a
/// lattice of about two growth cells over the limbs' extent.
fn held(limbs: &[Limb], cell: f64, ground: impl Fn(Point) -> Option<f64>) -> f64 {
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for l in limbs {
        let w = l.wa.max(l.wb);
        for p in [l.a, l.b] {
            b = [
                b[0].min(p[0] - w),
                b[1].min(p[1] - w),
                b[2].max(p[0] + w),
                b[3].max(p[1] + w),
            ];
        }
    }
    let step = (2. * cell).max((b[2] - b[0]).max(b[3] - b[1]) / 96.);
    let mut count = 0_usize;
    let mut y = b[1] + step / 2.;
    while y < b[3] {
        let mut x = b[0] + step / 2.;
        while x < b[2] {
            let inside = limbs.iter().any(|l| l.reach([x, y]).0 <= 1.);
            if inside && ground([x, y]).is_some() {
                count += 1;
            }
            x += step;
        }
        y += step;
    }
    count as f64 * step * step
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Of eight axes through `center`, the one nearest `heading` among those with the most
/// room at both ends `reach` away.
fn roomiest(heading: f64, center: Point, reach: f64, ground: impl Fn(Point) -> Option<f64>) -> f64 {
    let room = |turn: f64| {
        [turn, turn + std::f64::consts::PI]
            .map(|t| {
                ground([center[0] + reach * t.cos(), center[1] + reach * t.sin()]).unwrap_or(0.)
            })
            .into_iter()
            .fold(f64::INFINITY, f64::min)
    };
    (0..8)
        .map(|k| heading + f64::from(k) * std::f64::consts::PI / 8.)
        .max_by(|a, b| room(*a).total_cmp(&room(*b)))
        .unwrap_or(heading)
}

/// The centre of a further block beside an earlier one: touching it, overlapping it in
/// a broad suture, or apart from it across a gap that a bridge will span.
fn place(
    roll: Chance,
    i: usize,
    width: f64,
    blocks: &[Block],
    absolute: impl Fn(Point) -> Point,
    ground: impl Fn(Point) -> Option<f64>,
) -> Option<Point> {
    let r = roll.nth(62 + i as i32);
    let parent = &blocks[r.one_of([0., 0.], blocks.len())];
    let apart = r.between([1., 0.], [0.6, 1.9]);
    let heading = r.angle([2., 0.]);
    (0..8).find_map(|attempt| {
        let turn = heading + attempt as f64 * 0.785 * if attempt % 2 == 0 { 1. } else { -1. };
        let reach = (parent.width + width) * apart;
        let c = [
            parent.center[0] + reach * turn.cos(),
            parent.center[1] + reach * turn.sin(),
        ];
        let room = ground(absolute(c))?;
        let clear = blocks
            .iter()
            .all(|b| distance(b.center, c) >= 0.6 * (b.width + width));
        (room > 0.4 * width && clear).then_some(c)
    })
}

/// A narrow wandering land bridge between blocks that do not overlap.
fn bridge(roll: Chance, parent: &Block, center: Point, width: f64, cell: f64) -> Vec<Limb> {
    let gap = distance(parent.center, center);
    if gap <= 1.05 * (parent.width + width) {
        return vec![];
    }
    let neck = (roll.between([0., 0.], [0.05, 0.16]) * width.min(parent.width)).max(1.6 * cell);
    let course = roll
        .brownian_bridge(parent.center, center, 3, 0.12 * gap)
        .unwrap_or_else(|_| vec![parent.center, center]);
    course
        .windows(2)
        .map(|w| Limb::even(w[0], w[1], neck))
        .collect()
}

/// A peninsula laid out from `start` along `heading`: `length` widths long, its breadth
/// tapering from `root` to `tip` times `width`.
struct Arm {
    start: Point,
    heading: f64,
    width: f64,
    length: f64,
    root: f64,
    tip: f64,
}
impl Arm {
    /// Walk the peninsula out, kept off open water and the map's edge; `key` names this
    /// walk among the others drawn from `roll`.
    fn walk(&self, roll: Chance, key: f64, ground: impl Fn(Point) -> Option<f64>) -> Vec<Limb> {
        let &Arm {
            start,
            heading,
            width,
            length,
            root,
            tip,
        } = self;
        let step = 0.25 * width;
        let mut walker = Walker {
            point: start,
            heading,
        };
        let stride = Stride {
            fan: &[-0.45, -0.2, 0., 0.2, 0.45],
            whim: 0.9,
            drift: 0.15,
            span: width,
        };
        let whims = Whims {
            turn: roll.nth(1),
            drift: roll.nth(2),
        };
        let course = walker
            .walk(&stride, whims, key, (length / 0.25).ceil(), step, |p| {
                Ok(ground(p).map(|room| (room / width).min(1.)))
            })
            .unwrap_or_else(|_| vec![start]);
        let steps = (course.len() - 1).max(1) as f64;
        course
            .windows(2)
            .enumerate()
            .map(|(k, w)| {
                let at = |s: f64| width * (root + (tip - root) * s / steps);
                Limb {
                    a: w[0],
                    b: w[1],
                    wa: at(k as f64),
                    wb: at(k as f64 + 1.),
                }
            })
            .collect()
    }
}
