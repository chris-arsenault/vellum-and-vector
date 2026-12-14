//! Plateau and basin outlines shaped by their rim forms (ADR 0032).
//!
//! A platform's outline is its ground grown back from a core, round below the growth's
//! radius. The rim form shapes every length below that radius with the generic shaper,
//! as a coast form shapes a coast: canyons cut back into the platform, lobes reach out
//! from it, outliers stand apart beyond it. A world shapes its whole outlines down to its
//! finest length. A refined region shapes, below the parent's finest length, only the
//! parts of an outline near its frame; the rest stays as the parent drew it and fences
//! the shaping.
use super::{rim_form::RimForm, Form, Framework, Landforms};
use crate::chance::Chance;
use crate::continents::polygons;
use crate::figures::Figured;
use crate::spatial::{xy, Point};
use atlas_catalogue::Closed;
use atlas_chance::profile::{shape, Character, Course, Fence, Realization, Setting, Stretch};
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Position};
use std::sync::Arc;

/// Where a refined map shapes rims: its frame, and the parent's finest length there.
#[derive(Clone, Copy, Debug)]
pub struct Refinement {
    pub frame: Bounds,
    pub parent_finest_m: f64,
}

impl Landforms {
    /// Shape every platform's outline by its rim form, at lengths from `finest_m` up to
    /// the rim's coarsest, or up to the parent's finest where `refinement` is given.
    pub fn shape_rims(
        &mut self,
        k: &dyn SpatialKernel,
        world_seed: u64,
        finest_m: f64,
        refinement: Option<Refinement>,
    ) -> Result<(), String> {
        let characters: Vec<Character> = RimForm::ALL
            .iter()
            .map(|f| f.item().character(1.))
            .collect();
        for form in &mut self.forms {
            let Some(Framework::Platform {
                outline,
                bounds,
                rim: Some(rim),
                ..
            }) = &form.framework
            else {
                continue;
            };
            if form.pinned {
                continue;
            }
            let coarsest =
                refinement.map_or(rim.coarsest_m, |r| r.parent_finest_m.min(rim.coarsest_m));
            // Shaping needs at least one octave between the finest length and the
            // coarsest.
            if coarsest < 2. * finest_m {
                continue;
            }
            let near = refinement.map(|r| grow(r.frame, coarsest));
            if near.is_some_and(|n| !overlaps(n, *bounds)) {
                continue;
            }
            let shaped = shape_outline(
                outline,
                &Rimmed {
                    form,
                    character: &characters[rim.form as usize],
                    world_seed,
                },
                (finest_m, coarsest),
                near,
            );
            let Some(shaped) = shaped else { continue };
            let shaped_bounds = k.bounds(&shaped)?;
            let form = Arc::make_mut(form);
            if let Some(Framework::Platform {
                outline, bounds, ..
            }) = &mut form.framework
            {
                *outline = shaped;
                *bounds = shaped_bounds;
            }
        }
        Ok(())
    }
}

/// A platform whose outline is shaped, and the draws it is shaped with.
struct Rimmed<'a> {
    form: &'a Form,
    character: &'a Character,
    world_seed: u64,
}

/// One ring of the outline, its points without the closing repeat, kept with the
/// platform on its left.
struct Ring {
    points: Vec<Point>,
    /// The runs of the ring shaped, as first index and count; one run of every point is
    /// the whole ring.
    runs: Vec<(usize, usize)>,
}

/// The outline shaped by its rim, or `None` where nothing of it lies near the frame.
fn shape_outline(
    outline: &Geometry,
    rimmed: &Rimmed<'_>,
    (finest, coarsest): (f64, f64),
    near: Option<Bounds>,
) -> Option<Geometry> {
    let parts = polygons(outline).ok()?;
    let mut rings: Vec<Vec<Ring>> = Vec::with_capacity(parts.len());
    for part in parts {
        let mut kept = Vec::with_capacity(part.len());
        for (i, ring) in part.iter().enumerate() {
            let mut points: Vec<Point> = ring.iter().map(|&p| xy(p)).collect();
            if points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            // The exterior runs anticlockwise and the holes clockwise, so the platform
            // lies on the left of each.
            if (signed_area(&points) > 0.) != (i == 0) {
                points.reverse();
            }
            let runs = runs_near(&points, near);
            kept.push(Ring { points, runs });
        }
        rings.push(kept);
    }
    if rings.iter().flatten().all(|r| r.runs.is_empty()) {
        return None;
    }
    let mut courses = Vec::new();
    let mut fences = Vec::new();
    let realization = Realization::new(
        Chance::for_seed(rimmed.world_seed, "landform.rim.character")
            .about(&rimmed.form.id.to_bytes()),
    );
    for ring in rings.iter().flatten() {
        let n = ring.points.len();
        for &(first, count) in &ring.runs {
            let points: Vec<Point> = (0..count).map(|o| ring.points[(first + o) % n]).collect();
            let closed = count == n;
            courses.push(Course {
                stretches: vec![Stretch {
                    from: 0.,
                    to: length(&points, closed),
                    character: rimmed.character,
                    realization,
                    grain: Some(rimmed.form.bearing),
                }],
                points,
                closed,
            });
        }
        for rest in between(n, &ring.runs) {
            fences.push(Fence {
                points: (0..rest.1).map(|o| ring.points[(rest.0 + o) % n]).collect(),
                closed: false,
            });
        }
    }
    let setting = Setting {
        finest,
        coarsest,
        blend: coarsest,
        field: Chance::for_seed(rimmed.world_seed, "landform.rim.field")
            .about(&rimmed.form.id.to_bytes()),
    };
    let shaped = shape(&courses, &fences, &setting);
    let mut next = shaped.courses.into_iter();
    let mut polygons: Vec<Vec<Vec<Position>>> = Vec::new();
    for part in &rings {
        let mut out = Vec::with_capacity(part.len());
        for ring in part {
            out.push(close(splice(ring, &mut next)));
        }
        polygons.push(out);
    }
    for body in shaped.bodies {
        polygons.push(vec![close(body.ring)]);
    }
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

/// The runs of a ring that lie within `near`, as first index and count, each reaching one
/// point beyond on either side so its fixed ends lie outside. With no bound, or with every
/// point within it, the whole ring is one run.
fn runs_near(points: &[Point], near: Option<Bounds>) -> Vec<(usize, usize)> {
    let n = points.len();
    if n < 3 {
        return vec![];
    }
    let Some(b) = near else {
        return vec![(0, n)];
    };
    let inside: Vec<bool> = points
        .iter()
        .map(|p| p[0] >= b.0 && p[0] <= b.2 && p[1] >= b.1 && p[1] <= b.3)
        .collect();
    let keep: Vec<bool> = (0..n)
        .map(|i| inside[(i + n - 1) % n] || inside[i] || inside[(i + 1) % n])
        .collect();
    let Some(start) = keep.iter().position(|&k| !k) else {
        return vec![(0, n)];
    };
    let mut runs = Vec::new();
    let mut o = 0;
    while o < n {
        if !keep[(start + o) % n] {
            o += 1;
            continue;
        }
        let first = o;
        while o < n && keep[(start + o) % n] {
            o += 1;
        }
        runs.push(((start + first) % n, o - first));
    }
    runs
}

/// The stretches of a ring between its runs, sharing their end points.
fn between(n: usize, runs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    if runs.is_empty() || runs[0].1 >= n {
        return vec![];
    }
    let mut sorted = runs.to_vec();
    sorted.sort_by_key(|r| r.0);
    let mut out = Vec::new();
    for (i, &(from, count)) in sorted.iter().enumerate() {
        let end = (from + count - 1) % n;
        let next = sorted[(i + 1) % sorted.len()].0;
        let gap = (next + n - end) % n;
        if gap > 0 {
            out.push((end, gap + 1));
        }
    }
    out
}

/// A ring with its runs replaced by their shaped courses, taken in order from `next`.
fn splice(ring: &Ring, next: &mut impl Iterator<Item = Vec<Point>>) -> Vec<Point> {
    let n = ring.points.len();
    if ring.runs.is_empty() {
        return ring.points.clone();
    }
    let mut shaped: Vec<(usize, usize, Vec<Point>)> = ring
        .runs
        .iter()
        .map(|&(from, count)| (from, count, next.next().unwrap_or_default()))
        .collect();
    if let [(0, count, points)] = shaped.as_slice() {
        if *count == n {
            return points.clone();
        }
    }
    shaped.sort_by_key(|r| r.0);
    let mut out = Vec::new();
    for (i, (from, count, points)) in shaped.iter().enumerate() {
        out.extend(points.iter().copied());
        let end = (from + count - 1) % n;
        let next = shaped[(i + 1) % shaped.len()].0;
        let mut j = (end + 1) % n;
        while j != next {
            out.push(ring.points[j]);
            j = (j + 1) % n;
        }
    }
    out
}

fn close(points: Vec<Point>) -> Vec<Position> {
    let mut ring: Vec<Position> = points.into_iter().map(Position::XY).collect();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    ring
}

fn length(points: &[Point], closed: bool) -> f64 {
    let open: f64 = points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum();
    match (closed, points.first(), points.last()) {
        (true, Some(a), Some(b)) => open + (a[0] - b[0]).hypot(a[1] - b[1]),
        _ => open,
    }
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

fn grow(b: Bounds, by: f64) -> Bounds {
    Bounds(b.0 - by, b.1 - by, b.2 + by, b.3 + by)
}

fn overlaps(a: Bounds, b: Bounds) -> bool {
    a.0 <= b.2 && b.0 <= a.2 && a.1 <= b.3 && b.1 <= a.3
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::landforms::{FormControls, Rim, Shape};
    use crate::structure::{Crust, Province};
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::Id;

    const SIDE: f64 = 100_000.;

    fn plateau(k: &NativeGeos, form: RimForm) -> Landforms {
        let outline = atlas_map::regions::rectangle(Bounds(0., 0., SIDE, SIDE));
        let province = Province {
            pinned: false,
            id: Id::from_name("rim-province"),
            parent: Id::NIL,
            geometry: outline.clone(),
            center: [SIDE / 2., SIDE / 2.],
            crust: Crust::Sedimentary,
            bearing: 0.,
            length: SIDE,
            corridors: crate::spatial::Graph::default(),
        };
        let mut f = Form::declared(
            k,
            &province,
            7,
            FormControls::default(),
            Shape::Plateau,
            Id::from_name("rim-plateau"),
        )
        .unwrap();
        f.framework = Some(Framework::Platform {
            outline,
            bounds: Bounds(0., 0., SIDE, SIDE),
            shoulder: 5_000.,
            tilt: 0.,
            steps: 1.,
            fill_metres: 0.,
            rim: Some(Rim {
                form,
                coarsest_m: 16_000.,
            }),
        });
        Landforms {
            forms: vec![Arc::new(f)],
            volcanics: Default::default(),
        }
    }

    fn outline(l: &Landforms) -> Vec<Vec<Vec<Point>>> {
        let Some(Framework::Platform { outline, .. }) = &l.forms[0].framework else {
            panic!("a platform");
        };
        polygons(outline)
            .unwrap()
            .iter()
            .map(|p| {
                p.iter()
                    .map(|r| r.iter().map(|&q| xy(q)).collect())
                    .collect()
            })
            .collect()
    }

    fn perimeter(ring: &[Point]) -> f64 {
        length(ring, false)
    }

    #[test]
    fn a_plateau_rim_takes_its_forms_organisation() {
        let k = NativeGeos::new(0.01).unwrap();
        let shaped = |form| {
            let mut l = plateau(&k, form);
            l.shape_rims(&k, 11, 400., None).unwrap();
            outline(&l)
        };
        let canyon = shaped(RimForm::CanyonCut);
        let mesa = shaped(RimForm::MesaAndButte);
        let sag = shaped(RimForm::SagRim);
        let square = 4. * SIDE;
        let (c, s) = (perimeter(&canyon[0][0]), perimeter(&sag[0][0]));
        // Canyons cut back into the plateau lengthen its rim far more than the gentle
        // valleys of a sag rim do.
        assert!(s > square * 1.05, "a sag rim is shaped too: {s:.0} m");
        assert!(c > s * 1.3, "canyon rim {c:.0} m against sag rim {s:.0} m");
        // A breakaway leaves outliers standing beyond the rim; a sag rim leaves none.
        assert!(mesa.len() > 3, "{} parts of the mesa rim", mesa.len());
        assert_eq!(sag.len(), 1);
    }

    #[test]
    fn a_region_shapes_only_the_rim_near_it_and_finer_than_its_parent() {
        let k = NativeGeos::new(0.01).unwrap();
        let mut world = plateau(&k, RimForm::CanyonCut);
        world.shape_rims(&k, 11, 2_000., None).unwrap();
        let before = outline(&world);
        let mut region = world.clone();
        let frame = Bounds(SIDE - 10_000., 40_000., SIDE + 10_000., 60_000.);
        region
            .shape_rims(
                &k,
                11,
                100.,
                Some(Refinement {
                    frame,
                    parent_finest_m: 2_000.,
                }),
            )
            .unwrap();
        let after = outline(&region);
        // Splicing may start the ring elsewhere, so compare the far points in order.
        let far = |rings: &Vec<Vec<Vec<Point>>>| -> Vec<Point> {
            let mut points: Vec<Point> = rings[0][0]
                .iter()
                .copied()
                .filter(|p| p[0] < SIDE / 2.)
                .collect();
            points.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            points.dedup();
            points
        };
        assert_eq!(
            far(&before),
            far(&after),
            "the rim far from the region moved"
        );
        let within = |rings: &Vec<Vec<Vec<Point>>>| {
            rings[0][0]
                .iter()
                .filter(|p| p[0] > frame.0 && p[0] < frame.2 && p[1] > frame.1 && p[1] < frame.3)
                .count()
        };
        assert!(
            within(&after) > 4 * within(&before),
            "{} points near the region before, {} after",
            within(&before),
            within(&after)
        );
    }
}
