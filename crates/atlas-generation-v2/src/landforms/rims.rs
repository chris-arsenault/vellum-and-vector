//! Landform outlines shaped by their scale-profile catalogues (ADR 0032):
//! - Platforms and escarpments by [`super::rim_form::RIM_FORMS`],
//! - Mountain ranges, fold belts, fault blocks, domes, spreading ridges, and trenches by
//!   [`super::mountain_form::MOUNTAIN_FORMS`],
//! - Volcanic edifices and pits by [`super::edifice_form::EDIFICE_FORMS`],
//! - Impact craters and astroblemes by [`super::crater_form::CRATER_FORMS`].
//!
//! A world or first-articulated map shapes a whole outline down to its finest length. A
//! refined child map shapes, below the parent's finest length, only the runs of an outline
//! near its frame; the rest stays as the parent drew it and fences the shaping.
use super::{
    crater_form::CraterForm, edifice_form::EdificeForm, mountain_form::MountainForm,
    rim_form::RimForm, Form, Framework, Landforms, Shape,
};
use crate::chance::Chance;
use crate::continents::polygons;
use crate::figures::Figured;
use crate::resolution::{Body, SubjectSet};
use crate::spatial::{xy, Point};
use atlas_catalogue::Closed;
use atlas_chance::profile::{shape, Character, Course, Fence, Realization, Setting, Stretch};
use atlas_map::{regions::polygon, spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::Arc;

/// Where a refined map shapes landform outlines: its frame, and the parent's finest length there.
#[derive(Clone, Copy, Debug)]
pub struct Refinement {
    pub frame: Bounds,
    pub parent_finest_m: f64,
}

/// Shape an unclosed anticlockwise base `ring` in `[finest, coarsest]` using `character`.
/// If `coarsest < 2. * finest`, returns the closed base ring unchanged.
pub(super) fn shape_closed_ring(
    ring: &[Point],
    character: &Character,
    world_seed: u64,
    id: Id,
    bearing: f64,
    (finest, coarsest): (f64, f64),
    domain_tag: &str,
) -> Geometry {
    shape_closed_ring_oriented(
        ring,
        character,
        world_seed,
        id,
        bearing,
        (finest, coarsest),
        domain_tag,
        false,
    )
}

/// Shape an unclosed base `ring`, with `hollow = true` keeping surrounding ground on the left
/// (clockwise ring before shaping, reversed back to anticlockwise exterior + clockwise interior
/// holes afterward, as for a collapse pit).
#[expect(
    clippy::too_many_arguments,
    reason = "Ring shaper takes base points, character, seed, feature identity, grain bearing, scale band, purpose tag, and hollow polarity"
)]
pub(super) fn shape_closed_ring_oriented(
    ring: &[Point],
    character: &Character,
    world_seed: u64,
    id: Id,
    bearing: f64,
    (finest, coarsest): (f64, f64),
    domain_tag: &str,
    hollow: bool,
) -> Geometry {
    let mut pts = ring.to_vec();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 {
        return Geometry::Polygon {
            coordinates: vec![close(pts)],
        };
    }
    if (signed_area(&pts) < 0.) != hollow {
        pts.reverse();
    }
    if coarsest < 2. * finest || finest <= 0. {
        if hollow {
            pts.reverse();
        }
        return Geometry::Polygon {
            coordinates: vec![close(pts)],
        };
    }
    let char_tag = format!("{domain_tag}.character");
    let field_tag = format!("{domain_tag}.field");
    let realization =
        Realization::new(Chance::for_seed(world_seed, &char_tag).about(&id.to_bytes()));
    let courses = [Course {
        stretches: vec![Stretch {
            from: 0.,
            to: length(&pts, true),
            character,
            realization,
            grain: Some(bearing),
        }],
        points: pts,
        closed: true,
    }];
    let setting = Setting {
        finest,
        coarsest,
        blend: coarsest,
        field: Chance::for_seed(world_seed, &field_tag).about(&id.to_bytes()),
    };
    let shaped = shape(&courses, &[], &setting);
    let mut main = shaped.courses.into_iter().next().unwrap_or_default();
    if hollow {
        main.reverse();
        let mut rings = vec![close(main)];
        for mut body in shaped.bodies {
            body.ring.reverse();
            rings.push(close(body.ring));
        }
        return Geometry::Polygon { coordinates: rings };
    }
    let mut polys = vec![vec![close(main)]];
    for body in shaped.bodies {
        polys.push(vec![close(body.ring)]);
    }
    if polys.len() == 1 {
        Geometry::Polygon {
            coordinates: polys.pop().unwrap_or_default(),
        }
    } else {
        Geometry::MultiPolygon { coordinates: polys }
    }
}

/// Smooth anticlockwise base ring buffered around a polyline `spine` by `half_width_m` and
/// resampled to `step_m` so the profile shaper adds every detail below `half_width_m`.
pub(super) fn corridor_ring(
    k: &dyn SpatialKernel,
    spine: &[Point],
    half_width_m: f64,
    step_m: f64,
) -> Result<Option<Vec<Point>>, String> {
    if spine.len() < 2 || half_width_m <= 0. {
        return Ok(None);
    }
    let line = Geometry::LineString {
        coordinates: spine.iter().copied().map(Position::XY).collect(),
    };
    let Some(buffered) = k.buffer(&line, half_width_m)?.and_then(polygon) else {
        return Ok(None);
    };
    let parts = polygons(&buffered)?;
    let Some(best_ring) = parts
        .iter()
        .filter_map(|p| p.first())
        .max_by(|a, b| {
            let pa: Vec<Point> = a.iter().map(|&q| xy(q)).collect();
            let pb: Vec<Point> = b.iter().map(|&q| xy(q)).collect();
            signed_area(&pa)
                .abs()
                .total_cmp(&signed_area(&pb).abs())
        })
    else {
        return Ok(None);
    };
    let mut pts: Vec<Point> = best_ring.iter().map(|&q| xy(q)).collect();
    if pts.len() > 1 && pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 {
        return Ok(None);
    }
    if signed_area(&pts) < 0. {
        pts.reverse();
    }
    Ok(Some(resample_closed_ring(&pts, step_m.max(2.))))
}

fn resample_closed_ring(ring: &[Point], step_m: f64) -> Vec<Point> {
    let n = ring.len();
    if n < 3 {
        return ring.to_vec();
    }
    let mut out = Vec::new();
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        let segs = ((d / step_m).ceil() as usize).clamp(1, 256);
        for s in 0..segs {
            let t = s as f64 / segs as f64;
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    out
}

impl Landforms {
    /// Shape every profile-backed landform outline (`RIM_FORMS`, `MOUNTAIN_FORMS`,
    /// `EDIFICE_FORMS`, `CRATER_FORMS`) at lengths from `finest_m` up to its coarsest length,
    /// or up to the parent's finest length where `refinement` is given.
    pub fn shape_rims(
        &mut self,
        k: &dyn SpatialKernel,
        world_seed: u64,
        finest_m: f64,
        refinement: Option<Refinement>,
    ) -> Result<(), String> {
        let rim_chars: Vec<Character> = RimForm::ALL
            .iter()
            .map(|f| f.item().character(1.))
            .collect();
        let mountain_chars: Vec<Character> = MountainForm::ALL
            .iter()
            .map(|f| f.item().character(1.))
            .collect();
        let edifice_chars: Vec<Character> = EdificeForm::ALL
            .iter()
            .map(|f| f.item().character(1.))
            .collect();
        let crater_chars: Vec<Character> = CraterForm::ALL
            .iter()
            .map(|f| f.item().character(1.))
            .collect();

        let mut updated_bodies: Vec<(Id, Geometry, f64)> = Vec::new();

        for form in &mut self.forms {
            if form.pinned {
                continue;
            }
            let spec: Option<(&Geometry, Bounds, f64, &Character, &'static str, bool)> =
                match &form.framework {
                    Some(Framework::Platform {
                        outline,
                        bounds,
                        rim: Some(rim),
                        ..
                    }) => Some((
                        outline,
                        *bounds,
                        rim.coarsest_m,
                        &rim_chars[rim.form.ordinal()],
                        "landform.rim",
                        false,
                    )),
                    Some(Framework::Orogen {
                        outline,
                        bounds,
                        form: mf,
                        coarsest_m,
                        ..
                    }) => Some((
                        outline,
                        *bounds,
                        *coarsest_m,
                        &mountain_chars[mf.ordinal()],
                        "orogen.mountain",
                        false,
                    )),
                    Some(Framework::Edifice {
                        outline: Some(outline),
                        bounds: Some(bounds),
                        form: Some(ef),
                        coarsest_m,
                        ..
                    }) => Some((
                        outline,
                        *bounds,
                        *coarsest_m,
                        &edifice_chars[ef.ordinal()],
                        "volcanic.edifice",
                        form.kind == Shape::Crater,
                    )),
                    Some(Framework::Impact {
                        outline: Some(outline),
                        bounds: Some(bounds),
                        crater_form: Some(cf),
                        coarsest_m,
                        ..
                    }) => Some((
                        outline,
                        *bounds,
                        *coarsest_m,
                        &crater_chars[cf.ordinal()],
                        "impact.crater",
                        false,
                    )),
                    _ => None,
                };
            let Some((outline, bounds, raw_coarsest, character, tag, hollow)) = spec else {
                continue;
            };
            let coarsest =
                refinement.map_or(raw_coarsest, |r| r.parent_finest_m.min(raw_coarsest));
            if coarsest < 2. * finest_m {
                continue;
            }
            let near = refinement.map(|r| grow(r.frame, coarsest));
            if near.is_some_and(|n| !overlaps(n, bounds)) {
                continue;
            }
            let shaped = shape_outline(
                outline,
                &Rimmed {
                    form,
                    character,
                    world_seed,
                    tag,
                    hollow,
                },
                (finest_m, coarsest),
                near,
            );
            let Some(shaped) = shaped else { continue };
            let shaped_bounds = k.bounds(&shaped)?;
            let id = form.id;
            let width = form.width;
            let linear = form.kind.linear();
            let form_mut = Arc::make_mut(form);
            match &mut form_mut.framework {
                Some(Framework::Platform {
                    outline, bounds, ..
                })
                | Some(Framework::Orogen {
                    outline, bounds, ..
                }) => {
                    *outline = shaped.clone();
                    *bounds = shaped_bounds;
                }
                Some(Framework::Edifice {
                    outline, bounds, ..
                })
                | Some(Framework::Impact {
                    outline, bounds, ..
                }) => {
                    *outline = Some(shaped.clone());
                    *bounds = Some(shaped_bounds);
                }
                _ => {}
            }
            updated_bodies.push((id, shaped, if linear { width } else { width * 0.5 }));
        }

        if !updated_bodies.is_empty() {
            sync_subject_bodies(&mut self.orogens, &updated_bodies, true);
            sync_subject_bodies(&mut self.escarpments, &updated_bodies, false);
            sync_subject_bodies(&mut self.volcanics, &updated_bodies, false);
            sync_subject_bodies(&mut self.impacts, &updated_bodies, false);
        }
        Ok(())
    }

    /// Synchronize inherited subject `Body` footprints with any refined `Form` outlines in `self.forms`.
    pub fn sync_subject_outlines(&mut self) {
        let mut updates = Vec::new();
        for f in &self.forms {
            let outline = match &f.framework {
                Some(Framework::Platform { outline, .. } | Framework::Orogen { outline, .. }) => {
                    Some(outline.clone())
                }
                Some(
                    Framework::Edifice {
                        outline: Some(outline),
                        ..
                    }
                    | Framework::Impact {
                        outline: Some(outline),
                        ..
                    },
                ) => Some(outline.clone()),
                _ => None,
            };
            if let Some(g) = outline {
                let r = if f.kind.linear() {
                    f.width
                } else {
                    f.width * 0.5
                };
                updates.push((f.id, g, r));
            }
        }
        if !updates.is_empty() {
            sync_subject_bodies(&mut self.orogens, &updates, true);
            sync_subject_bodies(&mut self.escarpments, &updates, false);
            sync_subject_bodies(&mut self.volcanics, &updates, false);
            sync_subject_bodies(&mut self.impacts, &updates, false);
        }
    }
}

fn sync_subject_bodies<D>(
    set: &mut SubjectSet<D>,
    updates: &[(Id, Geometry, f64)],
    keep_linear_geometry: bool,
) where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    if set.is_empty() {
        return;
    }
    let Ok(mut subjects) = set.all() else {
        return;
    };
    let mut changed = false;
    for s in &mut subjects {
        if let Some((_, geom, r)) = updates.iter().find(|(id, _, _)| *id == s.place_id) {
            let radius = s.roles.body.as_ref().map_or(*r, |b| b.characteristic_m);
            s.roles.body = Some(Body::new(geom.clone(), radius));
            if !keep_linear_geometry
                || matches!(
                    s.geometry,
                    Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }
                )
            {
                s.geometry = geom.clone();
            }
            changed = true;
        }
    }
    if changed {
        *set = SubjectSet::from_subjects(subjects);
    }
}

/// A landform whose outline is shaped, and the draws it is shaped with.
struct Rimmed<'a> {
    form: &'a Form,
    character: &'a Character,
    world_seed: u64,
    tag: &'static str,
    hollow: bool,
}

/// One ring of the outline, its points without the closing repeat, kept with the
/// standing ground on its left.
struct Ring {
    points: Vec<Point>,
    runs: Vec<(usize, usize)>,
}

/// The outline shaped by its character, or `None` where nothing of it lies near the frame.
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
            let want_positive = if rimmed.hollow { i != 0 } else { i == 0 };
            if (signed_area(&points) > 0.) != want_positive {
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
    let char_tag = format!("{}.character", rimmed.tag);
    let field_tag = format!("{}.field", rimmed.tag);
    let realization = Realization::new(
        Chance::for_seed(rimmed.world_seed, &char_tag).about(&rimmed.form.id.to_bytes()),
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
        field: Chance::for_seed(rimmed.world_seed, &field_tag).about(&rimmed.form.id.to_bytes()),
    };
    let shaped = shape(&courses, &fences, &setting);
    let mut next = shaped.courses.into_iter();
    if rimmed.hollow {
        let mut out_rings: Vec<Vec<Position>> = Vec::new();
        for ring in rings.iter().flatten() {
            let mut pts = splice(ring, &mut next);
            pts.reverse();
            out_rings.push(close(pts));
        }
        for mut body in shaped.bodies {
            body.ring.reverse();
            out_rings.push(close(body.ring));
        }
        return Some(Geometry::Polygon {
            coordinates: out_rings,
        });
    }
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
    use atlas_map::Id;
    use atlas_spatial::geometry::NativeGeos;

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
            ..Default::default()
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
        assert!(s > square * 1.05, "a sag rim is shaped too: {s:.0} m");
        assert!(c > s * 1.3, "canyon rim {c:.0} m against sag rim {s:.0} m");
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
        assert!(within(&after) > 4 * within(&before));
    }
}
