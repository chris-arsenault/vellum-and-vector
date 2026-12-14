//! The plan of one continent: the blocks it is assembled from, the spine and walked
//! arms that carry its peninsulas, the bridges that join separate blocks, and the
//! noise that bends and roughens all of them. Growth floods the plan's field from the
//! core; the flood alone decides how much land there is.
use super::*;
use crate::chance::{Noise, Stride, Walker, Warp, Whims};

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

pub(super) struct Body {
    pub limbs: Vec<Limb>,
    /// Bends every limb by up to `bend` metres so axes hook and blocks lean.
    pub warp: Warp,
    pub bend: f64,
    /// Regional variation of the body's edge in metres, read as a share of the local
    /// half-width.
    pub form: Noise,
    pub form_amplitude: f64,
}

impl Body {
    /// How favourable a point is for this continent: zero on the skeleton, about minus
    /// one at the nominal edge, shifted by the broad form. Its coast is shaped after
    /// growth by the forms of its reaches.
    pub fn score(&self, world: WorldFrame, core: Point, p: Point) -> f64 {
        let east = world.sample(p, |x| self.warp.east.signed(x));
        let north = world.sample(p, |x| self.warp.north.signed(x));
        let q = [
            world.dx(p[0] - core[0]) + self.bend * east,
            p[1] - core[1] + self.bend * north,
        ];
        let reach = self
            .limbs
            .iter()
            .map(|l| l.reach(q).0)
            .fold(f64::INFINITY, f64::min);
        let form = world.sample(p, |x| self.form.signed(x));
        -reach + self.form_amplitude * form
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
    fn drawn(
        facts: &super::body_form::ContinentPlanFacts,
        roll: Chance,
        i: usize,
    ) -> ([f64; 2], Vec<[f64; 3]>) {
        let key = i as f64;
        let spine = facts.spine.at(roll.unit([1., key]));
        let count = facts
            .arms
            .at(roll.unit([2., key]))
            .round()
            .max(0.) as usize;
        let arms = (0..count)
            .map(|a| {
                let r = roll.nth(100 + 10 * i as i32 + a as i32);
                let root = facts.arm_root.at(r.unit([0., 0.]));
                // Length, root and tip half-widths.
                [
                    facts.arm_length.at(r.unit([1., 0.])),
                    root,
                    root * facts.arm_tip_share.at(r.unit([2., 0.])),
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
/// `core`, following `facts`. `ground` gives the room to open water in metres where a
/// point is free.
pub(super) fn plan_for(
    facts: &super::body_form::ContinentPlanFacts,
    core: Point,
    area: f64,
    roll: Chance,
    cell: f64,
    ground: impl Fn(Point) -> Option<f64>,
) -> Body {
    let absolute = |q: Point| [core[0] + q[0], core[1] + q[1]];
    let count = facts
        .blocks
        .at(roll.unit([60., 0.]))
        .round()
        .max(1.) as usize;
    let shares: Vec<f64> = (0..count)
        .map(|i| {
            if i == 0 {
                1.
            } else {
                facts.secondary_share.at(roll.unit([61., i as f64]))
            }
        })
        .collect();
    let total: f64 = shares.iter().sum();
    let mut blocks: Vec<Block> = vec![];
    let mut limbs = vec![];
    let near = |q: Point| ground(absolute(q));
    for (i, share) in shares.iter().enumerate() {
        let ([spine, heading], arms) = Block::drawn(facts, roll, i);
        let budget = area * share / total;
        let natural = (budget / Block::extent(spine, &arms)).sqrt();
        let center = if i == 0 {
            Some([0., 0.])
        } else {
            place(facts.apart, roll, i, natural, &blocks, absolute, &ground)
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
            limbs.extend(bridge(
                facts.neck_share,
                roll.nth(63 + i as i32),
                parent,
                center,
                width,
                cell,
            ));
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
    // continents becomes further arms on peninsular plans, while compact cratons keep
    // their cohesive shield outline rather than sprouting long compensation limbs.
    let max_extra = (facts.arms.high.round() as i32 * 2).clamp(0, 8);
    let target_held = if facts.apart.high < 1.0 { 0.68 } else { 0.88 };
    for extra in 0..max_extra {
        if blocks.is_empty() || held(&limbs, cell, near) >= target_held * area {
            break;
        }
        let r = roll.nth(400 + extra);
        let k = r.one_of([0., 0.], blocks.len());
        let root = facts.arm_root.at(r.unit([1., 0.]));
        let spur = Arm {
            start: courses[k][r.one_of([2., 0.], courses[k].len())],
            heading: r.angle([3., 0.]),
            width: blocks[k].width,
            length: facts.arm_length.at(r.unit([4., 0.])),
            root,
            tip: root * facts.arm_tip_share.at(r.unit([5., 0.])),
        };
        limbs.extend(spur.walk(r, 20. + f64::from(extra), near));
    }
    let main = blocks.first().map_or(area.sqrt(), |b| b.width);
    let extent = (area / std::f64::consts::PI).sqrt();
    Body {
        limbs,
        warp: Warp::new([roll.nth(30), roll.nth(31)], extent * 0.9, 3),
        bend: facts.bend_share * main,
        // Regional embayments and promontories keep their physical reach as the
        // continent's area and the number of growth sites change.
        form: roll
            .nth(40)
            .noise(facts.form_wavelength_m.at(roll.unit([5., 8.])), 3),
        form_amplitude: facts.form_amplitude,
    }
}

/// A rough fractal from `length` down to 250 m. Sampling at the local detail drops
/// the octaves finer than the cell.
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
    apart_span: atlas_catalogue::Span,
    roll: Chance,
    i: usize,
    width: f64,
    blocks: &[Block],
    absolute: impl Fn(Point) -> Point,
    ground: impl Fn(Point) -> Option<f64>,
) -> Option<Point> {
    let r = roll.nth(62 + i as i32);
    let parent = &blocks[r.one_of([0., 0.], blocks.len())];
    let apart = apart_span.at(r.unit([1., 0.]));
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
            .all(|b| distance(b.center, c) >= 0.45 * (b.width + width));
        (room > 0.4 * width && clear).then_some(c)
    })
}

/// A narrow wandering land bridge between blocks that do not overlap.
fn bridge(
    neck_share: atlas_catalogue::Span,
    roll: Chance,
    parent: &Block,
    center: Point,
    width: f64,
    cell: f64,
) -> Vec<Limb> {
    let gap = distance(parent.center, center);
    if gap <= 1.05 * (parent.width + width) {
        return vec![];
    }
    let neck = (neck_share.at(roll.unit([0., 0.])) * width.min(parent.width)).max(1.6 * cell);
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

#[cfg(test)]
mod tests {
    use super::super::body_form::ContinentPlan;
    use super::*;
    use atlas_catalogue::Closed;

    fn radial_reach(plan: ContinentPlan) -> (f64, usize) {
        let area = 1.2e12;
        let cell = 25_000.;
        let mut max_span = 0.;
        let mut narrow_limbs = 0;
        for seed in 1..=8 {
            let body = plan_for(
                plan.item(),
                [0., 0.],
                area,
                Chance::for_seed(seed, "continent.plan.test"),
                cell,
                |_| Some(2_500_000.),
            );
            let span = body
                .limbs
                .iter()
                .flat_map(|l| [l.a, l.b])
                .map(|p| p[0].hypot(p[1]))
                .fold(0., f64::max);
            max_span += span;
            let widest = body
                .limbs
                .iter()
                .map(|l| l.wa.max(l.wb))
                .fold(1., f64::max);
            narrow_limbs += body
                .limbs
                .iter()
                .filter(|l| (l.wa - l.wb).abs() < 1e-6 && l.wa < 0.24 * widest && l.a != l.b)
                .count();
        }
        (max_span / 8., narrow_limbs)
    }

    #[test]
    fn continent_plans_produce_distinct_reach_and_isthmus_bridges() {
        let (craton_reach, craton_bridges) = radial_reach(ContinentPlan::CompactCraton);
        let (ribbon_reach, _) = radial_reach(ContinentPlan::CordilleranRibbon);
        let (peninsular_reach, _) = radial_reach(ContinentPlan::PeninsularSea);
        let (isthmus_reach, isthmus_bridges) = radial_reach(ContinentPlan::IsthmusLinked);

        assert!(
            ribbon_reach > 1.35 * craton_reach,
            "cordilleran reach {ribbon_reach:.0} vs craton {craton_reach:.0}"
        );
        assert!(
            peninsular_reach > 1.35 * craton_reach,
            "peninsular reach {peninsular_reach:.0} vs craton {craton_reach:.0}"
        );
        assert!(
            isthmus_reach > 1.45 * craton_reach && isthmus_bridges > craton_bridges + 8,
            "isthmus reach {isthmus_reach:.0} (bridges {isthmus_bridges}) vs craton {craton_reach:.0} ({craton_bridges})"
        );
    }
}
