//! Shape a parallel course, an arc or a ring and distribute bodies along it.
use crate::chance::Chance;
type Point = [f64; 2];
use crate::profile::{lay, shape, Chain, Character, Course, Laid, Realization, Setting, Stretch};
use atlas_catalogue::Span;
use std::f64::consts::TAU;

pub enum Site {
    /// Positions with the unit normal pointing to the offset side.
    Offset(Vec<(Point, Point)>),
    Radial {
        head: Point,
        heading: f64,
    },
}

/// What a form lays a chain by: how its course runs, each length in units of the chain's
/// size, how the course wanders and how bodies are laid along it.
#[derive(Clone, Debug)]
pub struct Plan {
    pub closed: bool,
    pub reach: f64,
    pub bow: Span,
    pub follow: f64,
    pub standoff: f64,
    pub head: f64,
    /// The course's wander.
    pub character: Character,
    pub chain: Chain,
}

/// A chain raised: its course as shaped, and its bodies.
pub struct Raised {
    pub course: Vec<Point>,
    pub closed: bool,
    pub bodies: Vec<Laid>,
}

/// What a chain is raised at, in metres: its size, from which a ring's width and its
/// bodies' lengths are read; the length its cause lays it out over; and the finest length
/// the map shows.
#[derive(Clone, Copy)]
pub struct Measure {
    pub size: f64,
    pub length: f64,
    pub finest: f64,
}

fn along(points: &[Point]) -> Vec<f64> {
    let mut out = Vec::with_capacity(points.len());
    let mut s = 0.;
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            s += (p[0] - points[i - 1][0]).hypot(p[1] - points[i - 1][1]);
        }
        out.push(s);
    }
    out
}

/// A course of `count` steps from `a` to `b`, bowed `sagitta` metres toward `side`.
fn bowed(a: Point, b: Point, sagitta: f64, side: Point, count: usize) -> Vec<Point> {
    (0..=count)
        .map(|i| {
            let t = i as f64 / count.max(1) as f64;
            let lift = sagitta * 4. * t * (1. - t);
            [
                a[0] + (b[0] - a[0]) * t + side[0] * lift,
                a[1] + (b[1] - a[1]) * t + side[1] * lift,
            ]
        })
        .collect()
}

/// The course a form runs at `site`, before shaping, and whether it closes.
fn course(site: &Site, c: &Plan, m: Measure, chance: Chance) -> Option<(Vec<Point>, bool)> {
    let bow = c.bow.at(chance.unit([1., 0.]));
    match site {
        Site::Offset(guide) => {
            if guide.len() < 2 {
                return None;
            }
            let off: Vec<Point> = guide
                .iter()
                .map(|(p, offset)| {
                    let d = c.standoff * m.size;
                    [p[0] + offset[0] * d, p[1] + offset[1] * d]
                })
                .collect();
            let (a, b) = (off[0], off[off.len() - 1]);
            let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
            if chord <= 0. {
                return None;
            }
            // Bowed away from the guide: the chord's normal on the offset's side.
            let mut side = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
            let offset = guide
                .iter()
                .fold([0., 0.], |s, (_, d)| [s[0] + d[0], s[1] + d[1]]);
            if side[0] * offset[0] + side[1] * offset[1] < 0. {
                side = [-side[0], -side[1]];
            }
            let arc = bowed(a, b, bow * chord, side, off.len() - 1);
            let s = along(&off);
            let total = s[s.len() - 1].max(1e-9);
            let straight = along(&arc);
            let reach = straight[straight.len() - 1].max(1e-9);
            let points = off
                .iter()
                .zip(&s)
                .map(|(p, &si)| {
                    // The point of the arc as far along it as this point is along the guide.
                    let t = si / total * reach;
                    let j = straight.partition_point(|&x| x < t).min(arc.len() - 1);
                    let q = arc[j];
                    [
                        q[0] + (p[0] - q[0]) * c.follow,
                        q[1] + (p[1] - q[1]) * c.follow,
                    ]
                })
                .collect();
            Some((points, false))
        }
        &Site::Radial { head, heading } => {
            if c.closed {
                let r = c.reach * m.size / 2.;
                let n = 96;
                let ring = (0..n)
                    .map(|i| {
                        let a = TAU * f64::from(i) / f64::from(n);
                        [head[0] + r * a.cos(), head[1] + r * a.sin()]
                    })
                    .collect();
                return Some((ring, true));
            }
            let length = c.reach * m.length;
            let tail = [
                head[0] + heading.cos() * length,
                head[1] + heading.sin() * length,
            ];
            let side = if chance.happens([2., 0.], 0.5) {
                [-heading.sin(), heading.cos()]
            } else {
                [heading.sin(), -heading.cos()]
            };
            Some((bowed(head, tail, bow * length, side, 64), false))
        }
    }
}

/// The chain a form's `plan` raises at `site`, its course shaped and its bodies laid,
/// with draws of its own from `chance`.
pub fn raise(site: &Site, plan: &Plan, m: Measure, chance: Chance) -> Option<Raised> {
    let (points, closed) = course(site, plan, m, chance)?;
    let length = {
        let s = along(&points);
        s[s.len() - 1]
    };
    let head = plan.head * m.size;
    // The course keeps its run above half its length; below it wanders down to the
    // length of its first body, for a body follows the course's run over its own
    // length and finer wander moves none.
    let setting = Setting {
        finest: (2. * m.finest).max(head),
        coarsest: length / 2.,
        blend: length / 2.,
        field: chance.nth(3),
    };
    let points = if setting.coarsest >= 2. * setting.finest {
        let shaped = shape(
            &[Course {
                points,
                closed,
                stretches: vec![Stretch {
                    from: f64::MIN,
                    to: f64::MAX,
                    character: &plan.character,
                    realization: Realization::new(chance.nth(4)),
                    grain: None,
                }],
            }],
            &[],
            &setting,
        );
        shaped.courses.into_iter().next()?
    } else {
        points
    };
    let bodies = lay(
        &points,
        closed,
        &plan.chain,
        head,
        2. * m.finest,
        chance.nth(5),
    );
    Some(Raised {
        course: points,
        closed,
        bodies,
    })
}

/// The extent of a laid body toward eight bearings round it, for testing its room.
pub fn rim(body: &Laid) -> [Point; 8] {
    let (s, c) = body.bearing.sin_cos();
    std::array::from_fn(|i| {
        let a = TAU * i as f64 / 8.;
        let (x, y) = (body.long / 2. * a.cos(), body.wide / 2. * a.sin());
        [
            body.centre[0] + x * c - y * s,
            body.centre[1] + x * s + y * c,
        ]
    })
}
