//! Structural refinement operators: **Delineate**, **Articulate**, **Decompose**, **Manifest**,
//! and **Generalize**—all routing containment, clipping, distance, and intersection through the
//! shared [`SpatialKernel`] and minting new constituent identities strictly from [`Lineage`].
use super::{
    commitment::{Established, Potential},
    reconcile::{default_retain_score, locus_correspondence, reconcile},
    roles::{lineage_discovery_id, Body, CourseProfile, Influence, Locus, Region, Relation},
};
use crate::{
    forming::{form, level, Contour, Edge, Extent, Ground as FormGround, Seed, Style, Swell},
    spatial::Point,
};
use atlas_map::{
    regions::{parts, polygon, rectangle},
    spatial::{BoundsIndex, Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;

// ---------------------------------------------------------------------------
// 1. Delineate
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct DelineationSpec {
    pub threshold: f64,
    pub hysteresis_low: Option<f64>,
    pub min_area_km2: f64,
    pub mesh_m: f64,
}

pub fn delineate_field(
    k: &dyn SpatialKernel,
    area: &Geometry,
    evidence: &dyn Fn(Point) -> Result<f64, String>,
    spec: DelineationSpec,
    edge: &Edge<'_>,
) -> Result<Vec<Region>, String> {
    let core = level(
        k,
        area,
        evidence,
        Contour {
            level: spec.threshold,
            above: true,
            mesh_m: spec.mesh_m,
        },
        edge,
    )?;
    let Some(core) = core else {
        return Ok(vec![]);
    };
    let candidate_geom = match spec.hysteresis_low {
        Some(low) if low < spec.threshold => level(
            k,
            area,
            evidence,
            Contour {
                level: low,
                above: true,
                mesh_m: spec.mesh_m,
            },
            edge,
        )?
        .unwrap_or(core.clone()),
        _ => core.clone(),
    };
    let min_area_m2 = spec.min_area_km2.max(0.) * 1e6;
    let mut out = Vec::new();
    for part in parts(&candidate_geom) {
        if k.area(&part)? < min_area_m2 {
            continue;
        }
        if spec.hysteresis_low.is_some_and(|low| low < spec.threshold)
            && !k.relation(&part, &core, Predicate::Intersects)?
        {
            continue;
        }
        out.push(Region::new(part));
    }
    Ok(out)
}

pub fn delineate_potential<F>(
    k: &dyn SpatialKernel,
    area: &Geometry,
    potential: &Potential<F>,
    spec: DelineationSpec,
    edge: &Edge<'_>,
) -> Result<Vec<Region>, String>
where
    F: Fn(Point) -> Result<f64, String>,
{
    delineate_field(k, area, &potential.suitability, spec, edge)
}

// ---------------------------------------------------------------------------
// 2. Articulate
// ---------------------------------------------------------------------------

/// Intersect an active `channel_surface` polygon with a perpendicular transect at `station_m`
/// along `profile`, returning one or more crest lines (automatically splitting into separate
/// arms around islands).
pub fn articulate_course_crest(
    k: &dyn SpatialKernel,
    channel_surface: &Geometry,
    profile: &CourseProfile,
    station_m: f64,
    cut_half_width_m: f64,
) -> Result<Vec<Geometry>, String> {
    let (center, tangent) = profile.sample_at(k, station_m)?;
    let normal = [-tangent[1], tangent[0]];
    let a = Position::XY([
        center[0] - normal[0] * cut_half_width_m,
        center[1] - normal[1] * cut_half_width_m,
    ]);
    let b = Position::XY([
        center[0] + normal[0] * cut_half_width_m,
        center[1] + normal[1] * cut_half_width_m,
    ]);
    let transect = Geometry::LineString {
        coordinates: vec![a, b],
    };
    let Some(clipped) = k.overlay(&transect, channel_surface, Overlay::Intersection)? else {
        return Ok(vec![]);
    };
    Ok(crate::spatial::trace_paths(&clipped)
        .into_iter()
        .filter(|path| path.len() >= 2)
        .map(|coordinates| Geometry::LineString { coordinates })
        .collect())
}

#[derive(Clone, Copy, Debug)]
pub struct BodyArticulationSpec<'a> {
    pub characteristic_m: f64,
    pub relief_scale_m: f64,
    pub mesh_m: f64,
    pub seed: u64,
    pub purpose: &'a str,
}

/// Articulate a coarse [`Locus`] into an asymmetric, elevation-guided [`Body`] via `forming::form`.
pub fn articulate_body_contour(
    k: &dyn SpatialKernel,
    area: &Geometry,
    locus: Locus,
    sample_elevation: &dyn Fn(Point) -> Result<f64, String>,
    spec: BodyArticulationSpec<'_>,
) -> Result<Option<Body>, String> {
    let radius = spec.characteristic_m.max(spec.mesh_m * 2.);
    let p = locus.position;
    let window = rectangle(Bounds(
        p[0] - radius * 2.2,
        p[1] - radius * 2.2,
        p[0] + radius * 2.2,
        p[1] + radius * 2.2,
    ));
    let Some(clipped_area) = k
        .overlay(area, &window, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    let base_h = sample_elevation(p)?;
    let relief_scale = spec.relief_scale_m.max(1.);
    let step = (radius * 0.16).max(spec.mesh_m * 0.5);
    let km2 = (std::f64::consts::PI * radius * radius) / 1e6;
    let places = form(
        k,
        &FormGround {
            area: &clipped_area,
            parts: &[],
        },
        &Style {
            purpose: spec.purpose,
            seed: spec.seed,
            mesh_m: step,
            detail: None,
            sample: sample_elevation,
            favour: &|h: &f64| {
                let dh = (*h - base_h).abs() / relief_scale;
                (0.12 + 0.88 * (-0.5 * dh * dh).exp()).clamp(0.05, 1.0)
            },
            toll: &|a: &f64, b: &f64| ((*a - *b).abs() / relief_scale) * radius * 0.75,
            drag: None,
            seeds: vec![Seed {
                at: p,
                cause: None,
                km2: km2.max((step * step * 3.) / 1e6),
                reach_m: radius * 2.2,
            }],
            scattered: None,
            extent: Extent::Budget,
            pace: Swell {
                strength: 0.45,
                scale_m: (radius * 0.8).max(step * 2.),
            },
            warp: Swell {
                strength: (step * 0.85).min(radius * 0.2),
                scale_m: (radius * 0.7).max(step * 2.),
            },
        },
    )?;
    let Some(place) = places.into_iter().next() else {
        return Ok(None);
    };
    let char_m = k.area(&place.geometry)?.sqrt();
    Ok(Some(Body::new(place.geometry, char_m)))
}

// ---------------------------------------------------------------------------
// 3. Decompose (kernel containment + distance, parent reconciliation + Lineage IDs)
// ---------------------------------------------------------------------------

/// A durable constituent belonging to a named parent complex via [`Relation::PartOf`].
#[derive(Clone, Debug, PartialEq)]
pub struct Constituent<T> {
    pub id: Id,
    pub whole_id: Id,
    pub anchor: Point,
    pub relation: Relation,
    pub data: T,
}

/// Parameters for [`decompose_complex`].
#[derive(Clone, Copy, Debug)]
pub struct DecomposeSpec<'a> {
    pub lineage: Lineage,
    pub whole_id: Id,
    pub tag: &'a str,
    pub frame: Bounds,
    pub min_separation_m: f64,
    pub snap_tolerance_m: f64,
}

/// Resolve constituent candidates inside `spec.frame` under an established parent complex
/// `spec.whole_id`, using the shared [`SpatialKernel`] for frame coverage and separation:
/// - Reconciles candidates against `existing` parent constituents first so known members keep
///   their exact identities even when slightly shifted.
/// - Mints identities for genuinely new members strictly from [`Lineage`] + `whole_id` + ordinal
///   (never from rounded coordinates).
/// - Preserves [`Relation::PartOf`] pointing to `whole_id` across partial frame crops.
pub fn decompose_complex<T>(
    k: &dyn SpatialKernel,
    spec: DecomposeSpec<'_>,
    existing: &[Established<Locus>],
    candidates: Vec<T>,
    anchor_of: impl Fn(&T) -> Point,
) -> Result<Vec<Constituent<T>>, String> {
    let frame_mask = k.prepare_area(&rectangle(spec.frame))?;
    let mut filtered: Vec<(Point, T)> = Vec::new();
    let mut kept_geoms: Vec<Geometry> = Vec::new();
    let mut kept_index = BoundsIndex::default();

    for item in candidates {
        let p = anchor_of(&item);
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        if !frame_mask.covers(&pt)? {
            continue;
        }
        let r = spec.min_separation_m;
        let dup = kept_index
            .query(Bounds(p[0] - r, p[1] - r, p[0] + r, p[1] + r))
            .into_iter()
            .any(|idx| k.distance(&kept_geoms[idx], &pt).is_ok_and(|d| d < r));
        if dup {
            continue;
        }
        kept_index.push(k.bounds(&pt)?);
        kept_geoms.push(pt);
        filtered.push((p, item));
    }

    let mut scores: Vec<Vec<Option<f64>>> = Vec::with_capacity(existing.len());
    for parent in existing {
        let mut row = Vec::with_capacity(filtered.len());
        for (pt, _) in &filtered {
            row.push(locus_correspondence(
                k,
                &parent.subject,
                parent.resolution,
                parent
                    .authority
                    .is_locked(atlas_map::ResolutionDimension::Location),
                *pt,
                spec.snap_tolerance_m,
            )?);
        }
        scores.push(row);
    }
    let indices: Vec<usize> = (0..filtered.len()).collect();
    let rec = reconcile(existing, &indices, default_retain_score, |p, &ci| {
        let pi = existing.iter().position(|e| e.id == p.id)?;
        scores[pi][ci]
    });

    let mut id_for_cand: Vec<Option<Id>> = vec![None; filtered.len()];
    let mut used_ids: Vec<Id> = existing.iter().map(|e| e.id).collect();
    for m in &rec.matched {
        id_for_cand[m.candidate_index] = Some(m.parent_id);
    }
    for (ordinal, &ci) in rec.discovered.iter().enumerate() {
        let mut id = lineage_discovery_id(spec.lineage, spec.whole_id, spec.tag, ordinal);
        let mut salt = 1u32;
        while used_ids.contains(&id) {
            id = Id::v5(id, &salt.to_le_bytes());
            salt += 1;
        }
        used_ids.push(id);
        id_for_cand[ci] = Some(id);
    }

    let mut out = Vec::with_capacity(filtered.len());
    for (ci, (anchor, data)) in filtered.into_iter().enumerate() {
        let id =
            id_for_cand[ci].expect("every filtered candidate receives a matched or lineage ID");
        out.push(Constituent {
            id,
            whole_id: spec.whole_id,
            anchor,
            relation: Relation::PartOf {
                whole: spec.whole_id,
            },
            data,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 4. Manifest
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Manifested<O> {
    pub id: Id,
    pub causes: Vec<Id>,
    pub relation: Relation,
    pub outcome: O,
}

pub fn manifest_from<O>(
    k: &dyn SpatialKernel,
    influences: &[Influence],
    candidates: &[(Id, Point)],
    evaluate: impl Fn(Id, Point, &[(&Influence, f64)]) -> Result<Option<(O, String)>, String>,
) -> Result<Vec<Manifested<O>>, String> {
    let mut out = Vec::new();
    for &(anchor_id, p) in candidates {
        let mut active: Vec<(&Influence, f64)> = Vec::new();
        for inf in influences {
            if let Some(d) = inf.distance_within(k, p)? {
                active.push((inf, d));
            }
        }
        if active.is_empty() {
            continue;
        }
        if let Some((outcome, reason)) = evaluate(anchor_id, p, &active)? {
            let mut causes: Vec<Id> = active.iter().map(|(inf, _)| inf.cause).collect();
            causes.sort();
            causes.dedup();
            let mut key = anchor_id.to_bytes().to_vec();
            for c in &causes {
                key.extend_from_slice(&c.to_bytes());
            }
            let id = Id::v5(Id::from_name("resolution.manifestation"), &key);
            let relation = Relation::ManifestationOf {
                causes: causes.clone(),
                reason,
            };
            out.push(Manifested {
                id,
                causes,
                relation,
                outcome,
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 5. Generalize
// ---------------------------------------------------------------------------

pub fn generalize_envelope(
    k: &dyn SpatialKernel,
    bodies: &[Body],
) -> Result<Option<Region>, String> {
    let polys: Vec<Geometry> = bodies
        .iter()
        .filter_map(|b| polygon(b.geometry.clone()))
        .collect();
    if polys.is_empty() {
        return Ok(None);
    }
    Ok(k.union_all(&polys)?.and_then(polygon).map(Region::new))
}

pub fn generalize_locus(weighted_points: &[(Point, f64)]) -> Option<Locus> {
    let mut sum_w = 0.0f64;
    let mut cx = 0.0f64;
    let mut cy = 0.0f64;
    for &(p, w) in weighted_points {
        if w.is_finite() && w > 0. {
            sum_w += w;
            cx += p[0] * w;
            cy += p[1] * w;
        }
    }
    if sum_w <= 0. {
        return None;
    }
    let center = [cx / sum_w, cy / sum_w];
    let mut var = 0.0f64;
    for &(p, w) in weighted_points {
        if w.is_finite() && w > 0. {
            var += w * ((p[0] - center[0]).powi(2) + (p[1] - center[1]).powi(2));
        }
    }
    let rms = (var / sum_w).sqrt();
    Some(if rms > 1e-6 {
        Locus::within(center, rms)
    } else {
        Locus::exact(center)
    })
}
