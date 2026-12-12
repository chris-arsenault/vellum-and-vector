//! Scale-invariant generative geological formations built from four orthogonal
//! physical mechanisms rather than a hardcoded catalog of terrain types:
//!
//! 1. **Spatial skeleton** — branching network (jointed trunk + side-draws/spurs),
//!    parallel strike ribbons (`Form::parallels`), retreating scarp arc (`Form::arcs`),
//!    or clustered field (nuclei + satellite monoliths/cones/dolines + strike fins).
//! 2. **Polarity** — positive uplift/residual (`+1`) vs. negative incision/collapse (`-1`).
//! 3. **Cross-sectional profile** — wall steepness, flat-top/flat-floor ratio, horizontal
//!    strata benches, and cross-slope tilt (`Framework::Sculpted`).
//! 4. **Self-similar aspect scaling** — vertical relief derives continuously from
//!    feature half-width and rock competence (`height = width * slope_ratio * scale_law`)
//!    with no scale-band lookup tables or fixed metre caps.
use super::*;
use crate::{
    continents::CoastIndex,
    scale::{ScaleContext, WorldFrame},
    spatial::{at, edge_distance, intersects, mix, Boundary, Point},
    structure::{Corridor, Crust, Lithology, Province, ProvinceLocator, Structure},
};
use atlas_map::{spatial::SpatialKernel, Bounds, Id};
use atlas_materials::{Family, Rock};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SkeletonMode {
    Network,
    Parallels,
    ArcScarp,
    Cluster,
}

/// Parameters controlling a single scale-native geological formation complex.
#[derive(Clone, Copy, Debug)]
struct RockParams {
    mode: SkeletonMode,
    polarity: f64,
    wall: f64,
    flat: f64,
    steps: u8,
    tilt: f64,
}

/// Bedrock and tectonic context sampled from the world-fixed `Lithology` and `Structure`
/// at a candidate formation site (purely geological, never peeking at elevation).
#[derive(Clone, Copy, Debug)]
struct GeologicalSite {
    crust: Crust,
    rock: Rock,
    /// Local structural deformation intensity in [0.08, 1.0]: quiet undeformed plains
    /// sit near 0.08–0.16; active margins, rifts, faults, and uplifted belts sit at 0.6–1.0.
    activity: f64,
    /// Whether a neighbouring rock with meaningfully different erosion resistance lies nearby.
    has_contact: bool,
    /// Resistance contrast across a nearby rock contact (0 when uniform).
    cap_contrast: f64,
}

/// Inputs to the unified scale-invariant formation generator shared by regional and local maps.
pub(super) struct GenerationContext<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub boundary: Option<&'a Boundary>,
    pub structure: &'a Structure,
    pub world: WorldFrame,
    pub coasts: Option<&'a CoastIndex>,
    pub existing: &'a [Arc<Form>],
    pub seed: u64,
    pub controls: FormControls,
    pub ctx: ScaleContext,
    /// Reference prominence of the active control preset so the user's prominence
    /// control scales generated relief continuously without fixed metre caps.
    pub reference_prominence: f64,
}

/// Synthesize scale-native multi-component geological formations inside `frame`,
/// grounded in the world-fixed bedrock lithology, rock contacts, and tectonic setting.
pub(super) fn generate_formations(gen: &GenerationContext<'_>) -> Result<Vec<Form>, String> {
    let controls = gen.controls;
    if controls.density <= 0. || gen.structure.provinces.is_empty() {
        return Ok(vec![]);
    }
    let provinces = ProvinceLocator::new(gen.kernel, &gen.structure.provinces)?;
    let lithology = Lithology::new(gen.kernel, gen.structure, gen.seed, gen.world)?;
    let (land_frac, mean_activity, contact_frac) =
        estimate_terrestrial_context(gen, &provinces, &lithology)?;
    if land_frac < 0.04 {
        return Ok(vec![]);
    }

    let draw = Chance::for_seed(gen.seed, "generative geology")
        .about(&gen.frame.0.to_le_bytes())
        .about(&gen.frame.1.to_le_bytes())
        .about(&gen.frame.2.to_le_bytes())
        .about(&gen.frame.3.to_le_bytes());

    // Quiet, uniform interior plains stay mostly plains (0-1 rare localized landmark);
    // rock contacts and tectonically deformed belts/margins generate dense complexes.
    let expected = land_frac * (0.20 + 3.4 * mean_activity + 1.0 * contact_frac) * controls.density;
    let base_count =
        expected.floor() as usize + usize::from(draw.unit([0., 0.]) < expected.fract());
    if base_count == 0 {
        return Ok(vec![]);
    }

    let prominence_factor = (controls.prominence / gen.reference_prominence.max(1e-3)).sqrt();
    let mut placed: Vec<(Point, f64)> = Vec::new();
    let mut forms: Vec<Form> = Vec::new();

    for k in 0..base_count {
        let site_draw = draw.nth(10 + k as i32);
        let radius =
            gen.ctx.span_m * site_draw.between([1., 0.], [0.085, 0.21]) * (0.68 + controls.width);
        let Some((center, prov_idx, coast_dist)) =
            pick_site(gen, &provinces, &placed, radius, site_draw)?
        else {
            continue;
        };
        let province = &gen.structure.provinces[prov_idx];
        let site = sample_site(gen, &lithology, province, center, radius)?;

        // Soft uniform shale/sediment on an undeformed interior plain stays genuinely flat
        // most of the time rather than inventing rock outcrops out of mudstone.
        if site.activity < 0.25
            && !site.has_contact
            && site.rock.item().resistance <= 700.
            && site_draw.unit([9., 4.]) < 0.82
        {
            continue;
        }

        // Rare impact crater on any dry terrestrial rock.
        if site_draw.unit([9., 0.]) < controls.rarity * 0.14 && coast_dist > radius * 0.75 {
            let crater_r = radius * site_draw.between([9., 1.], [0.35, 0.72]);
            let crater_h = physical_relief(crater_r, 0.85, prominence_factor)
                * site_draw.between([9., 2.], [0.8, 1.25]);
            let id = complex_id(province.id, center, b"generative crater");
            let mut crater = Form {
                framework: None,
                id,
                kind: Shape::Crater,
                center,
                bearing: site_draw.angle([9., 3.]),
                length: crater_r,
                width: crater_r,
                asymmetry: controls.asymmetry * 0.18,
                height: crater_h,
                ridges: Graph::default(),
                pinned: false,
            };
            construction::framework(
                gen.kernel,
                &mut crater,
                province,
                site_draw.seed() as u32 as u64,
            )?;
            forms.push(crater);
            placed.push((center, radius));
            continue;
        }

        let activity_scale = mix(
            0.45,
            1.15,
            (site.activity + 0.35 * site.cap_contrast).min(1.),
        );
        let eff_prom = prominence_factor * activity_scale;
        let params = sample_rock_params(&site, coast_dist, radius, controls, site_draw);
        let generated = match params.mode {
            SkeletonMode::Network => build_network(
                province, center, radius, params, eff_prom, controls, site_draw,
            ),
            SkeletonMode::Parallels => build_parallels(
                province, center, radius, params, eff_prom, controls, site_draw,
            ),
            SkeletonMode::ArcScarp => build_arc_scarp(
                province, center, radius, params, eff_prom, controls, site_draw,
            ),
            SkeletonMode::Cluster => build_cluster(
                gen.kernel, province, &site, center, radius, params, eff_prom, controls, site_draw,
            )?,
        };
        if !generated.is_empty() {
            forms.extend(generated);
            placed.push((center, radius));
        }
    }

    Ok(forms)
}

fn estimate_terrestrial_context(
    gen: &GenerationContext<'_>,
    provinces: &ProvinceLocator<'_>,
    lithology: &Lithology<'_>,
) -> Result<(f64, f64, f64), String> {
    let mut dry = 0usize;
    let mut act_sum = 0.0_f64;
    let mut contacts = 0usize;
    let total = 36usize;
    let probe_r = gen.ctx.span_m * 0.12;
    for j in 0..6 {
        let v = (j as f64 + 0.5) / 6.;
        for i in 0..6 {
            let u = (i as f64 + 0.5) / 6.;
            let p = at(gen.frame, u, v);
            let Some(prov_idx) = provinces.at(p)? else {
                continue;
            };
            let province = &gen.structure.provinces[prov_idx];
            let is_land = match gen.coasts {
                Some(c) => c.distance(p)? > 0.,
                None => !province.crust.item().marine,
            };
            if is_land && !province.crust.item().marine {
                dry += 1;
                let site = sample_site(gen, lithology, province, p, probe_r)?;
                act_sum += site.activity;
                if site.has_contact {
                    contacts += 1;
                }
            }
        }
    }
    let land_frac = dry as f64 / total as f64;
    let mean_activity = if dry > 0 { act_sum / dry as f64 } else { 0. };
    let contact_frac = if dry > 0 {
        contacts as f64 / dry as f64
    } else {
        0.
    };
    Ok((land_frac, mean_activity, contact_frac))
}

fn sample_site(
    gen: &GenerationContext<'_>,
    lithology: &Lithology<'_>,
    province: &Province,
    center: Point,
    radius: f64,
) -> Result<GeologicalSite, String> {
    let fallback_rock = province
        .crust
        .item()
        .suite
        .first()
        .map_or(Rock::Strata, |s| s.key);
    let (crust, rock) = lithology
        .at(center)?
        .unwrap_or((province.crust, fallback_rock));
    let base_res = rock.item().resistance;
    let mut min_res = base_res;
    let mut max_res = base_res;
    let mut has_contact = false;
    let step = radius * 0.72;
    for offset in [[step, 0.], [-step, 0.], [0., step], [0., -step]] {
        let probe = [center[0] + offset[0], center[1] + offset[1]];
        if let Some((_, other)) = lithology.at(probe)? {
            let r = other.item().resistance;
            min_res = min_res.min(r);
            max_res = max_res.max(r);
            if other != rock && (r - base_res).abs() >= 250. {
                has_contact = true;
            }
        }
    }
    let cap_contrast = ((max_res - min_res) / 1000.).clamp(0., 2.5);
    let activity = tectonic_activity(province, gen.structure, gen.existing, center, radius);
    Ok(GeologicalSite {
        crust,
        rock,
        activity,
        has_contact,
        cap_contrast,
    })
}

fn tectonic_activity(
    province: &Province,
    structure: &Structure,
    existing: &[Arc<Form>],
    center: Point,
    radius: f64,
) -> f64 {
    let mut activity: f64 = match province.crust {
        Crust::Metamorphic => 0.52,
        Crust::Volcanic => 0.45,
        Crust::Shield => 0.16,
        Crust::Sedimentary => 0.08,
        _ => 0.10,
    };
    let reach = (province.length * 0.35).max(radius * 2.);
    for edge in &province.corridors.edges {
        let a = province.corridors.nodes[&edge.from];
        let b = province.corridors.nodes[&edge.to];
        let d = point_segment_distance(center, a, b);
        if d < reach {
            let weight = 1. - d / reach;
            let strength = match edge.attribute {
                Corridor::Margin | Corridor::Rift => 0.90,
                Corridor::Fault => 0.78,
                Corridor::Suture => 0.62,
            };
            activity = activity.max(mix(activity, strength, weight));
        }
    }
    for belt in &structure.belts {
        let belt_reach = (belt.width * 1.6).max(radius * 2.);
        for pair in belt.axis.windows(2) {
            let d = point_segment_distance(center, pair[0], pair[1]);
            if d < belt_reach {
                let weight = 1. - d / belt_reach;
                activity = activity.max(mix(activity, 0.85, weight));
            }
        }
    }
    let probe_box = Bounds(
        center[0] - radius,
        center[1] - radius,
        center[0] + radius,
        center[1] + radius,
    );
    for form in existing {
        if matches!(
            form.kind,
            Shape::Range
                | Shape::FoldBelt
                | Shape::FaultBlocks
                | Shape::Escarpment
                | Shape::Volcano
                | Shape::Caldera
                | Shape::Plateau
                | Shape::LavaPlateau
        ) && intersects(form.support(), probe_box)
        {
            activity = activity.max(0.68);
        }
    }
    activity.clamp(0.08, 1.0)
}

fn point_segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 1e-12 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dy))
}

fn pick_site(
    gen: &GenerationContext<'_>,
    provinces: &ProvinceLocator<'_>,
    placed: &[(Point, f64)],
    radius: f64,
    draw: Chance,
) -> Result<Option<(Point, usize, f64)>, String> {
    for attempt in 0..24 {
        let p = at(
            gen.frame,
            draw.unit([attempt as f64, 2.]),
            draw.unit([attempt as f64, 3.]),
        );
        let room = match gen.boundary {
            Some(b) => b.inside_distance(p)?,
            None => edge_distance(gen.frame, p),
        };
        if room <= radius * 1.18 {
            continue;
        }
        let Some(prov_idx) = provinces.at(p)? else {
            continue;
        };
        if gen.structure.provinces[prov_idx].crust.item().marine {
            continue;
        }
        let coast_dist = match gen.coasts {
            Some(c) => c.distance(p)?,
            None => room,
        };
        if coast_dist <= radius * 0.35 {
            continue;
        }
        if placed
            .iter()
            .any(|&(c, r)| (c[0] - p[0]).hypot(c[1] - p[1]) < (r + radius) * 0.95)
        {
            continue;
        }
        if gen
            .existing
            .iter()
            .any(|f| f.pinned && (f.center[0] - p[0]).hypot(f.center[1] - p[1]) < f.width + radius)
        {
            continue;
        }
        return Ok(Some((p, prov_idx, coast_dist)));
    }
    Ok(None)
}

fn sample_rock_params(
    site: &GeologicalSite,
    coast_dist: f64,
    radius: f64,
    controls: FormControls,
    draw: Chance,
) -> RockParams {
    let facts = site.rock.item();
    let norm_res = ((facts.resistance - 400.) / 2_200.).clamp(0., 1.);
    let can_incise = coast_dist > radius * 0.62;
    let soluble = facts.solubility >= 0.45;
    let canyon_capable = facts.jointing + facts.bedding >= 0.85 && facts.resistance >= 800.;
    let allow_parallels = site.activity >= 0.32;

    // Choose spatial mechanism from bedrock physics + tectonic deformation rather than
    // scattering parallel hogbacks onto undeformed flat plains.
    let w_network = if canyon_capable {
        0.38 + if site.activity < 0.25 { 0.22 } else { 0.0 }
    } else {
        0.22
    };
    let w_cluster = if soluble || facts.bedding < 0.15 || site.crust == Crust::Volcanic {
        0.44
    } else {
        0.30
    };
    let w_parallels = if allow_parallels {
        0.18 + 0.30 * site.activity + if facts.bedding >= 0.5 { 0.12 } else { 0.0 }
    } else {
        0.0
    };
    let w_scarp = if site.has_contact {
        0.38
    } else {
        0.16 + 0.12 * facts.bedding
    };
    let total = w_network + w_cluster + w_parallels + w_scarp;
    let pick = draw.unit([4., 0.]) * total;
    let mode = if pick < w_network {
        SkeletonMode::Network
    } else if pick < w_network + w_cluster {
        SkeletonMode::Cluster
    } else if pick < w_network + w_cluster + w_parallels {
        SkeletonMode::Parallels
    } else {
        SkeletonMode::ArcScarp
    };

    // Karst collapse dolines only happen on soluble rock (limestone/marble/salt/tufa);
    // box canyons incise jointed/bedded rock that can hold steep canyon walls.
    let neg_chance = match mode {
        SkeletonMode::Cluster if soluble => 0.48,
        SkeletonMode::Network if canyon_capable => {
            if site.activity < 0.25 {
                0.78
            } else {
                0.55
            }
        }
        SkeletonMode::Network => 0.28,
        _ => 0.,
    };
    let polarity = if can_incise && draw.unit([4., 1.]) < neg_chance {
        -1.
    } else {
        1.
    };

    let wall_base = mix(0.38, 0.94, 0.55 * norm_res + 0.45 * facts.jointing);
    let wall = (wall_base + draw.signed([4., 2.]) * 0.08).clamp(0.32, 0.96);
    let flat_base = mix(0.04, 0.62, facts.bedding * (1. - 0.35 * site.activity));
    let flat = (flat_base + draw.signed([4., 3.]) * 0.10).clamp(0., 0.72);
    let steps = if facts.bedding >= 0.65 {
        3 + draw.one_of([4., 4.], 3) as u8
    } else if facts.bedding >= 0.32 {
        1 + draw.one_of([4., 4.], 2) as u8
    } else {
        0
    };
    let sign = if draw.unit([4., 5.]) < 0.5 { 1. } else { -1. };
    let deform_tilt = mix(0.08, 0.95, site.activity);
    let tilt = match mode {
        SkeletonMode::ArcScarp => {
            sign * draw.between([4., 6.], [0.55, 0.96]) * deform_tilt.max(0.45)
        }
        SkeletonMode::Parallels => {
            sign * draw.between([4., 6.], [0.35, 0.92])
                * deform_tilt
                * (0.4 + 0.6 * controls.asymmetry)
        }
        _ => {
            if site.activity >= 0.35 && draw.unit([4., 7.]) < 0.35 * controls.asymmetry {
                sign * draw.between([4., 6.], [0.18, 0.52]) * deform_tilt
            } else {
                0.
            }
        }
    };

    RockParams {
        mode,
        polarity,
        wall,
        flat,
        steps,
        tilt,
    }
}

/// Geophysical sub-linear relief scaling (`height ∝ width^0.58`) calibrated across
/// five orders of magnitude: metre-scale crags/ravines sustain steep cliff aspect
/// ratios while multi-kilometre mesas and hogbacks flatten naturally under gravity
/// and erosion — continuously with no hard caps or scale-band lookup tables.
pub(super) fn physical_relief(half_width: f64, wall: f64, prominence_factor: f64) -> f64 {
    let competence = mix(0.55, 1.55, wall * wall);
    1.85 * half_width.max(1.).powf(0.58) * competence * prominence_factor
}

fn complex_id(province_id: Id, center: Point, tag: &[u8]) -> Id {
    let bytes = [tag, &center[0].to_le_bytes(), &center[1].to_le_bytes()].concat();
    Id::v5(province_id, &bytes)
}

/// Mechanism 1: Branching network (jointed box canyon + side draws when negative,
/// dendritic craggy ridge massif when positive).
#[expect(
    clippy::too_many_arguments,
    reason = "Builder needs province, placement, rock params, scale factors, controls and draw"
)]
fn build_network(
    province: &Province,
    center: Point,
    radius: f64,
    params: RockParams,
    prominence_factor: f64,
    controls: FormControls,
    draw: Chance,
) -> Vec<Form> {
    let id = complex_id(province.id, center, b"generative network");
    let bearing = province.bearing + draw.signed([5., 0.]) * 0.9;
    let width = radius * draw.between([5., 1.], [0.11, 0.21]);
    let height = physical_relief(width, params.wall, prominence_factor)
        * draw.between([5., 2.], [0.85, 1.3]);

    let mut form = Form {
        framework: Some(Framework::Sculpted {
            polarity: params.polarity,
            wall: params.wall,
            flat: params.flat,
            steps: params.steps,
            tilt: params.tilt * 0.45,
            stations: BTreeMap::new(),
        }),
        id,
        kind: if params.polarity < 0. {
            Shape::Valley
        } else {
            Shape::Range
        },
        center,
        bearing,
        length: radius,
        width,
        asymmetry: controls.asymmetry,
        height,
        ridges: Graph::default(),
        pinned: false,
    };

    let root = Node {
        id,
        position: center,
    };
    let seed = draw.seed() as u32 as u64;
    let trunk_steps: u8 = 5;
    let step_len = (radius * 0.92) / f64::from(trunk_steps);
    for dir in 0..2u64 {
        form.branch_spur(
            root.clone(),
            (bearing + dir as f64 * PI, step_len),
            seed ^ (dir.wrapping_mul(0x9e37)),
            trunk_steps,
            Some(1.0),
        );
    }

    // Add 2-4 branching tributary side-draws / ridge spurs off interior trunk nodes.
    let trunk_nodes: Vec<Node> = form
        .ridges
        .nodes
        .iter()
        .filter(|(&nid, &pos)| {
            let d = (pos[0] - center[0]).hypot(pos[1] - center[1]);
            nid != id && d < radius * 0.65
        })
        .map(|(&nid, &position)| Node { id: nid, position })
        .collect();
    let branch_count = (2 + draw.one_of([5., 3.], 3)).min(trunk_nodes.len());
    for b in 0..branch_count {
        let bd = draw.nth(50 + b as i32);
        let node = trunk_nodes[bd.one_of([0., 0.], trunk_nodes.len())].clone();
        let along = form
            .ridges
            .incident(node.id)
            .next()
            .map_or(bearing, |edge| {
                let a = form.ridges.nodes[&edge.from];
                let c = form.ridges.nodes[&edge.to];
                (c[1] - a[1]).atan2(c[0] - a[0])
            });
        let side = if b % 2 == 0 { 1. } else { -1. };
        let angle = along + side * bd.between([1., 0.], [0.75, 1.38]);
        let b_steps: u8 = 3;
        let b_len = radius * bd.between([2., 0.], [0.28, 0.52]) / f64::from(b_steps);
        let root_s = form.node_station(node.id).unwrap_or(0.8);
        form.branch_spur(
            node,
            (angle, b_len),
            seed ^ ((b as u64 + 7).wrapping_mul(0x517c)),
            b_steps,
            Some(root_s * 0.88),
        );
    }

    vec![form]
}

/// Mechanism 2: Parallel strike ribbons (hogbacks, flatirons, fold fins, volcanic dike swarms)
/// built with the same `Form::parallels` multi-crest skeleton as continental fold belts.
#[expect(
    clippy::too_many_arguments,
    reason = "Builder needs province, placement, rock params, scale factor, controls and draw"
)]
fn build_parallels(
    province: &Province,
    center: Point,
    radius: f64,
    params: RockParams,
    prominence_factor: f64,
    controls: FormControls,
    draw: Chance,
) -> Vec<Form> {
    let id = complex_id(province.id, center, b"generative parallels");
    let bearing = province.bearing + draw.signed([6., 0.]) * 0.45;
    let blocks = province.crust == Crust::Volcanic || draw.unit([6., 1.]) < 0.4;
    let kind = if province.crust == Crust::Sedimentary && params.tilt.abs() > 0.45 {
        Shape::Cuesta
    } else if blocks {
        Shape::FaultBlocks
    } else {
        Shape::FoldBelt
    };
    let mut form = Form {
        framework: None,
        id,
        kind,
        center,
        bearing,
        length: radius,
        width: radius * draw.between([6., 2.], [0.42, 0.68]),
        asymmetry: controls.asymmetry,
        height: 1.,
        ridges: Graph::default(),
        pinned: false,
    };
    let seed = draw.seed() as u32 as u64;
    form.parallels(seed, blocks);
    // `parallels` sets `form.width` to the individual rib crest half-width; derive
    // physical relief directly from that rib width!
    form.height = physical_relief(form.width, params.wall, prominence_factor)
        * draw.between([6., 3.], [0.85, 1.3]);

    let stations = build_edge_stations(&form.ridges, seed);
    form.framework = Some(Framework::Sculpted {
        polarity: 1.,
        wall: params.wall,
        flat: params.flat * 0.32,
        steps: params.steps,
        tilt: params.tilt,
        stations,
    });
    vec![form]
}

/// Mechanism 3: Retreating escarpment / palisade rim arc with asymmetric cliff face
/// and notched re-entrants.
#[expect(
    clippy::too_many_arguments,
    reason = "Builder needs province, placement, rock params, scale factor, controls and draw"
)]
fn build_arc_scarp(
    province: &Province,
    center: Point,
    radius: f64,
    params: RockParams,
    prominence_factor: f64,
    controls: FormControls,
    draw: Chance,
) -> Vec<Form> {
    let id = complex_id(province.id, center, b"generative scarp");
    let bearing = province.bearing + draw.signed([7., 0.]) * 0.85;
    let width = radius * draw.between([7., 1.], [0.16, 0.28]);
    let height = physical_relief(width, params.wall, prominence_factor)
        * draw.between([7., 2.], [0.85, 1.25]);
    let mut form = Form {
        framework: None,
        id,
        kind: Shape::Escarpment,
        center,
        bearing,
        length: radius,
        width,
        asymmetry: controls.asymmetry,
        height,
        ridges: Graph::default(),
        pinned: false,
    };
    let seed = draw.seed() as u32 as u64;
    form.arcs(seed);
    if form.ridges.edges.is_empty() {
        let root = Node {
            id,
            position: center,
        };
        for dir in 0..2u64 {
            form.branch(
                root.clone(),
                bearing + dir as f64 * PI,
                radius * 0.24,
                seed ^ dir,
                4,
            );
        }
    }
    let stations = build_edge_stations(&form.ridges, seed);
    form.framework = Some(Framework::Sculpted {
        polarity: 1.,
        wall: params.wall,
        flat: params.flat,
        steps: params.steps,
        tilt: params.tilt,
        stations,
    });
    vec![form]
}

/// Mechanism 4: Clustered multi-component complex (stepped mesa + spires + strike fins,
/// granite exfoliation dome + tors, volcanic cone cluster, or karst dolines + towers).
#[expect(
    clippy::too_many_arguments,
    reason = "Builder needs kernel, province, placement, rock params, scale factors, controls and draw"
)]
fn build_cluster(
    kernel: &dyn SpatialKernel,
    province: &Province,
    site: &GeologicalSite,
    center: Point,
    radius: f64,
    params: RockParams,
    prominence_factor: f64,
    controls: FormControls,
    draw: Chance,
) -> Result<Vec<Form>, String> {
    let mut forms = Vec::new();
    let seed = draw.seed() as u32 as u64;
    let strike = province.bearing + draw.signed([8., 0.]) * 0.45;
    let (s_sin, s_cos) = strike.sin_cos();
    let facts = site.rock.item();
    let massive = facts.bedding < 0.15 && facts.resistance >= 2_000.;
    let volcanic_rock = site.crust == Crust::Volcanic && facts.family == Family::Igneous;

    // 1-2 anchor nuclei (broad stepped mesas, granite domes, volcanic calderas, or karst dolines).
    let nuclei = 1 + usize::from(draw.unit([8., 1.]) < 0.55);
    for n in 0..nuclei {
        let nd = draw.nth(100 + n as i32);
        let offset = if n == 0 {
            [0., 0.]
        } else {
            let a = strike + nd.signed([0., 0.]) * 1.4;
            let d = radius * nd.between([1., 0.], [0.32, 0.58]);
            [d * a.cos(), d * a.sin()]
        };
        let pos = [center[0] + offset[0], center[1] + offset[1]];
        let r_len = radius * nd.between([2., 0.], [0.24, 0.40]);
        let r_wid = r_len * nd.between([3., 0.], [0.58, 0.92]);
        let h = physical_relief(r_wid, params.wall, prominence_factor)
            * nd.between([4., 0.], [0.9, 1.3]);
        let kind = if params.polarity < 0. {
            Shape::Basin
        } else if massive {
            Shape::StructuralDome
        } else if volcanic_rock && nd.unit([5., 0.]) < 0.45 {
            Shape::Caldera
        } else {
            Shape::Mesa
        };
        let id = Id::v5(
            complex_id(province.id, center, b"cluster nucleus"),
            &(n as u64).to_be_bytes(),
        );
        let mut form = Form {
            framework: if kind == Shape::Caldera {
                None
            } else {
                Some(Framework::Sculpted {
                    polarity: params.polarity,
                    wall: params.wall,
                    flat: params.flat.max(0.38),
                    steps: params.steps,
                    tilt: params.tilt * 0.4,
                    stations: BTreeMap::new(),
                })
            },
            id,
            kind,
            center: pos,
            bearing: strike + nd.signed([6., 0.]) * 0.4,
            length: r_len,
            width: r_wid,
            asymmetry: controls.asymmetry.max(0.35),
            height: h,
            ridges: Graph::default(),
            pinned: false,
        };
        if kind == Shape::Caldera {
            construction::framework(kernel, &mut form, province, nd.seed() as u32 as u64)?;
        }
        forms.push(form);
    }

    // 2-6 satellite spires / monolith buttes / breached cinder cones / collapse sinkholes
    // (quiet plains get fewer satellites than active uplifted zones).
    let sat_count = if site.activity < 0.25 {
        1 + draw.one_of([8., 2.], 3)
    } else {
        4 + draw.one_of([8., 2.], 4)
    };
    let arc_start = strike + draw.signed([8., 3.]) * PI;
    let arc_sweep = draw.between([8., 4.], [2.4, 5.6]);
    for j in 0..sat_count {
        let sd = draw.nth(200 + j as i32);
        let frac = (j as f64 + 0.5) / sat_count as f64;
        let angle = arc_start + frac * arc_sweep + sd.signed([0., 0.]) * 0.38;
        let dist = radius * sd.between([1., 0.], [0.36, 0.88]);
        let pos = [
            center[0] + dist * angle.cos(),
            center[1] + dist * angle.sin(),
        ];
        let r_wid = radius * sd.between([2., 0.], [0.075, 0.165]);
        let r_len = r_wid * sd.between([3., 0.], [1.0, 1.85]);

        // In soluble karst fields, mix sinkholes with a couple of abrupt residual
        // limestone towers for rich positive-negative contrast.
        let sat_polarity =
            if params.polarity < 0. && facts.solubility >= 0.45 && sd.unit([4., 0.]) < 0.35 {
                1.
            } else {
                params.polarity
            };
        let sat_wall = (params.wall + 0.12).min(0.96);
        let h = physical_relief(r_wid, sat_wall, prominence_factor)
            * sd.between([5., 0.], [1.05, 1.65]);
        let kind = if sat_polarity < 0. {
            Shape::Basin
        } else if volcanic_rock && sd.unit([6., 0.]) < 0.35 {
            Shape::CinderCone
        } else {
            Shape::Inselberg
        };
        let id = Id::v5(
            complex_id(province.id, center, b"cluster spire"),
            &(j as u64).to_be_bytes(),
        );
        forms.push(Form {
            framework: if kind == Shape::CinderCone {
                None
            } else {
                Some(Framework::Sculpted {
                    polarity: sat_polarity,
                    wall: sat_wall,
                    flat: params.flat * sd.between([7., 0.], [0.15, 0.55]),
                    steps: params.steps,
                    tilt: params.tilt * 0.3,
                    stations: BTreeMap::new(),
                })
            },
            id,
            kind,
            center: pos,
            bearing: strike + sd.signed([8., 0.]) * 0.6,
            length: r_len,
            width: r_wid,
            asymmetry: controls.asymmetry.max(0.4),
            height: h,
            ridges: Graph::default(),
            pinned: false,
        });
    }

    // 1-2 framing rock fins / dike walls along the local strike on active positive complexes.
    if params.polarity > 0. && !massive && site.activity >= 0.32 {
        let fin_count = 1 + usize::from(draw.unit([8., 5.]) < 0.55);
        for f_idx in 0..fin_count {
            let fd = draw.nth(300 + f_idx as i32);
            let side = if f_idx % 2 == 0 { 1. } else { -1. };
            let perp = radius * fd.between([0., 0.], [0.35, 0.72]) * side;
            let along_off = radius * fd.signed([1., 0.]) * 0.3;
            let pos = [
                center[0] + along_off * s_cos - perp * s_sin,
                center[1] + along_off * s_sin + perp * s_cos,
            ];
            let fin_len = radius * fd.between([2., 0.], [0.28, 0.52]);
            let fin_wid = radius * fd.between([3., 0.], [0.06, 0.11]);
            let fin_wall = (params.wall + 0.10).min(0.96);
            let fin_h = physical_relief(fin_wid, fin_wall, prominence_factor)
                * fd.between([4., 0.], [0.95, 1.45]);
            let id = Id::v5(
                complex_id(province.id, center, b"cluster fin"),
                &(f_idx as u64).to_be_bytes(),
            );
            let mut fin = Form {
                framework: Some(Framework::Sculpted {
                    polarity: 1.,
                    wall: fin_wall,
                    flat: params.flat * 0.25,
                    steps: params.steps,
                    tilt: side * fd.between([5., 0.], [0.4, 0.85]),
                    stations: BTreeMap::new(),
                }),
                id,
                kind: Shape::Escarpment,
                center: pos,
                bearing: strike + fd.signed([6., 0.]) * 0.25,
                length: fin_len,
                width: fin_wid,
                asymmetry: controls.asymmetry,
                height: fin_h,
                ridges: Graph::default(),
                pinned: false,
            };
            let root = Node { id, position: pos };
            for dir in 0..2u64 {
                fin.branch_spur(
                    root.clone(),
                    (fin.bearing + dir as f64 * PI, fin_len * 0.32),
                    seed ^ (f_idx as u64 * 17 + dir),
                    2,
                    Some(1.0),
                );
            }
            forms.push(fin);
        }
    }

    Ok(forms)
}

fn build_edge_stations(graph: &Graph<f64>, seed: u64) -> BTreeMap<Id, [f64; 2]> {
    let field = Chance::for_seed(seed, "sculpted stations").noise(1.0, 2);
    let node_val = |id: Id| {
        let deg = graph.incident(id).count();
        let pos = graph.nodes[&id];
        if deg <= 1 {
            // Taper smoothly at tips / canyon heads.
            0.22
        } else {
            (0.88 + 0.28 * field.signed([pos[0] * 1e-4, pos[1] * 1e-4])).clamp(0.45, 1.15)
        }
    };
    graph
        .edges
        .iter()
        .map(|e| {
            (
                e.id,
                [node_val(e.from) * e.attribute, node_val(e.to) * e.attribute],
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geology::LocalScale;
    use crate::scale::{Quality, Scale};
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::regions::rectangle;
    use atlas_publication::profile::HexSize;

    #[test]
    fn sculpted_profile_creates_positive_stepped_cliffs_and_negative_box_canyons() {
        let id = Id::from_name("canyon");
        let graph = Graph::drawn(id, &[[0., 0.], [1_000., 0.]], 1.).unwrap();
        let stations = BTreeMap::from([(graph.edges[0].id, [1., 1.])]);
        let canyon = Form {
            id,
            center: [500., 0.],
            kind: Shape::Valley,
            length: 1_000.,
            width: 200.,
            height: 90.,
            bearing: 0.,
            asymmetry: 0.,
            pinned: false,
            ridges: graph,
            framework: Some(Framework::Sculpted {
                polarity: -1.,
                wall: 0.9,
                flat: 0.4,
                steps: 3,
                tilt: 0.,
                stations,
            }),
        };
        let index = canyon.ridges.index();
        let floor = canyon.sample_profile([500., 0.], &index, 5.);
        let floor_edge = canyon.sample_profile([500., 60.], &index, 5.);
        let rim = canyon.sample_profile([500., 220.], &index, 5.);
        assert!(
            floor < -75.,
            "canyon floor should cut deeply, got {floor:.1} m"
        );
        assert!(
            (floor - floor_edge).abs() < 12.,
            "box canyon should have a flat floor: center={floor:.1} vs edge={floor_edge:.1}"
        );
        assert!(
            rim.abs() < 1.,
            "outside canyon rim should return to host grade, got {rim:.1}"
        );
    }

    #[test]
    fn generative_engine_synthesizes_scale_native_formations_across_province_city_and_ground() {
        let k = NativeGeos::new(0.01).unwrap();
        let make_structure = |frame: Bounds, crust: Crust| Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("host-prov"),
                parent: Id::NIL,
                geometry: rectangle(frame),
                center: [(frame.0 + frame.2) * 0.5, (frame.1 + frame.3) * 0.5],
                crust,
                bearing: 0.35,
                length: (frame.2 - frame.0) * 0.8,
                corridors: Graph::default(),
            })],
            belts: vec![],
        };

        let cases = [
            (
                "province",
                Bounds(0., 0., 180_000., 160_000.),
                None,
                2200.,
                40.,
            ),
            (
                "city",
                Bounds(0., 0., 10_000., 10_000.),
                Some(LocalScale::City),
                4.,
                25.,
            ),
            (
                "ground",
                Bounds(0., 0., 1_200., 1_200.),
                Some(LocalScale::Ground {
                    hex_size: HexSize::TenMetres,
                }),
                4.,
                4.,
            ),
        ];

        let mut saw_positive = false;
        let mut saw_negative = false;
        for (label, frame, local, ref_prom, min_relief) in cases {
            let scale = Scale {
                quality: Quality::Standard,
                level: 2,
                adaptive: None,
            };
            let ctx = ScaleContext::of(frame, scale, local, true, None);
            let mut structure = make_structure(frame, Crust::Sedimentary);
            // Give the test province a fault corridor so it exercises active deformed rock.
            let prov = Arc::make_mut(&mut structure.provinces[0]);
            prov.corridors = Graph::drawn(
                Id::from_name("test-fault"),
                &[
                    [frame.0, (frame.1 + frame.3) * 0.5],
                    [frame.2, (frame.1 + frame.3) * 0.5],
                ],
                Corridor::Fault,
            )
            .unwrap();
            let world = WorldFrame {
                bounds: frame,
                geography: None,
            };
            let controls = FormControls {
                prominence: ref_prom,
                density: 0.85,
                ..FormControls::default()
            };
            let mut all_forms = Vec::new();
            for seed in [7u64, 19, 42, 88] {
                let forms = generate_formations(&GenerationContext {
                    kernel: &k,
                    frame,
                    boundary: None,
                    structure: &structure,
                    world,
                    coasts: None,
                    existing: &[],
                    seed,
                    controls,
                    ctx,
                    reference_prominence: ref_prom,
                })
                .unwrap();
                all_forms.extend(forms);
            }
            assert!(
                !all_forms.is_empty(),
                "{label}: generative engine must synthesize formations"
            );
            let max_h = all_forms.iter().map(|f| f.height).fold(0.0_f64, f64::max);
            assert!(
                max_h >= min_relief,
                "{label}: expected dramatic scale-native relief >= {min_relief} m, got {max_h:.1} m"
            );
            for f in &all_forms {
                if let Some(Framework::Sculpted { polarity, .. }) = f.framework {
                    if polarity > 0. {
                        saw_positive = true;
                    } else if polarity < 0. {
                        saw_negative = true;
                    }
                }
            }
            // Zero density suppresses generation cleanly.
            let bare = generate_formations(&GenerationContext {
                kernel: &k,
                frame,
                boundary: None,
                structure: &structure,
                world,
                coasts: None,
                existing: &[],
                seed: 42,
                controls: FormControls {
                    density: 0.,
                    ..controls
                },
                ctx,
                reference_prominence: ref_prom,
            })
            .unwrap();
            assert!(bare.is_empty(), "{label}: density=0 must emit 0 formations");
        }
        assert!(
            saw_positive && saw_negative,
            "composable mechanisms must produce both positive (mesas/hogbacks/spires) and negative (canyons/dolines) formations"
        );
    }

    #[test]
    fn quiet_plain_stays_sparser_than_active_margin_and_karst_respects_solubility() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 10_000., 10_000.);
        let world = WorldFrame {
            bounds: Bounds(0., 0., 6_000_000., 3_000_000.),
            geography: None,
        };
        let scale = Scale {
            quality: Quality::Standard,
            level: 4,
            adaptive: None,
        };
        let ctx = ScaleContext::of(frame, scale, Some(LocalScale::City), true, None);
        let controls = FormControls {
            prominence: 4.,
            density: 0.85,
            ..FormControls::default()
        };

        let quiet_structure = Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("quiet-plain"),
                parent: Id::NIL,
                geometry: rectangle(Bounds(-50_000., -50_000., 60_000., 60_000.)),
                center: [5_000., 5_000.],
                crust: Crust::Sedimentary,
                bearing: 0.2,
                length: 100_000.,
                corridors: Graph::default(),
            })],
            belts: vec![],
        };
        let mut active_structure = quiet_structure.clone();
        Arc::make_mut(&mut active_structure.provinces[0]).corridors = Graph::drawn(
            Id::from_name("active-margin"),
            &[[-20_000., 5_000.], [30_000., 5_000.]],
            Corridor::Margin,
        )
        .unwrap();

        let mut quiet_count = 0usize;
        let mut active_count = 0usize;
        let mut quiet_parallels = 0usize;
        for seed in 1u64..=12 {
            let q = generate_formations(&GenerationContext {
                kernel: &k,
                frame,
                boundary: None,
                structure: &quiet_structure,
                world,
                coasts: None,
                existing: &[],
                seed,
                controls,
                ctx,
                reference_prominence: 4.,
            })
            .unwrap();
            quiet_parallels += q
                .iter()
                .filter(|f| matches!(f.kind, Shape::FoldBelt | Shape::FaultBlocks | Shape::Cuesta))
                .count();
            quiet_count += q.len();

            let a = generate_formations(&GenerationContext {
                kernel: &k,
                frame,
                boundary: None,
                structure: &active_structure,
                world,
                coasts: None,
                existing: &[],
                seed,
                controls,
                ctx,
                reference_prominence: 4.,
            })
            .unwrap();
            active_count += a.len();
        }
        assert!(
            quiet_count * 2 < active_count,
            "undeformed quiet plain ({quiet_count} forms) must stay far sparser than active margin ({active_count} forms)"
        );
        assert_eq!(
            quiet_parallels, 0,
            "undeformed quiet plain must not invent parallel hogbacks or fold belts"
        );

        // Karst negative clusters must only appear on soluble rock (Limestone), never Granite.
        let mut limestone_karst = 0usize;
        let mut granite_karst = 0usize;
        for seed in 1u64..=80 {
            let d = Chance::for_seed(seed, "karst-check");
            let lime = sample_rock_params(
                &GeologicalSite {
                    crust: Crust::Sedimentary,
                    rock: Rock::Limestone,
                    activity: 0.45,
                    has_contact: false,
                    cap_contrast: 0.,
                },
                5_000.,
                1_000.,
                controls,
                d,
            );
            if lime.mode == SkeletonMode::Cluster && lime.polarity < 0. {
                limestone_karst += 1;
            }
            let gran = sample_rock_params(
                &GeologicalSite {
                    crust: Crust::Shield,
                    rock: Rock::Granite,
                    activity: 0.45,
                    has_contact: false,
                    cap_contrast: 0.,
                },
                5_000.,
                1_000.,
                controls,
                d,
            );
            if gran.mode == SkeletonMode::Cluster && gran.polarity < 0. {
                granite_karst += 1;
            }
        }
        assert!(
            limestone_karst > 0 && granite_karst == 0,
            "karst collapse must occur on limestone ({limestone_karst}) and never on granite ({granite_karst})"
        );
    }

    #[test]
    fn mountain_crest_meanders_and_carves_transverse_valleys_at_city_fidelity() {
        let id = Id::from_name("alpine-spine");
        let mut graph = Graph::drawn(id, &[[0., 0.], [40_000., 0.]], 1.).unwrap();
        let spur = Graph::drawn(
            Id::v5(id, b"spur"),
            &[[20_000., 0.], [20_000., 18_000.]],
            1.,
        )
        .unwrap();
        let stations = BTreeMap::from([
            (graph.edges[0].id, [0.95, 0.90]),
            (spur.edges[0].id, [0.82, 0.25]),
        ]);
        graph.nodes.extend(spur.nodes);
        graph.edges.extend(spur.edges);
        let spine = Form {
            id,
            center: [20_000., 0.],
            kind: Shape::Range,
            length: 40_000.,
            width: 18_000.,
            height: 2_800.,
            bearing: 0.,
            asymmetry: 0.3,
            pinned: false,
            ridges: graph,
            framework: Some(Framework::Crests { stations }),
        };
        let idx = spine.ridges.index();
        // Along the straight input line x in [10..30 km], find the lateral y of peak height
        // at several cross-sections: the warped alpine crest must meander rather than stay y=0.
        let peak_ys: Vec<f64> = (0..9)
            .map(|i| {
                let x = 10_000. + f64::from(i) * 2_500.;
                (-40..=40)
                    .map(|j| {
                        let y = f64::from(j) * 120.;
                        (y, spine.sample_profile([x, y], &idx, 5.))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap()
                    .0
            })
            .collect();
        let y_spread = peak_ys.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - peak_ys.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            y_spread >= 600.,
            "alpine divide at City fidelity must meander organically rather than stay ruler-straight, got lateral spread {y_spread:.0} m"
        );
        // Mid-flank transect parallel to the spine must show real transverse valley relief.
        let flank: Vec<f64> = (0..40)
            .map(|i| spine.sample_profile([10_000. + f64::from(i) * 500., -6_500.], &idx, 5.))
            .collect();
        let flank_spread = flank.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - flank.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            flank_spread >= 250.,
            "mid-flank must carve real transverse valleys and lateral ribs, got spread {flank_spread:.0} m"
        );
    }

    #[test]
    fn volcanic_edifices_and_cinder_cones_have_rugged_asymmetric_flanks() {
        let caldera = Form {
            id: Id::from_name("test-caldera"),
            center: [0., 0.],
            kind: Shape::Caldera,
            length: 6_000.,
            width: 6_000.,
            height: physical_relief(6_000., 0.84, 1.) * 1.35,
            bearing: 0.,
            asymmetry: 0.3,
            pinned: false,
            ridges: Graph::default(),
            framework: Some(Framework::Edifice {
                summit: 0.32,
                apron_bearing: 0.6,
                last_eruption_years: 120_000.,
            }),
        };
        assert!(
            caldera.height > 300.,
            "6 km caldera should retain substantial physical relief, got {:.1} m",
            caldera.height
        );
        let idx = caldera.ridges.index();
        let ring: Vec<f64> = (0..16)
            .map(|i| {
                let a = 2. * PI * i as f64 / 16.;
                caldera.sample_profile([3_000. * a.cos(), 3_000. * a.sin()], &idx, 5.)
            })
            .collect();
        let spread = ring.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - ring.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            spread > 60.,
            "caldera flank at fine fidelity should show radial gullies/asymmetry, got spread {spread:.1} m"
        );

        let cone = Form {
            id: Id::from_name("test-cone"),
            center: [0., 0.],
            kind: Shape::CinderCone,
            length: 400.,
            width: 400.,
            height: 85.,
            bearing: 0.,
            asymmetry: 0.4,
            pinned: false,
            ridges: Graph::default(),
            framework: None,
        };
        let cidx = cone.ridges.index();
        let cone_ring: Vec<f64> = (0..16)
            .map(|i| {
                let a = 2. * PI * i as f64 / 16.;
                cone.sample_profile([120. * a.cos(), 120. * a.sin()], &cidx, 4.)
            })
            .collect();
        let cone_spread = cone_ring.iter().copied().fold(f64::NEG_INFINITY, f64::max)
            - cone_ring.iter().copied().fold(f64::INFINITY, f64::min);
        assert!(
            cone_spread > 12.,
            "cinder cone rim should be breached and rugged, not a uniform circle, got spread {cone_spread:.1} m"
        );
    }
}
