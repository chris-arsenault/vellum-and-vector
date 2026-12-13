//! Structural refinement operators: **Delineate**, **Articulate**, **Decompose**, **Manifest**,
//! and **Generalize**.
//!
//! Generative **Localize** operations (turning unresolved swaths, distributions, and potentials
//! into competing discrete outcomes with remainder accounting and ground shaping) live in
//! [`super::realize`], while read-only terrain/course evidence measurements live in
//! [`super::probe`].
use super::{
    commitment::Potential,
    roles::{Body, CourseProfile, Influence, Locus, Region, Relation},
};
use crate::{
    forming::{form, level, Contour, Edge, Extent, Ground as FormGround, Seed, Style, Swell},
    spatial::{trace_paths, Point},
};
use atlas_map::{
    regions::{parts, polygon, rectangle},
    spatial::{Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};

// ---------------------------------------------------------------------------
// 1. Delineate
// ---------------------------------------------------------------------------

/// Physical parameters for delineating coherent areas from a multi-evidence scalar field.
#[derive(Clone, Copy, Debug)]
pub struct DelineationSpec {
    /// Core threshold above which ground clearly belongs to the phenomenon.
    pub threshold: f64,
    /// Optional lower persistence threshold (`< threshold`). When set, connected regions above
    /// `hysteresis_low` are retained only if they contain ground above `threshold`, rejecting
    /// isolated sub-threshold puddles while keeping coherent margins and dry interior islands.
    pub hysteresis_low: Option<f64>,
    /// Minimum physical area (`km²`) for a retained connected component.
    pub min_area_km2: f64,
    /// Contour sampling mesh spacing in metres.
    pub mesh_m: f64,
}

/// Delineate coherent connected [`Region`]s from an evidence scalar field over `area`.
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

/// Delineate coherent [`Region`]s directly from a [`Potential`] field with hysteresis persistence
/// and dry-island preservation.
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
    let (center, tangent) = profile.sample_at(station_m);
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
    Ok(trace_paths(&clipped)
        .into_iter()
        .filter(|path| path.len() >= 2)
        .map(|coordinates| Geometry::LineString { coordinates })
        .collect())
}

/// Parameters for articulating an asymmetric terrain-fitted [`Body`] from a coarse [`Locus`].
#[derive(Clone, Copy, Debug)]
pub struct BodyArticulationSpec<'a> {
    pub characteristic_m: f64,
    pub relief_scale_m: f64,
    pub mesh_m: f64,
    pub seed: u64,
    pub purpose: &'a str,
}

/// Articulate a coarse [`Locus`] into an asymmetric, elevation-guided [`Body`] via `forming::form`
/// (never a compass circle).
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
// 3. Decompose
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

/// Resolve constituent candidates inside `frame` under an established parent complex `whole_id`.
///
/// Works identically when `frame` clips only a side arm of the parent complex: surviving members
/// retain [`Relation::PartOf`] pointing to `whole_id` without inventing a duplicate parent complex,
/// and IDs derive deterministically from `(whole_id, quantized_anchor)`.
pub fn decompose_complex<T>(
    whole_id: Id,
    frame: Bounds,
    candidates: Vec<T>,
    anchor_of: impl Fn(&T) -> Point,
    min_separation_m: f64,
) -> Vec<Constituent<T>> {
    let quant = (min_separation_m * 0.25).max(1.);
    let mut kept: Vec<Constituent<T>> = Vec::new();
    for item in candidates {
        let p = anchor_of(&item);
        if p[0] < frame.0 || p[0] > frame.2 || p[1] < frame.1 || p[1] > frame.3 {
            continue;
        }
        if kept
            .iter()
            .any(|k| (k.anchor[0] - p[0]).hypot(k.anchor[1] - p[1]) < min_separation_m)
        {
            continue;
        }
        let qx = (p[0] / quant).round() as i64;
        let qy = (p[1] / quant).round() as i64;
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&qx.to_le_bytes());
        bytes[8..].copy_from_slice(&qy.to_le_bytes());
        let id = Id::v5(whole_id, &bytes);
        kept.push(Constituent {
            id,
            whole_id,
            anchor: p,
            relation: Relation::PartOf { whole: whole_id },
            data: item,
        });
    }
    kept
}

// ---------------------------------------------------------------------------
// 4. Manifest
// ---------------------------------------------------------------------------

/// A downstream feature produced from one or more upstream [`Influence`]s and local opportunity.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifested<O> {
    pub id: Id,
    pub causes: Vec<Id>,
    pub relation: Relation,
    pub outcome: O,
}

/// Evaluate local downstream manifestations from upstream [`Influence`]s (including off-map
/// causes whose capture bounds intersect the child frame).
///
/// For each candidate `(anchor_id, point)`, gathers all `influences` within reach and invokes
/// `evaluate`, wrapping accepted outcomes with an explicit [`Relation::ManifestationOf`].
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

/// Summarize a collection of fine [`Body`] extents into a single coarse [`Region`] envelope.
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

/// Summarize weighted fine occurrences into a coarse [`Locus`] with RMS spread as `uncertainty_m`.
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
