//! Dialect branches formed per connected surviving polygon component of each language
//! family, with explicit [`BranchCause`] and deterministic 1-step [`VoiceDrift`].
use super::*;

/// The share of a family's area one dialect branch spans.
pub(super) const SHARE: f64 = 0.3;
const REFUGE_GOING: f64 = 0.6;

/// Partition each family's surviving connected polygon components into dialect branches.
pub(super) fn part(
    env: &LangEnv<'_>,
    current: &[FamilyExtent],
    oldest: &[FamilyExtent],
    families: &[Family],
    per_branch_m2: f64,
) -> Result<(Vec<Branch>, Vec<BranchExtent>), String> {
    let k = env.inputs.kernel;
    let old_geoms: Vec<Geometry> = oldest.iter().map(|e| e.geometry.clone()).collect();
    let old_index = (!old_geoms.is_empty())
        .then(|| k.index(&old_geoms))
        .transpose()?;
    let per_branch_km2 = (per_branch_m2 / 1e6).max(history::SPEECH_KM2);
    let mut branches = vec![];
    let mut extents = vec![];

    for ext in current {
        let f = ext.family as usize;
        let fam = &families[f];
        let components = poly_parts(&ext.geometry);
        let home_comp = find_home_component(k, &components, fam.homeland)?;
        let start = branches.len();
        let mut major = vec![];
        let mut islets = vec![];
        for (ci, comp) in components.into_iter().enumerate() {
            let km2 = k.area(&comp)? / 1e6;
            if km2 >= history::SPEECH_KM2 || home_comp == Some(ci) {
                major.push((ci, comp));
            } else if km2 > 0. {
                islets.push(comp);
            }
        }
        if major.is_empty() && !islets.is_empty() {
            major.push((0, islets.remove(0)));
        }
        for (ci, comp) in major {
            let is_home_comp = home_comp == Some(ci);
            part_component(
                env,
                fam,
                f as u16,
                &comp,
                is_home_comp,
                old_index.as_deref(),
                oldest,
                families,
                per_branch_km2,
                &mut branches,
                &mut extents,
            )?;
        }
        attach_islets(k, env, &islets, &branches[start..], &mut extents[start..])?;
    }
    Ok((branches, extents))
}

fn attach_islets(
    k: &dyn SpatialKernel,
    env: &LangEnv<'_>,
    islets: &[Geometry],
    branches: &[Branch],
    extents: &mut [BranchExtent],
) -> Result<(), String> {
    if islets.is_empty() || branches.is_empty() {
        return Ok(());
    }
    let mut grouped: BTreeMap<usize, Vec<Geometry>> = BTreeMap::new();
    for islet in islets {
        let pt = xy(k.interior_position(islet)?);
        let nearest = (0..branches.len())
            .min_by(|&a, &b| {
                env.dist(pt, branches[a].centre)
                    .total_cmp(&env.dist(pt, branches[b].centre))
            })
            .unwrap_or(0);
        grouped.entry(nearest).or_default().push(islet.clone());
    }
    for (bi, mut gs) in grouped {
        gs.push(extents[bi].geometry.clone());
        if let Some(u) = union_polygonal(k, &gs)? {
            extents[bi].area_km2 = k.area(&u)? / 1e6;
            extents[bi].geometry = u;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn part_component(
    env: &LangEnv<'_>,
    fam: &Family,
    family_idx: u16,
    comp: &Geometry,
    is_home_comp: bool,
    old_index: Option<&dyn SpatialIndex>,
    oldest: &[FamilyExtent],
    families: &[Family],
    per_branch_km2: f64,
    branches: &mut Vec<Branch>,
    extents: &mut Vec<BranchExtent>,
) -> Result<(), String> {
    let k = env.inputs.kernel;
    let area_km2 = k.area(comp)? / 1e6;
    if area_km2 <= 0. {
        return Ok(());
    }
    let wanted = ((area_km2 / per_branch_km2).round() as usize).max(1);
    let seeds = component_seeds(env, fam, comp, is_home_comp, wanted)?;
    let places = if seeds.len() <= 1 {
        vec![(seeds[0].at, comp.clone(), area_km2)]
    } else {
        partition_component(env, comp, &seeds, family_idx)?
    };
    for (bi, (centre, geom, km2)) in places.into_iter().enumerate() {
        let is_core = is_home_comp && bi == 0;
        let cause = classify_cause(
            env,
            fam,
            family_idx,
            centre,
            &geom,
            is_core,
            is_home_comp,
            old_index,
            oldest,
            families,
        )?;
        let id = env.inputs.lineage.own(
            "language branch",
            &format!("{}:{:.0}:{:.0}", fam.id, centre[0], centre[1]),
        );
        let voice = fam.voice.drifted(id, &cause);
        let branch_idx = branches.len() as u16;
        branches.push(Branch {
            id,
            family: family_idx,
            centre,
            voice,
            cause,
        });
        extents.push(BranchExtent {
            branch: branch_idx,
            geometry: geom,
            area_km2: km2,
        });
    }
    Ok(())
}

fn find_home_component(
    k: &dyn SpatialKernel,
    components: &[Geometry],
    homeland: Point,
) -> Result<Option<usize>, String> {
    let pt = Geometry::Point {
        coordinates: Position::XY(homeland),
    };
    for (i, c) in components.iter().enumerate() {
        if k.distance(c, &pt)? <= 1. {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

fn component_seeds(
    env: &LangEnv<'_>,
    fam: &Family,
    comp: &Geometry,
    is_home_comp: bool,
    wanted: usize,
) -> Result<Vec<Seed>, String> {
    let k = env.inputs.kernel;
    let first = if is_home_comp {
        fam.homeland
    } else {
        xy(k.interior_position(comp)?)
    };
    let mut pts = vec![first];
    if wanted > 1 {
        let candidates = interior_samples(k, comp, env.mesh_m)?;
        while pts.len() < wanted {
            let far = candidates
                .iter()
                .copied()
                .max_by(|&a, &b| min_dist(env, a, &pts).total_cmp(&min_dist(env, b, &pts)));
            let Some(p) = far.filter(|&p| min_dist(env, p, &pts) > env.mesh_m) else {
                break;
            };
            pts.push(p);
        }
    }
    Ok(pts
        .into_iter()
        .enumerate()
        .map(|(i, at)| Seed {
            at,
            cause: Some(
                env.inputs
                    .lineage
                    .own("lang-br-seed", &format!("{}:{i}:{:.0}", fam.id, at[0])),
            ),
            km2: f64::INFINITY,
            reach_m: f64::INFINITY,
        })
        .collect())
}

fn interior_samples(
    k: &dyn SpatialKernel,
    comp: &Geometry,
    mesh_m: f64,
) -> Result<Vec<Point>, String> {
    let b = k.bounds(comp)?;
    let step = ((b.2 - b.0).max(b.3 - b.1) / 10.).max(mesh_m);
    let mask = k.prepare_area(comp)?;
    let mut out = vec![];
    let mut y = b.1 + step * 0.5;
    while y < b.3 {
        let mut x = b.0 + step * 0.5;
        while x < b.2 {
            let pt = Geometry::Point {
                coordinates: Position::XY([x, y]),
            };
            if mask.covers(&pt)? {
                out.push([x, y]);
            }
            x += step;
        }
        y += step;
    }
    Ok(out)
}

fn min_dist(env: &LangEnv<'_>, p: Point, pts: &[Point]) -> f64 {
    pts.iter()
        .map(|&q| env.dist(p, q))
        .fold(f64::INFINITY, f64::min)
}

fn partition_component(
    env: &LangEnv<'_>,
    comp: &Geometry,
    seeds: &[Seed],
    family_idx: u16,
) -> Result<Vec<(Point, Geometry, f64)>, String> {
    let ground = FormGround {
        area: comp,
        parts: &[],
    };
    let style = Style {
        purpose: "language branches",
        seed: env.inputs.seed ^ ((family_idx as u64 + 1) * 0x9e37_79b9),
        mesh_m: env.mesh_m,
        detail: env.inputs.detail,
        sample: &|p| {
            let s = (env.inputs.sample)(p)?;
            Ok((s, env.near_river(p)))
        },
        favour: &|&(s, r)| (raw_pace(&s, r) / ALONG_RIVERS).clamp(0.02, 1.0),
        toll: &|_, _| 0.,
        drag: None,
        seeds: seeds.to_vec(),
        scattered: None,
        extent: Extent::Partition {
            least_km2: history::SPEECH_KM2,
        },
        pace: env.pace_swell(),
        warp: env.warp_swell(),
    };
    let places = forming::form(env.inputs.kernel, &ground, &style)?;
    let mut out = Vec::with_capacity(places.len());
    for p in places {
        if let Some(g) = polygonal_only(p.geometry) {
            let km2 = env.inputs.kernel.area(&g)? / 1e6;
            out.push((p.seed, g, km2));
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn classify_cause(
    env: &LangEnv<'_>,
    fam: &Family,
    family_idx: u16,
    centre: Point,
    geom: &Geometry,
    is_core: bool,
    is_home_comp: bool,
    old_index: Option<&dyn SpatialIndex>,
    oldest: &[FamilyExtent],
    families: &[Family],
) -> Result<BranchCause, String> {
    if is_core {
        return Ok(BranchCause::Core);
    }
    let overran = fam.kept < 1. - 1e-6;
    if overran && !is_home_comp {
        let site = (env.inputs.sample)(centre)?;
        return Ok(BranchCause::Relict {
            refuge: classify_refuge(env, geom, &site)?,
        });
    }
    if !is_home_comp && separated_by_sea(env, fam.homeland, centre)? {
        return Ok(BranchCause::AcrossSea);
    }
    if let Some(h) = highest_between(env, fam.homeland, centre)? {
        if h >= HIGH_GROUND_M {
            return Ok(BranchCause::Range {
                height_m: h.round(),
            });
        }
    }
    let over = old_index
        .and_then(|ix| {
            let pos = Position::XY(centre);
            if let Some(i) = ix
                .covering(pos)
                .ok()
                .and_then(|hits| hits.into_iter().next())
            {
                return Some(i);
            }
            ix.distances(
                Bounds(
                    centre[0] - 1.,
                    centre[1] - 1.,
                    centre[0] + 1.,
                    centre[1] + 1.,
                ),
                pos,
            )
            .ok()
            .and_then(|hits| hits.into_iter().find(|&(_, d)| d <= 1.).map(|(i, _)| i))
        })
        .map(|i| oldest[i].family)
        .filter(|&of| of != family_idx)
        .and_then(|of| families.get(of as usize).map(|f| f.id));
    Ok(BranchCause::Frontier { over })
}

fn classify_refuge(env: &LangEnv<'_>, geom: &Geometry, site: &Site) -> Result<Refuge, String> {
    let k = env.inputs.kernel;
    if let Some(buf) = k.buffer(geom, env.mesh_m)? {
        if let Some(outside) = k.overlay(&buf, geom, Overlay::Difference)? {
            let land_touch = k
                .overlay(&outside, &env.land_union, Overlay::Intersection)?
                .map(|g| k.area(&g))
                .transpose()?
                .unwrap_or(0.);
            if land_touch <= 1. {
                return Ok(Refuge::Island);
            }
        }
    }
    let g = Going::of(site);
    let hardest = [
        (g.high, Refuge::Highland),
        (g.dry, Refuge::Desert),
        (g.cold, Refuge::Cold),
    ]
    .into_iter()
    .min_by(|a, b| a.0.total_cmp(&b.0));
    match hardest {
        Some((going, r)) if going < REFUGE_GOING => Ok(r),
        _ => Ok(Refuge::Holdout),
    }
}

fn separated_by_sea(env: &LangEnv<'_>, a: Point, b: Point) -> Result<bool, String> {
    for step in 1..8 {
        let t = step as f64 / 8.;
        let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        if (env.inputs.sample)(p)?.height < 0. {
            return Ok(true);
        }
    }
    Ok(false)
}

fn highest_between(env: &LangEnv<'_>, a: Point, b: Point) -> Result<Option<f64>, String> {
    let mut peak = 0.0_f64;
    for step in 1..8 {
        let t = step as f64 / 8.;
        let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        peak = peak.max((env.inputs.sample)(p)?.height);
    }
    Ok((peak > 0.).then_some(peak))
}
