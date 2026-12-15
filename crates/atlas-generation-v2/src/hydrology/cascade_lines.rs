//! The brink and gorge walls of a cascade shaped by its form (ADR 0032).
//!
//! The process makes both lines at the river's width: the brink bowed across the channel
//! and split by its islands, the gorge as a corridor along the river's course. A form
//! drawn for each cascade from its ground shapes them below that width with the generic
//! shaper, from the map's finest length up: the brink up to its own length, the gorge up
//! to twice its width. Above those lengths the lines keep the process's course.
use super::cascade_form::{CascadeFormFacts, CascadeGround, CASCADE_FORMS};
use crate::chance::Chance;
use crate::figures::Figured;
use crate::spatial::{trace_paths, xy, Point};
use atlas_chance::profile::{shape, Course, Realization, Setting, Stretch};
use atlas_map::{
    spatial::{Overlay, SpatialKernel},
    Geometry, Id, Position,
};

/// The form a cascade takes, drawn from its ground under its own place.
pub(super) fn cascade_form(
    seed: u64,
    place_id: Id,
    ground: &CascadeGround,
) -> Option<&'static CascadeFormFacts> {
    Chance::for_seed(seed, "hydrology.cascade.form")
        .about(&place_id.to_bytes())
        .item(&CASCADE_FORMS, [0., 0.], ground)
}

/// What a cascade's lines are shaped with: its form, its place, and the map's finest
/// length.
#[derive(Clone, Copy)]
pub(super) struct Shaping<'a> {
    pub form: &'a CascadeFormFacts,
    pub place_id: Id,
    pub seed: u64,
    pub finest_m: f64,
}

impl Shaping<'_> {
    fn chance(&self, purpose: &str) -> Chance {
        Chance::for_seed(self.seed, purpose).about(&self.place_id.to_bytes())
    }
}

/// The brink shaped by its form below its own length, each arm keeping the lip upstream
/// on its left and its ends on the banks, then held inside the channel it crosses.
pub(super) fn shape_brink(
    k: &dyn SpatialKernel,
    crest: &Geometry,
    downstream: Point,
    channel: Option<&Geometry>,
    s: Shaping<'_>,
) -> Result<Geometry, String> {
    let arms: Vec<Vec<Point>> = trace_paths(crest)
        .into_iter()
        .map(|path| path.into_iter().map(xy).collect::<Vec<Point>>())
        .filter(|p| p.len() >= 2)
        .map(|mut p| {
            let (a, b) = (p[0], p[p.len() - 1]);
            let left = [a[1] - b[1], b[0] - a[0]];
            if left[0] * downstream[0] + left[1] * downstream[1] > 0. {
                p.reverse();
            }
            p
        })
        .collect();
    let coarsest = arms.iter().map(|p| length(p)).fold(0., f64::max);
    // Shaping needs an octave between the finest length and the coarsest.
    if coarsest < 4. * s.finest_m {
        return Ok(crest.clone());
    }
    let character = s.form.brink.character(1.);
    let realization = Realization::new(s.chance("hydrology.cascade.brink"));
    // The grain runs along the brink, across the flow.
    let grain = downstream[0].atan2(-downstream[1]);
    let courses: Vec<Course> = arms
        .into_iter()
        .map(|points| Course {
            stretches: vec![Stretch {
                from: 0.,
                to: length(&points),
                character: &character,
                realization,
                grain: Some(grain),
            }],
            points,
            closed: false,
        })
        .collect();
    let setting = Setting {
        finest: s.finest_m,
        coarsest,
        blend: coarsest,
        field: s.chance("hydrology.cascade.brink.field"),
    };
    let shaped = shape(&courses, &[], &setting);
    let lines = Geometry::MultiLineString {
        coordinates: shaped.courses.into_iter().map(positions).collect(),
    };
    let Some(channel) = channel else {
        return Ok(single(lines));
    };
    // Ribs reaching past the banks end at them, as the crest the process made does.
    let kept: Vec<Vec<Position>> = k
        .overlay(&lines, channel, Overlay::Intersection)?
        .map(|g| trace_paths(&g))
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.len() >= 2)
        .collect();
    if kept.is_empty() {
        return Ok(crest.clone());
    }
    Ok(single(Geometry::MultiLineString { coordinates: kept }))
}

/// The gorge shaped by its form below twice its width, the plateau on the left of each
/// wall, with any islets the form leaves standing in it as holes. `None` where the gorge
/// is too narrow for the map to shape.
pub(super) fn shape_gorge(
    gorge: &Geometry,
    along: Point,
    width_m: f64,
    s: Shaping<'_>,
) -> Option<Geometry> {
    let coarsest = 2. * width_m;
    if coarsest < 4. * s.finest_m {
        return None;
    }
    let parts: Vec<&Vec<Vec<Position>>> = match gorge {
        Geometry::Polygon { coordinates } => vec![coordinates],
        Geometry::MultiPolygon { coordinates } => coordinates.iter().collect(),
        _ => return None,
    };
    let character = s.form.gorge.character(1.);
    let realization = Realization::new(s.chance("hydrology.cascade.gorge"));
    let grain = along[1].atan2(along[0]);
    let mut courses = Vec::new();
    let mut owner = Vec::new();
    for (pi, part) in parts.iter().enumerate() {
        for (ri, ring) in part.iter().enumerate() {
            let mut points: Vec<Point> = ring.iter().map(|&q| xy(q)).collect();
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            if points.len() < 3 {
                continue;
            }
            // The outer ring clockwise and each hole anticlockwise, so the plateau lies on
            // the left of every wall.
            if (signed_area(&points) < 0.) != (ri == 0) {
                points.reverse();
            }
            courses.push(Course {
                stretches: vec![Stretch {
                    from: 0.,
                    to: length(&points) + distance(points[0], points[points.len() - 1]),
                    character: &character,
                    realization,
                    grain: Some(grain),
                }],
                points,
                closed: true,
            });
            owner.push(pi);
        }
    }
    let setting = Setting {
        finest: s.finest_m,
        coarsest,
        blend: coarsest,
        field: s.chance("hydrology.cascade.gorge.field"),
    };
    let shaped = shape(&courses, &[], &setting);
    let mut polygons: Vec<Vec<Vec<Position>>> = vec![Vec::new(); parts.len()];
    for (ring, &pi) in shaped.courses.into_iter().zip(&owner) {
        polygons[pi].push(closed(ring));
    }
    for body in shaped.bodies {
        if let Some(&pi) = owner.get(body.course) {
            polygons[pi].push(closed(body.ring));
        }
    }
    polygons.retain(|p| !p.is_empty());
    Some(if polygons.len() == 1 {
        Geometry::Polygon {
            coordinates: polygons.pop().unwrap_or_default(),
        }
    } else {
        Geometry::MultiPolygon {
            coordinates: polygons,
        }
    })
}

fn single(lines: Geometry) -> Geometry {
    match lines {
        Geometry::MultiLineString { mut coordinates } if coordinates.len() == 1 => {
            Geometry::LineString {
                coordinates: coordinates.pop().unwrap_or_default(),
            }
        }
        other => other,
    }
}

fn positions(points: Vec<Point>) -> Vec<Position> {
    points.into_iter().map(Position::XY).collect()
}

/// A shaped ring turned back to the usual winding, outer rings anticlockwise and holes
/// clockwise, and closed.
fn closed(mut ring: Vec<Point>) -> Vec<Position> {
    ring.reverse();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    positions(ring)
}

fn distance(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| distance(w[0], w[1])).sum()
}

fn signed_area(points: &[Point]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hydrology::cascade_form::CascadeForm;
    use atlas_catalogue::Closed;
    use atlas_map::regions::rectangle;
    use atlas_map::Bounds;
    use atlas_spatial::geometry::NativeGeos;

    const SEEDS: u64 = 8;

    fn shaping(form: CascadeForm, seed: u64) -> Shaping<'static> {
        Shaping {
            form: form.item(),
            place_id: Id::from_name(&format!("falls-{seed}")),
            seed,
            finest_m: 4.,
        }
    }

    fn line_points(g: &Geometry) -> Vec<Vec<Point>> {
        trace_paths(g)
            .into_iter()
            .map(|p| p.into_iter().map(xy).collect())
            .collect()
    }

    /// A brink straight across a channel 320 m wide flowing east, the channel's banks
    /// 160 m either side of the river's line.
    fn brink(k: &NativeGeos, form: CascadeForm, seed: u64) -> Geometry {
        let crest = Geometry::LineString {
            coordinates: vec![Position::XY([0., -160.]), Position::XY([0., 160.])],
        };
        let channel = rectangle(Bounds(-2_000., -160., 2_000., 160.));
        shape_brink(k, &crest, [1., 0.], Some(&channel), shaping(form, seed)).unwrap()
    }

    /// Mean length of the shaped brink over the crossing, and the mean of its farthest
    /// reach upstream.
    fn brink_figures(k: &NativeGeos, form: CascadeForm) -> (f64, f64) {
        let (mut stretch, mut back) = (0., 0.);
        for seed in 0..SEEDS {
            let lines = line_points(&brink(k, form, seed));
            for l in &lines {
                for p in l {
                    assert!(
                        p[1].abs() <= 160. + 1e-6,
                        "{form:?} left the channel at {p:?}"
                    );
                }
            }
            stretch += lines.iter().map(|l| length(l)).sum::<f64>() / 320.;
            back += lines.iter().flatten().map(|p| -p[0]).fold(0., f64::max);
        }
        (stretch / SEEDS as f64, back / SEEDS as f64)
    }

    #[test]
    fn a_brink_takes_its_forms_organisation_inside_its_channel() {
        let k = NativeGeos::new(0.01).unwrap();
        let figures: Vec<(f64, f64)> = CascadeForm::ALL
            .iter()
            .map(|&f| brink_figures(&k, f))
            .collect();
        let of = |f: CascadeForm| figures[f as usize];
        for f in CascadeForm::ALL {
            assert!(of(f).0 > 1.02, "{f:?} left its brink straight: {:?}", of(f));
        }
        // A cataract's ribs and chutes lengthen its brink far more than a basalt lip's
        // joints do.
        let (cataract, curtain) = (of(CascadeForm::SteppedCataract), of(CascadeForm::Curtain));
        assert!(
            cataract.0 > curtain.0 * 1.15,
            "cataract {cataract:?}, curtain {curtain:?}"
        );
        // A horseshoe's notches cut back upstream further than a curtain's lip retreats.
        let horseshoe = of(CascadeForm::Horseshoe);
        assert!(
            horseshoe.1 > curtain.1,
            "horseshoe {horseshoe:?}, curtain {curtain:?}"
        );
    }

    #[test]
    fn a_brink_too_short_for_an_octave_is_left_as_the_process_made_it() {
        let k = NativeGeos::new(0.01).unwrap();
        let crest = Geometry::LineString {
            coordinates: vec![Position::XY([0., -6.]), Position::XY([0., 6.])],
        };
        let shaped = shape_brink(
            &k,
            &crest,
            [1., 0.],
            None,
            shaping(CascadeForm::SteppedCataract, 1),
        )
        .unwrap();
        assert_eq!(shaped, crest);
    }

    #[test]
    fn an_island_split_brink_is_shaped_arm_by_arm_and_stays_off_the_island() {
        let k = NativeGeos::new(0.01).unwrap();
        let river = rectangle(Bounds(-2_000., -160., 2_000., 160.));
        let island = rectangle(Bounds(-60., -30., 60., 30.));
        let channel = k
            .overlay(&river, &island, Overlay::Difference)
            .unwrap()
            .unwrap();
        let crest = crate::resolution::shaping::articulate_transverse_crest(
            &k,
            [0., 0.],
            [1., 0.],
            320.,
            40.,
            Some(&channel),
        )
        .unwrap();
        assert_eq!(line_points(&crest).len(), 2, "the island splits the crest");
        let crest_points: usize = line_points(&crest).iter().map(Vec::len).sum();
        let shaped = shape_brink(
            &k,
            &crest,
            [1., 0.],
            Some(&channel),
            shaping(CascadeForm::SteppedCataract, 3),
        )
        .unwrap();
        let arms = line_points(&shaped);
        assert!(arms.len() >= 2, "{} arms", arms.len());
        let points: usize = arms.iter().map(Vec::len).sum();
        assert!(
            points > 4 * crest_points,
            "{points} points from {crest_points}"
        );
        for p in arms.iter().flatten() {
            let on_island = p[0].abs() < 60. - 1e-6 && p[1].abs() < 30. - 1e-6;
            assert!(
                p[1].abs() <= 160. + 1e-6 && !on_island,
                "{p:?} left the water"
            );
        }
    }

    /// A straight gorge a kilometre long and 100 m wide along the x axis.
    fn gorge() -> Geometry {
        rectangle(Bounds(0., -50., 1_000., 50.))
    }

    #[test]
    fn a_gorge_takes_its_forms_walls_and_islets_and_stays_whole() {
        let k = NativeGeos::new(0.01).unwrap();
        let area0 = k.area(&gorge()).unwrap();
        let mut perimeter = [0.; 4];
        let mut islets = [0usize; 4];
        for f in CascadeForm::ALL {
            for seed in 0..SEEDS / 2 {
                let shaped = shape_gorge(&gorge(), [1., 0.], 100., shaping(f, seed))
                    .expect("a gorge wide enough to shape");
                let area = k.area(&shaped).unwrap();
                // A polygon whose rings cross loses or gains area when GEOS rebuilds it.
                let rebuilt = k
                    .buffer(&shaped, 0.)
                    .unwrap()
                    .map_or(0., |g| k.area(&g).unwrap());
                assert!(
                    (rebuilt - area).abs() < 1e-3 * area,
                    "{f:?} made an invalid gorge: {area:.0} rebuilt as {rebuilt:.0}"
                );
                // Alcoves and side slots widen the gorge, spurs narrow it; neither
                // doubles or halves it.
                assert!(
                    (0.5..2.).contains(&(area / area0)),
                    "{f:?} changed the gorge's area from {area0:.0} to {area:.0}"
                );
                let Geometry::Polygon { coordinates } = &shaped else {
                    panic!("{f:?} split the gorge");
                };
                let outer: Vec<Point> = coordinates[0].iter().map(|&q| xy(q)).collect();
                perimeter[f as usize] += 2. * length(&outer) / SEEDS as f64;
                islets[f as usize] += coordinates.len() - 1;
            }
        }
        let p = |f: CascadeForm| perimeter[f as usize];
        assert!(p(CascadeForm::Horseshoe) > 2_220., "{perimeter:?}");
        // A cataract's ragged walls are longer than a recession gorge's straight ones.
        assert!(
            p(CascadeForm::SteppedCataract) > 1.1 * p(CascadeForm::Horseshoe),
            "{perimeter:?}"
        );
        // Islets stand in a cataract's gorge and in no other.
        assert!(
            islets[CascadeForm::SteppedCataract as usize] > 0,
            "{islets:?}"
        );
        assert_eq!(islets[CascadeForm::Horseshoe as usize], 0, "{islets:?}");
        assert_eq!(islets[CascadeForm::Curtain as usize], 0, "{islets:?}");
    }

    #[test]
    fn a_gorge_narrower_than_the_map_resolves_is_not_shaped() {
        assert!(shape_gorge(&gorge(), [1., 0.], 7., shaping(CascadeForm::Curtain, 1)).is_none());
    }
}
