//! Island chains: a course drawn where a cause raised it, run by the chain's form and
//! shaped by its wander, with islands laid along it (ADR 0032).
//!
//! A shelf chain's course stands off its mainland's shore: a barrier chain or a drowned
//! archipelago follows the shore close in, a volcanic arc runs bowed out to sea between its
//! ends. A plume's course runs from the plume the way the plate carries what it raised,
//! or rings it where the plume's island sank under a reef. The course is shaped by the
//! generic shaper below its own length, then islands are laid along it by the form's
//! figures. The islands' coasts are shaped later by the coast forms.
use crate::chance::Chance;
use crate::spatial::Point;
use atlas_catalogue::Span;
use atlas_chance::profile::{
    lay, shape, Chain, Character, Course, Laid, Realization, Setting, Stretch,
};
use std::f64::consts::TAU;

/// Where a cause raises a chain.
pub enum Site {
    /// Off a mainland: points along its shore in order, each with the unit direction out
    /// to sea there.
    Offshore(Vec<(Point, Point)>),
    /// In open water over a plume: where it stands and the bearing the plate carries
    /// what it raised.
    Plume { head: Point, heading: f64 },
}

/// What a form lays a chain by: how its course runs, each length in units of the chain's
/// size, how the course wanders and how islands are laid along it.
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

/// A chain raised: its course as shaped, and its islands.
pub struct Raised {
    pub course: Vec<Point>,
    pub closed: bool,
    pub islands: Vec<Laid>,
}

/// What a chain is raised at, in metres: its size, from which a ring's width and its
/// islands' lengths are read; the length its cause lays it out over; and the finest length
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
        Site::Offshore(shore) => {
            if shore.len() < 2 {
                return None;
            }
            let off: Vec<Point> = shore
                .iter()
                .map(|(p, sea)| {
                    let d = c.standoff * m.size;
                    [p[0] + sea[0] * d, p[1] + sea[1] * d]
                })
                .collect();
            let (a, b) = (off[0], off[off.len() - 1]);
            let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
            if chord <= 0. {
                return None;
            }
            // Bowed away from the mainland: the chord's normal on the sea's side.
            let mut side = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
            let sea = shore
                .iter()
                .fold([0., 0.], |s, (_, d)| [s[0] + d[0], s[1] + d[1]]);
            if side[0] * sea[0] + side[1] * sea[1] < 0. {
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
                    // The point of the arc as far along it as this point is along the shore.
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
        &Site::Plume { head, heading } => {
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

/// The chain a form's `plan` raises at `site`, its course shaped and its islands laid,
/// with draws of its own from `chance`.
pub fn raise(site: &Site, plan: &Plan, m: Measure, chance: Chance) -> Option<Raised> {
    let (points, closed) = course(site, plan, m, chance)?;
    let length = {
        let s = along(&points);
        s[s.len() - 1]
    };
    let head = plan.head * m.size;
    // The course keeps its run above half its length; below it wanders down to the
    // length of its first island, for an island follows the course's run over its own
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
    let islands = lay(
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
        islands,
    })
}

/// The extent of a laid island toward eight bearings round it, for testing its room.
pub fn rim(island: &Laid) -> [Point; 8] {
    let (s, c) = island.bearing.sin_cos();
    std::array::from_fn(|i| {
        let a = TAU * i as f64 / 8.;
        let (x, y) = (island.long / 2. * a.cos(), island.wide / 2. * a.sin());
        [
            island.centre[0] + x * c - y * s,
            island.centre[1] + x * s + y * c,
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::super::chain_form::ChainForm;
    use super::*;
    use atlas_catalogue::Closed;
    use atlas_chance::profile::{describe_chain, outline, ChainDescription};

    const KM: f64 = 1_000.;

    /// A straight shore along the x axis with the sea to the south.
    fn shore(length: f64) -> Site {
        Site::Offshore(
            (0..=200)
                .map(|i| ([length * f64::from(i) / 200., 0.], [0., -1.]))
                .collect(),
        )
    }

    fn raised(form: ChainForm, site: &Site, size: f64) -> Vec<Raised> {
        (1..=6)
            .filter_map(|seed| {
                raise(
                    site,
                    &form.item().plan(1.),
                    Measure {
                        size,
                        length: 11. * size,
                        finest: 200.,
                    },
                    Chance::named(seed, "chain.test"),
                )
            })
            .collect()
    }

    fn measured(form: ChainForm, site: &Site, size: f64) -> Vec<ChainDescription> {
        raised(form, site, size)
            .iter()
            .map(|r| {
                let rings: Vec<_> = r.islands.iter().map(|b| outline(b, 200.)).collect();
                describe_chain(&rings)
            })
            .filter(|d| d.count >= 3)
            .collect()
    }

    /// The course's greatest distance from the chord between its ends, over the chord.
    fn sagitta(course: &[Point]) -> f64 {
        let (a, b) = (course[0], course[course.len() - 1]);
        let chord = [b[0] - a[0], b[1] - a[1]];
        let length = chord[0].hypot(chord[1]).max(1e-9);
        course
            .iter()
            .map(|p| ((p[0] - a[0]) * chord[1] - (p[1] - a[1]) * chord[0]).abs() / length)
            .fold(0., f64::max)
            / length
    }

    fn mean(d: &[ChainDescription], f: impl Fn(&ChainDescription) -> f64) -> f64 {
        d.iter().map(f).sum::<f64>() / d.len().max(1) as f64
    }

    #[test]
    fn a_hotspot_track_is_straighter_and_more_tapered_than_an_arc() {
        let plume = Site::Plume {
            head: [0., 0.],
            heading: 0.3,
        };
        // A plate carries its track straight off the plume; an arc bows out to sea.
        let bows = |r: Vec<Raised>| {
            r.iter().map(|r| sagitta(&r.course)).sum::<f64>() / r.len().max(1) as f64
        };
        let tb = bows(raised(ChainForm::HotspotTrack, &plume, 120. * KM));
        let ab = bows(raised(ChainForm::VolcanicArc, &shore(800. * KM), 120. * KM));
        assert!(ab > 2. * tb, "bow: arc {ab:.3}, track {tb:.3}");
        let track = measured(ChainForm::HotspotTrack, &plume, 120. * KM);
        let arc = measured(ChainForm::VolcanicArc, &shore(800. * KM), 120. * KM);
        assert!(track.len() >= 4 && arc.len() >= 4);
        let (tt, at) = (mean(&track, |d| d.taper), mean(&arc, |d| d.taper));
        assert!(tt > at + 1.5, "taper: track {tt:.2}, arc {at:.2}");
        // An arc's islands stand more evenly than a drowned coast's crowd.
        let drowned = measured(ChainForm::DrownedArchipelago, &shore(800. * KM), 120. * KM);
        let (ar, dr) = (
            mean(&arc, |d| d.regularity),
            mean(&drowned, |d| d.regularity),
        );
        assert!(ar > dr + 0.2, "regularity: arc {ar:.2}, drowned {dr:.2}");
    }

    #[test]
    fn barriers_are_long_islands_end_to_end_and_drowned_coasts_crowd() {
        let site = shore(300. * KM);
        let barrier = measured(ChainForm::BarrierChain, &site, 40. * KM);
        let drowned = measured(ChainForm::DrownedArchipelago, &site, 40. * KM);
        let arc = measured(ChainForm::VolcanicArc, &site, 40. * KM);
        let (be, de) = (
            mean(&barrier, |d| d.elongation),
            mean(&drowned, |d| d.elongation),
        );
        assert!(be > 2. * de, "elongation: barrier {be:.1}, drowned {de:.1}");
        // Barrier islands stand end to end with narrow gaps; an arc's stand well apart.
        let (bs, as_) = (mean(&barrier, |d| d.spacing), mean(&arc, |d| d.spacing));
        assert!(bs < 0.6 * as_, "spacing: barrier {bs:.2}, arc {as_:.2}");
        let count = |d: &[ChainDescription]| mean(d, |x| x.count as f64);
        assert!(count(&drowned) > 2. * count(&arc));
        assert!(mean(&drowned, |d| d.width) > 2. * mean(&barrier, |d| d.width));
    }

    #[test]
    fn an_atoll_is_a_ring_of_islets_and_one_form_reads_alike_at_two_sizes() {
        let plume = Site::Plume {
            head: [0., 0.],
            heading: 0.,
        };
        let atoll = measured(ChainForm::AtollRing, &plume, 50. * KM);
        let track = measured(ChainForm::HotspotTrack, &plume, 50. * KM);
        let (ar, tr) = (mean(&atoll, |d| d.ring), mean(&track, |d| d.ring));
        assert!(
            ar > 0.75 && ar > tr + 0.2,
            "ring: atoll {ar:.2}, track {tr:.2}"
        );
        // Size changes, the form's arrangement does not: a barrier chain at a tenth of the
        // size keeps its long islands and narrow gaps.
        let large = measured(ChainForm::BarrierChain, &shore(300. * KM), 40. * KM);
        let small = measured(ChainForm::BarrierChain, &shore(30. * KM), 4. * KM);
        let (le, se) = (
            mean(&large, |d| d.elongation),
            mean(&small, |d| d.elongation),
        );
        assert!(
            se > 2.5 && le > 2.5,
            "elongation large {le:.1}, small {se:.1}"
        );
        let (ls, ss) = (mean(&large, |d| d.spacing), mean(&small, |d| d.spacing));
        assert!(
            (ls / ss).ln().abs() < 0.5,
            "spacing large {ls:.2}, small {ss:.2}"
        );
        assert!(ChainForm::ALL.iter().all(|f| f.item().course.head > 0.));
    }
}
