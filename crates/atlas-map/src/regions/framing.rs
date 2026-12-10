//! Cartographic framing for refined child maps: eliminates interior holes, includes
//! coastal ocean generously, and frames beyond raw feature outlines via either clean
//! rectangular atlas sheets or nearby natural feature breaks rather than hard coastline
//! cuts or uniform ring buffers.
use super::geometry::{parts, polygon, rectangle};
use crate::spatial::{Overlay, Predicate, SpatialKernel, SpatialResult};
use crate::{Bounds, Geometry};

/// Pad share (fraction of subject diagonal span) around a rectangular atlas sheet.
const SHEET_PAD_SHARE: f64 = 0.16;
/// Outer ceiling share (fraction of subject diagonal span) for feature-broken natural framing.
const NATURAL_CEILING_SHARE: f64 = 0.24;
/// Maximum distance (fraction of subject span) from a subject to pull in adjacent ocean.
const OCEAN_REACH_SHARE: f64 = 0.14;
/// Maximum distance (fraction of subject span) from a subject to step out to a land break feature.
const BREAK_REACH_SHARE: f64 = 0.06;
/// Maximum total extra land area (multiple of subject area) added by neighboring land breaks.
const MAX_EXTRA_LAND_RATIO: f64 = 1.15;
/// Maximum single land break addition (multiple of subject area) when taken whole.
const MAX_WHOLE_BREAK_RATIO: f64 = 0.65;
/// Maximum single clipped land break addition (multiple of subject area).
const MAX_CLIPPED_BREAK_RATIO: f64 = 0.45;
/// Minimum new area ratio for a framing expansion to count as distinct from the raw subject.
const MIN_EXPANSION_RATIO: f64 = 0.04;

/// Strip every interior ring (hole) from a polygonal geometry.
pub fn fill_holes(shape: &Geometry) -> Geometry {
    match shape {
        Geometry::Polygon { coordinates } => match coordinates.first() {
            Some(exterior) => Geometry::Polygon {
                coordinates: vec![exterior.clone()],
            },
            None => shape.clone(),
        },
        Geometry::MultiPolygon { coordinates } => Geometry::MultiPolygon {
            coordinates: coordinates
                .iter()
                .filter_map(|poly| poly.first().map(|ext| vec![ext.clone()]))
                .collect(),
        },
        Geometry::GeometryCollection { geometries } => Geometry::GeometryCollection {
            geometries: geometries.iter().map(fill_holes).collect(),
        },
        other => other.clone(),
    }
}

/// Remove every interior hole and merge any parts now enclosed by an outer shell.
pub fn without_holes(shape: &Geometry, kernel: &dyn SpatialKernel) -> SpatialResult<Geometry> {
    let filled = fill_holes(shape);
    let pieces = parts(&filled);
    if pieces.len() <= 1 {
        return Ok(filled);
    }
    Ok(kernel
        .union_all(&pieces)?
        .map(|g| fill_holes(&g))
        .unwrap_or(filled))
}

/// Rectangular atlas sheet padded around `subject` by `pad_share` of its diagonal span,
/// clipped to `parent` and guaranteed free of interior holes.
pub fn sheet_frame(
    subject: &Geometry,
    parent: &Geometry,
    kernel: &dyn SpatialKernel,
    pad_share: f64,
) -> SpatialResult<Option<Geometry>> {
    let Bounds(w, s, e, n) = kernel.bounds(subject)?;
    let area = kernel.area(subject)?;
    let span = (e - w).hypot(n - s).max(area.sqrt());
    if span <= 0. {
        return Ok(None);
    }
    let pad = span * pad_share.max(0.);
    let rect = rectangle(Bounds(w - pad, s - pad, e + pad, n + pad));
    let Some(clipped) = kernel
        .overlay(&rect, parent, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    Ok(Some(without_holes(&clipped, kernel)?))
}

/// Feature-broken natural frame around `subject`: includes adjacent coastal ocean up to a
/// framing ceiling, steps outward to nearby land feature breaks (neighboring natural
/// regions, valleys, landforms, lakes) without turning into a uniform parallel ring
/// buffer, and fills every interior hole or enclosed pocket.
pub fn natural_frame(
    subject: &Geometry,
    parent: &Geometry,
    ocean: Option<&Geometry>,
    breaks: &[Geometry],
    kernel: &dyn SpatialKernel,
) -> SpatialResult<Option<Geometry>> {
    let clean = without_holes(subject, kernel)?;
    let subject_area = kernel.area(&clean)?;
    if subject_area <= 0. {
        return Ok(None);
    }
    let Bounds(w, s, e, n) = kernel.bounds(&clean)?;
    let span = (e - w).hypot(n - s).max(subject_area.sqrt());
    let pad = span * NATURAL_CEILING_SHARE;
    let ceiling_rect = rectangle(Bounds(w - pad, s - pad, e + pad, n + pad));
    let Some(ceiling) = kernel
        .overlay(&ceiling_rect, parent, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };

    let mut pieces = vec![clean.clone()];

    // 1. Include adjacent ocean generously inside the ceiling so coastal regions never end
    //    on knife-edge shorelines.
    if let Some(ocean_geom) = ocean {
        let ocean_reach = span * OCEAN_REACH_SHARE;
        if let Some(local_ocean) = kernel
            .overlay(ocean_geom, &ceiling, Overlay::Intersection)?
            .and_then(polygon)
        {
            for water_part in parts(&local_ocean) {
                if kernel.distance(&clean, &water_part)? <= ocean_reach {
                    pieces.push(water_part);
                }
            }
        }
    }

    // 2. Step out to bordering natural feature breaks inside the ceiling without exploding
    //    into continent-spanning neighbors.
    collect_land_breaks(
        &clean,
        subject_area,
        span,
        &ceiling,
        breaks,
        kernel,
        &mut pieces,
    )?;

    if pieces.len() == 1 {
        return Ok(None);
    }
    let Some(merged) = kernel.union_all(&pieces)?.and_then(polygon) else {
        return Ok(None);
    };
    let Some(clipped) = kernel
        .overlay(&merged, parent, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    let hole_free = without_holes(&clipped, kernel)?;
    let anchor = kernel.interior_position(&clean)?;
    let anchor_pt = Geometry::Point {
        coordinates: anchor,
    };
    let kept = parts(&hole_free)
        .into_iter()
        .find(|p| {
            kernel
                .relation(p, &anchor_pt, Predicate::Covers)
                .unwrap_or(false)
        })
        .unwrap_or(hole_free);
    if kernel.area(&kept)? < subject_area * (1.0 + MIN_EXPANSION_RATIO) {
        return Ok(None);
    }
    Ok(Some(kept))
}

#[expect(
    clippy::too_many_arguments,
    reason = "Collects bordering natural feature breaks within the framing ceiling under the extra-land budget"
)]
fn collect_land_breaks(
    clean: &Geometry,
    subject_area: f64,
    span: f64,
    ceiling: &Geometry,
    breaks: &[Geometry],
    kernel: &dyn SpatialKernel,
    pieces: &mut Vec<Geometry>,
) -> SpatialResult<()> {
    let break_reach = span * BREAK_REACH_SHARE;
    let max_extra = subject_area * MAX_EXTRA_LAND_RATIO;
    let mut candidates: Vec<(bool, f64, Geometry)> = Vec::new();
    for brk in breaks {
        if kernel.distance(clean, brk)? > break_reach {
            continue;
        }
        let Some(clipped) = kernel
            .overlay(brk, ceiling, Overlay::Intersection)?
            .and_then(polygon)
        else {
            continue;
        };
        let clipped_area = kernel.area(&clipped)?;
        if clipped_area <= 0. {
            continue;
        }
        let extra = match kernel.overlay(&clipped, clean, Overlay::Difference)? {
            Some(diff) => kernel.area(&diff)?,
            None => 0.0,
        };
        if extra < subject_area * 0.02 {
            continue;
        }
        let fits_whole = kernel.area(brk)? <= clipped_area * 1.15;
        let limit = if fits_whole {
            subject_area * MAX_WHOLE_BREAK_RATIO
        } else {
            subject_area * MAX_CLIPPED_BREAK_RATIO
        };
        if extra <= limit {
            candidates.push((fits_whole, extra, clipped));
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    let mut added_land = 0.0;
    for (_, extra, geom) in candidates {
        if added_land + extra <= max_extra {
            pieces.push(geom);
            added_land += extra;
        }
    }
    Ok(())
}

/// One framed candidate generated for a selected subject polygon.
pub struct FramedShape {
    pub suffix: Option<&'static str>,
    pub geometry: Geometry,
    /// Small ordering bonus (negative = preferred) reflecting how well this frame suits the subject.
    pub preference_bias: f64,
}

/// Produce cartographically framed extents for a connected subject polygon.
///
/// - When the user drew explicit dividing `has_cuts`, respect the cut boundary and only
///   guarantee no interior holes.
/// - Otherwise produce both a clean rectangular atlas sheet and (when adjacent ocean or
///   land feature breaks exist) a feature-broken natural frame, ranking sheet first for
///   islands, coastal/concave subjects, and bare inputs, and natural first for inland
///   regions bordered by real natural breaks.
#[expect(
    clippy::too_many_arguments,
    reason = "Framing inspects the subject, parent extent, parent area, ocean, land breaks, cut state, landmass flag, and spatial kernel"
)]
pub fn framed_candidates(
    subject: &Geometry,
    parent: &Geometry,
    parent_area: f64,
    ocean: Option<&Geometry>,
    breaks: &[Geometry],
    has_cuts: bool,
    is_landmass: bool,
    kernel: &dyn SpatialKernel,
) -> SpatialResult<Vec<FramedShape>> {
    let clean = without_holes(subject, kernel)?;
    if has_cuts {
        return Ok(vec![FramedShape {
            suffix: None,
            geometry: clean,
            preference_bias: 0.0,
        }]);
    }

    let subject_area = kernel.area(&clean)?;
    let Bounds(w, s, e, n) = kernel.bounds(&clean)?;
    let rect_area = ((e - w) * (n - s)).max(subject_area).max(1.0);
    let rect_fill = (subject_area / rect_area).clamp(0.0, 1.0);
    let span = (e - w).hypot(n - s).max(subject_area.sqrt());

    let near_ocean = match ocean {
        Some(o) => kernel.distance(&clean, o)? <= span * 0.06,
        None => false,
    };

    let sheet = sheet_frame(&clean, parent, kernel, SHEET_PAD_SHARE)?
        .filter(|g| kernel.area(g).unwrap_or(parent_area) < parent_area * 0.98);
    let natural = natural_frame(&clean, parent, ocean, breaks, kernel)?
        .filter(|g| kernel.area(g).unwrap_or(parent_area) < parent_area * 0.98);

    // Coastal, island, or deeply concave shapes read best on a rectangular atlas sheet that
    // brings in surrounding sea and bays; inland regions with neighboring feature breaks
    // default to their feature-broken natural frame with the rectangular sheet as option #2.
    let prefer_sheet =
        is_landmass || (near_ocean && rect_fill < 0.72) || rect_fill < 0.55 || natural.is_none();

    let mut out = Vec::new();
    match (natural, sheet) {
        (Some(nat), Some(sh)) => {
            if prefer_sheet {
                out.push(FramedShape {
                    suffix: None,
                    geometry: sh,
                    preference_bias: -0.15,
                });
                out.push(FramedShape {
                    suffix: Some("natural"),
                    geometry: nat,
                    preference_bias: 0.05,
                });
            } else {
                out.push(FramedShape {
                    suffix: None,
                    geometry: nat,
                    preference_bias: -0.15,
                });
                out.push(FramedShape {
                    suffix: Some("sheet"),
                    geometry: sh,
                    preference_bias: 0.05,
                });
            }
        }
        (Some(nat), None) => out.push(FramedShape {
            suffix: None,
            geometry: nat,
            preference_bias: -0.10,
        }),
        (None, Some(sh)) => out.push(FramedShape {
            suffix: None,
            geometry: sh,
            preference_bias: -0.10,
        }),
        (None, None) => out.push(FramedShape {
            suffix: None,
            geometry: clean,
            preference_bias: 0.0,
        }),
    }
    Ok(out)
}
