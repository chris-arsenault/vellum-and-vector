use super::{districts, framing, geometry, RegionContext};
use crate::spatial::{Predicate, SpatialResult};
use crate::{Geometry, RegionCandidate};
use std::collections::BTreeSet;

const DISTRICT_PREFERENCE_PENALTY: f64 = 0.2;
const SPARSE_FOOTPRINT_PENALTY: f64 = 0.75;
pub struct Source {
    pub name: String,
    pub shape: Geometry,
    pub district: bool,
    pub landmass: bool,
}
pub fn candidates(
    context: &RegionContext<'_>,
    sources: Vec<Source>,
) -> SpatialResult<Vec<RegionCandidate>> {
    let mut unique = BTreeSet::new();
    let mut result = Vec::new();
    let space = context
        .input
        .map
        .spaces
        .iter()
        .find(|space| space.id == context.query.space_id)
        .unwrap();
    let ocean = context
        .input
        .ocean
        .as_ref()
        .filter(|g| !is_empty_collection(g));
    let breaks: Vec<Geometry> = context
        .input
        .breaks
        .iter()
        .map(geometry::as_geometry)
        .collect();
    let has_cuts = !context.query.cuts.is_empty();
    for source in sources {
        let Some(available) = context.available(&source.shape)? else {
            continue;
        };
        for piece in context.split(&available)? {
            for shape in geometry::connected(space, &piece, context.query.position, context.kernel)?
            {
                let area = context.kernel.area(&shape)?;
                if area >= context.parent_area
                    || 2.0 * area / context.kernel.length(&shape)?
                        < context.input.map.region_scale.minimum_width
                {
                    continue;
                }
                if let Some(position) = context.query.position {
                    if !context.kernel.relation(
                        &shape,
                        &geometry::point(position),
                        Predicate::Covers,
                    )? {
                        continue;
                    }
                }
                let (frame_parent, frame_ocean, frame_breaks) = unwrapped_context(
                    space,
                    &shape,
                    &context.parent,
                    ocean,
                    &breaks,
                    context.kernel,
                )?;
                let framed_list = framing::framed_candidates(
                    &shape,
                    &frame_parent,
                    context.parent_area,
                    frame_ocean.as_ref(),
                    &frame_breaks,
                    has_cuts,
                    source.landmass,
                    context.kernel,
                )?;
                for framed in framed_list {
                    push_framed_candidate(
                        context,
                        space,
                        &source,
                        framed,
                        &mut unique,
                        &mut result,
                    )?;
                }
            }
        }
    }
    result.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(result.into_iter().map(|(_, candidate)| candidate).collect())
}

fn push_framed_candidate(
    context: &RegionContext<'_>,
    space: &crate::MapSpace,
    source: &Source,
    framed: framing::FramedShape,
    unique: &mut BTreeSet<String>,
    result: &mut Vec<(f64, RegionCandidate)>,
) -> SpatialResult<()> {
    let framed_area = context.kernel.area(&framed.geometry)?;
    if framed_area >= context.parent_area
        || 2.0 * framed_area / context.kernel.length(&framed.geometry)?
            < context.input.map.region_scale.minimum_width
    {
        return Ok(());
    }
    let canonical = geometry::canonical(space, &framed.geometry, context.kernel)?;
    let key = serde_json::to_string(&canonical).map_err(|error| error.to_string())?;
    if !unique.insert(key) {
        return Ok(());
    }
    let bounds = context.kernel.bounds(&framed.geometry)?;
    let frame_area = (bounds.2 - bounds.0) * (bounds.3 - bounds.1);
    let score = (frame_area / context.target_area).ln().abs()
        + (frame_area / framed_area).max(1.0).ln() * SPARSE_FOOTPRINT_PENALTY
        + if source.district {
            DISTRICT_PREFERENCE_PENALTY
        } else {
            0.0
        }
        + framed.preference_bias;
    let name = match framed.suffix {
        Some(tag) => format!("{} · {tag}", source.name),
        None => source.name.clone(),
    };
    result.push((
        score,
        RegionCandidate {
            name,
            geometry: geometry::as_region(canonical)?,
        },
    ));
    Ok(())
}

fn is_empty_collection(g: &Geometry) -> bool {
    matches!(g, Geometry::GeometryCollection { geometries } if geometries.is_empty())
}

fn unwrapped_context(
    space: &crate::MapSpace,
    subject: &Geometry,
    parent: &Geometry,
    ocean: Option<&Geometry>,
    breaks: &[Geometry],
    kernel: &dyn crate::spatial::SpatialKernel,
) -> SpatialResult<(Geometry, Option<Geometry>, Vec<Geometry>)> {
    let Some(width) = space.periodic_width else {
        return Ok((parent.clone(), ocean.cloned(), breaks.to_vec()));
    };
    let sb = kernel.bounds(subject)?;
    let mut shifts = vec![0.0];
    if sb.0 < space.bounds.0 {
        shifts.push(-width);
    }
    if sb.2 > space.bounds.2 {
        shifts.push(width);
    }
    if shifts.len() == 1 {
        return Ok((parent.clone(), ocean.cloned(), breaks.to_vec()));
    }
    let tile = |g: &Geometry| -> SpatialResult<Geometry> {
        let copies: Vec<_> = shifts
            .iter()
            .map(|&dx| geometry::translate(g, dx))
            .collect();
        Ok(kernel.union_all(&copies)?.unwrap_or_else(|| g.clone()))
    };
    let parent_tiled = tile(parent)?;
    let ocean_tiled = ocean.map(tile).transpose()?;
    let mut breaks_tiled = Vec::with_capacity(breaks.len() * shifts.len());
    for b in breaks {
        for &dx in &shifts {
            breaks_tiled.push(geometry::translate(b, dx));
        }
    }
    Ok((parent_tiled, ocean_tiled, breaks_tiled))
}
pub fn with_districts(
    context: &RegionContext<'_>,
    mut sources: Vec<Source>,
) -> SpatialResult<Vec<Source>> {
    let space = context
        .input
        .map
        .spaces
        .iter()
        .find(|space| space.id == context.query.space_id)
        .unwrap();
    let position = context.query.position.ok_or("Choose a location")?;
    let mut additions = Vec::new();
    for source in &sources {
        for shape in geometry::connected(space, &source.shape, Some(position), context.kernel)? {
            if !context
                .kernel
                .relation(&shape, &geometry::point(position), Predicate::Covers)?
            {
                continue;
            }
            let bounds = context.kernel.bounds(&shape)?;
            let centre = (bounds.0 + bounds.2) / 2.0;
            let anchors: Vec<_> = context
                .input
                .anchors
                .iter()
                .map(|p| {
                    let [x, y, z] = p.coordinates();
                    let x = space
                        .periodic_width
                        .map_or(x, |width| x + ((centre - x) / width).round() * width);
                    crate::Position::XYZ([x, y, z])
                })
                .collect();
            for footprint in
                districts::districts(&shape, context.target_area, &anchors, context.kernel)?
            {
                let [x, y, _] = context.kernel.interior_position(&footprint)?.coordinates();
                let x = (x - bounds.0) / (bounds.2 - bounds.0);
                let y = (y - bounds.1) / (bounds.3 - bounds.1);
                let horizontal = if x < 1.0 / 3.0 {
                    "west"
                } else if x > 2.0 / 3.0 {
                    "east"
                } else {
                    ""
                };
                let vertical = if y < 1.0 / 3.0 {
                    "south"
                } else if y > 2.0 / 3.0 {
                    "north"
                } else {
                    ""
                };
                let direction = format!("{vertical}{horizontal}");
                additions.push(Source {
                    name: format!(
                        "{} · {}",
                        source.name,
                        if direction.is_empty() {
                            "central"
                        } else {
                            &direction
                        }
                    ),
                    shape: geometry::canonical(space, &footprint, context.kernel)?,
                    district: true,
                    landmass: source.landmass,
                });
            }
        }
    }
    sources.extend(additions);
    Ok(sources)
}
