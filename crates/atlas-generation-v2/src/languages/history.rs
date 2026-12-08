//! Prehistoric language expansions via `forming::form` (`Extent::Budget`) and relict
//! pocket absorption (`< SPEECH_KM2`).
use super::*;

/// Homeland-widths of easy ground an expansion carries its speech over.
pub(super) const EXPANSION_REACH: f64 = 1.5;
/// Terrain contrast exponent for expanding peoples: rough ground and sea slow an
/// expansion far more steeply than the first spread (`pace.powf(EXPANSION_CONTRAST)`).
pub(super) const EXPANSION_CONTRAST: f64 = 2.5;
const EXPANSION_YEARS: [f64; 2] = [6_500., 2_500.];
/// Minimum surviving area (km²) for a relict speech pocket or branch.
pub(super) const SPEECH_KM2: f64 = 15_000.;

/// Run `c.expansions` expansions oldest-first over `extents`, recording `Overrun` and
/// `kept` fractions directly from exact polygon areas.
pub(super) fn expand(
    env: &LangEnv<'_>,
    extents: &mut Vec<FamilyExtent>,
    families: &mut [Family],
    c: &LanguageControls,
    share: f64,
) -> Result<(), String> {
    let n = families.len();
    let count = (c.expansions as usize).min(n.saturating_sub(1));
    if count == 0 {
        return Ok(());
    }
    let reach = EXPANSION_REACH * share.sqrt();
    let first_area = family_areas(extents, n);
    let draw = Chance::for_seed(env.inputs.seed, "language expansions");
    for k in 0..count {
        let mut weights = vec![0.; n];
        for (f, w) in weights.iter_mut().enumerate() {
            if families[f].expansion.is_some() {
                continue;
            }
            if let Some(ext) = extents.iter().find(|e| e.family as usize == f) {
                *w = ext.area_km2;
            }
        }
        let Some(f) = ranked(&weights, draw.nth(-(k as i32) - 1))
            .into_iter()
            .find(|&f| weights[f] > 0.)
        else {
            break;
        };
        apply_expansion(env, extents, families, f, k, count, reach, draw)?;
    }
    let now_area = family_areas(extents, n);
    for (f, fam) in families.iter_mut().enumerate() {
        fam.kept = (now_area[f] / first_area[f].max(1e-6)).min(1.);
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn overrun(
    env: &LangEnv<'_>,
    extents: &mut Vec<FamilyExtent>,
    families: &mut [Family],
    chosen: &[usize],
    reach: f64,
) -> Result<(), String> {
    let n = families.len();
    let first_area = family_areas(extents, n);
    let draw = Chance::for_seed(env.inputs.seed, "language expansions");
    for (k, &f) in chosen.iter().enumerate() {
        apply_expansion(env, extents, families, f, k, chosen.len(), reach, draw)?;
    }
    let now_area = family_areas(extents, n);
    for (f, fam) in families.iter_mut().enumerate() {
        fam.kept = (now_area[f] / first_area[f].max(1e-6)).min(1.);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_expansion(
    env: &LangEnv<'_>,
    extents: &mut Vec<FamilyExtent>,
    families: &mut [Family],
    f: usize,
    k: usize,
    count: usize,
    reach: f64,
    draw: Chance,
) -> Result<(), String> {
    let Some(wave) = expansion_wave(env, extents, f, k, reach)? else {
        return Ok(());
    };
    let kernel = env.inputs.kernel;
    let before = family_areas(extents, families.len());
    let mut taken = vec![0.; families.len()];
    let mut gained = vec![wave.clone()];

    let mut next = Vec::with_capacity(extents.len());
    for ext in extents.drain(..) {
        if ext.family as usize == f {
            gained.push(ext.geometry);
            continue;
        }
        let hit = kernel
            .overlay(&ext.geometry, &wave, Overlay::Intersection)?
            .and_then(polygonal_only);
        if hit.is_none() {
            next.push(ext);
            continue;
        }
        let kept_geom = kernel
            .overlay(&ext.geometry, &wave, Overlay::Difference)?
            .and_then(polygonal_only);
        let survived = match kept_geom {
            Some(g) => keep_or_absorb_touching(kernel, g, &wave, env.mesh_m * 2.5)?,
            None => None,
        };
        let survived_km2 = match &survived {
            Some(g) => kernel.area(g)? / 1e6,
            None => 0.,
        };
        let lost = (ext.area_km2 - survived_km2).max(0.);
        if lost > 0. {
            taken[ext.family as usize] += lost;
            if let Some(absorbed) = match &survived {
                Some(s) => kernel
                    .overlay(&ext.geometry, s, Overlay::Difference)?
                    .and_then(polygonal_only),
                None => Some(ext.geometry),
            } {
                gained.push(absorbed);
            }
        }
        if let Some(g) = survived {
            next.push(FamilyExtent {
                family: ext.family,
                geometry: g,
                area_km2: survived_km2,
            });
        }
    }
    if let Some(merged) = union_polygonal(kernel, &gained)? {
        let area_km2 = kernel.area(&merged)? / 1e6;
        next.push(FamilyExtent {
            family: f as u16,
            geometry: merged,
            area_km2,
        });
    }
    *extents = next;
    record_expansion(families, f, k, count, reach, &before, &taken, draw);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn record_expansion(
    families: &mut [Family],
    f: usize,
    k: usize,
    count: usize,
    reach: f64,
    before: &[f64],
    taken: &[f64],
    draw: Chance,
) {
    let overran = (0..families.len())
        .filter(|&o| taken[o] > 1.)
        .map(|o| Overrun {
            family: families[o].id,
            share: (taken[o] / before[o].max(1e-6)).min(1.),
        })
        .collect();
    let t = if count > 1 {
        k as f64 / (count - 1) as f64
    } else {
        0.
    };
    let years = EXPANSION_YEARS[0] + t * (EXPANSION_YEARS[1] - EXPANSION_YEARS[0]);
    families[f].expansion = Some(Expansion {
        order: k as u32 + 1,
        years_ago: (years * draw.between([k as f64, 3.], [0.92, 1.08])).round(),
        reach_m: reach,
        overran,
    });
}

fn expansion_wave(
    env: &LangEnv<'_>,
    extents: &[FamilyExtent],
    f: usize,
    k: usize,
    reach: f64,
) -> Result<Option<Geometry>, String> {
    let Some(ext) = extents.iter().find(|e| e.family as usize == f) else {
        return Ok(None);
    };
    let max_pace = ALONG_RIVERS.powf(EXPANSION_CONTRAST);
    let scaled_reach = reach * max_pace;
    let seeds = expansion_seeds(env, ext, scaled_reach)?;
    if seeds.is_empty() {
        return Ok(None);
    }
    let ground = FormGround {
        area: env.inputs.outline,
        parts: &[],
    };
    let style = Style {
        purpose: "language expansion",
        seed: env.inputs.seed ^ ((k as u64 + 1) * 0x517c_c1b7_2722_0a95),
        mesh_m: env.mesh_m,
        detail: env.inputs.detail,
        sample: &|p| {
            let s = (env.inputs.sample)(p)?;
            Ok((s, env.near_river(p)))
        },
        favour: &|&(s, r)| {
            let p = raw_pace(&s, r).powf(EXPANSION_CONTRAST);
            (p / max_pace).clamp(0.002, 1.0)
        },
        toll: &|_, _| 0.,
        drag: None,
        seeds,
        scattered: None,
        extent: Extent::Budget,
        pace: env.pace_swell(),
        warp: env.warp_swell(),
    };
    let places = forming::form(env.inputs.kernel, &ground, &style)?;
    let geoms: Vec<Geometry> = places.into_iter().map(|p| p.geometry).collect();
    let Some(raw) = union_polygonal(env.inputs.kernel, &geoms)? else {
        return Ok(None);
    };
    Ok(env
        .inputs
        .kernel
        .overlay(&raw, &env.land_union, Overlay::Intersection)?
        .and_then(polygonal_only))
}

fn expansion_seeds(
    env: &LangEnv<'_>,
    ext: &FamilyExtent,
    scaled_reach: f64,
) -> Result<Vec<Seed>, String> {
    let mut seeds = vec![];
    for (ci, part) in poly_parts(&ext.geometry).into_iter().enumerate() {
        let pt = xy(env.inputs.kernel.interior_position(&part)?);
        seeds.push(Seed {
            at: pt,
            cause: Some(
                env.inputs
                    .lineage
                    .own("lang-exp", &format!("{}-{ci}", ext.family)),
            ),
            km2: f64::INFINITY,
            reach_m: scaled_reach,
        });
        if let Some(boundary) = env.inputs.kernel.boundary(&part)? {
            for path in crate::spatial::trace_paths(&boundary) {
                let step = (path.len() / 6).max(1);
                for (si, pos) in path.iter().step_by(step).take(6).enumerate() {
                    seeds.push(Seed {
                        at: xy(*pos),
                        cause: Some(
                            env.inputs
                                .lineage
                                .own("lang-exp-edge", &format!("{}-{ci}-{si}", ext.family)),
                        ),
                        km2: f64::INFINITY,
                        reach_m: scaled_reach,
                    });
                }
            }
        }
    }
    Ok(seeds)
}

fn keep_or_absorb_touching(
    k: &dyn SpatialKernel,
    geom: Geometry,
    wave: &Geometry,
    near_m: f64,
) -> Result<Option<Geometry>, String> {
    let mut kept = vec![];
    for p in poly_parts(&geom) {
        let km2 = k.area(&p)? / 1e6;
        if km2 >= SPEECH_KM2 || k.distance(&p, wave)? > near_m {
            kept.push(p);
        }
    }
    union_polygonal(k, &kept)
}

fn family_areas(extents: &[FamilyExtent], n: usize) -> Vec<f64> {
    let mut out = vec![0.; n];
    for e in extents {
        if let Some(slot) = out.get_mut(e.family as usize) {
            *slot += e.area_km2;
        }
    }
    out
}
