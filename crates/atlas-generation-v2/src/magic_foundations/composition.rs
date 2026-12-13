use super::*;
use crate::{
    chance::Chance,
    continents::CoastIndex,
    elevation::Evaluator,
    landforms::Shape,
    scale::WorldFrame,
    spatial::{at, contains, span, xy},
    structure::{Crust, Province},
};
use atlas_map::{
    regions::{as_geometry, rectangle, translate},
    spatial::AreaMask,
    Bounds,
};
use std::{f64::consts::TAU, rc::Rc};

struct Site<'a> {
    id: Id,
    pos: Point,
    kind: SourceKind,
    reach: f64,
    axis: f64,
    suitability: f64,
    province: Option<&'a Province>,
    /// The heat that fed it has died: its vent is extinct.
    spent: bool,
}
struct Ground<'a> {
    k: &'a dyn SpatialKernel,
    world: WorldFrame,
    frame: Bounds,
    surface: Evaluator<'a>,
    coast: CoastIndex,
    ocean: Option<Rc<dyn AreaMask>>,
    mask: Rc<dyn AreaMask>,
    fidelity: f64,
}
impl Ground<'_> {
    fn canonical(&self, mut p: Point) -> Point {
        if let Some(w) = self.world.width() {
            let center = (self.frame.0 + self.frame.2) * 0.5;
            p[0] += ((center - p[0]) / w).round() * w;
        }
        p
    }
    fn height(&self, p: Point) -> Result<f64, String> {
        self.surface.height(self.canonical(p), self.fidelity)
    }
    fn land(&self, p: Point) -> Result<bool, String> {
        Ok(self.coast.distance(self.canonical(p))? > 0.)
    }
}
fn offset(p: Point, bearing: f64, d: f64) -> Point {
    [p[0] + bearing.cos() * d, p[1] + bearing.sin() * d]
}
fn province_sites<'a>(
    g: &Ground<'_>,
    p: &'a Province,
    seed: u64,
    sites: &mut Vec<Site<'a>>,
) -> Result<(), String> {
    // Interior representatives stay in C-shaped or split provinces even when the extent center does not.
    let pos = xy(g.k.interior_position(&p.geometry)?);
    if !g.mask.covers(&point(g.canonical(pos)))? {
        return Ok(());
    }
    let land = g.land(pos)?;
    let characteristic = g.k.area(&p.geometry)?.sqrt();
    let mut add = |kind: SourceKind, pos: Point, suitability: f64, reach: f64| {
        sites.push(Site {
            id: p.id,
            pos,
            kind,
            reach: reach.max(1.),
            axis: p.bearing,
            suitability,
            province: Some(p),
            // Sites of a province lie on its moving corridors.
            spent: false,
        })
    };
    if land && !p.crust.item().marine {
        if let Some(e) = p.corridors.edges.iter().max_by(|a, b| {
            let len = |e: &crate::spatial::Edge<_>| {
                let [x, y] = p.corridors.nodes[&e.from];
                let q = p.corridors.nodes[&e.to];
                (x - q[0]).hypot(y - q[1])
            };
            len(a).total_cmp(&len(b))
        }) {
            let q = p.corridors.nodes[&e.from];
            let b = p.corridors.nodes[&e.to];
            let root = at(Bounds(q[0], q[1], b[0], b[1]), 0.5, 0.5);
            if g.land(root)? {
                add(
                    SourceKind::FireVein,
                    root,
                    if p.crust == Crust::Volcanic { 1. } else { 0.36 },
                    characteristic * 0.14,
                );
            }
        }
        if p.crust == Crust::Sedimentary {
            if let Some(low) = lowest_ground(g, p, seed)? {
                add(
                    SourceKind::GreenwoodAquifer,
                    low,
                    0.55,
                    characteristic * 0.13,
                );
            }
        }
    }
    Ok(())
}
/// Groundwater gathers under the low ground of bedded rock: of a few points drawn inside
/// the province, the lowest dry one.
fn lowest_ground(g: &Ground<'_>, p: &Province, seed: u64) -> Result<Option<Point>, String> {
    let draw = Chance::for_seed(seed, "aquifer ground").about(&p.id.to_bytes());
    let b = g.k.bounds(&p.geometry)?;
    let inside = g.k.prepare_area(&p.geometry)?;
    let mut lowest: Option<(f64, Point)> = None;
    for i in 0..10 {
        let q = at(
            b,
            draw.unit([f64::from(i), 0.]),
            draw.unit([f64::from(i), 1.]),
        );
        if !inside.covers(&point(q))? || !g.land(q)? {
            continue;
        }
        let h = g.height(q)?;
        if lowest.is_none_or(|(old, _)| h < old) {
            lowest = Some((h, q));
        }
    }
    Ok(lowest.map(|(_, q)| q))
}
/// Pressure gathers in deep, connected open water. Throw ranked points over the world and
/// keep the deep ones offshore, spaced so loci spread across the oceans; deeper and more
/// remote water is more suitable.
fn pressure_sites(g: &Ground<'_>, seed: u64, sites: &mut Vec<Site<'_>>) -> Result<(), String> {
    let Some(ocean) = g.ocean.as_ref() else {
        return Ok(());
    };
    let b = g.world.bounds;
    let reach = span(b) * 0.36;
    let spacing = span(b) * 0.22;
    let scatter =
        crate::chance::Scatter::new(Chance::for_seed(seed, "pressure loci").seed(), [1, 2, 3]);
    let mut ranked: Vec<(f64, usize)> = (0..240).map(|i| (scatter.rank(i), i)).collect();
    // hpc-exempt: a short list of candidate throws ranked once by their drawn rank.
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<Point> = vec![];
    for (_, i) in ranked {
        if kept.len() >= 12 {
            break;
        }
        let p = scatter.position(i, b);
        if kept
            .iter()
            .any(|q| g.world.dx(p[0] - q[0]).hypot(p[1] - q[1]) < spacing)
            || !ocean.covers(&point(p))?
        {
            continue;
        }
        let depth = -g.height(p)?;
        let offshore = -g.coast.distance(g.canonical(p))?;
        let suitability = crate::spatial::smooth((depth - 750.) / 2500.)
            * crate::spatial::smooth(offshore / (span(b) * 0.08));
        if suitability < 0.15 {
            continue;
        }
        kept.push(p);
        sites.push(Site {
            id: Id::v5(
                Id::from_name("pressure locus"),
                &[seed.to_be_bytes(), (i as u64).to_be_bytes()].concat(),
            ),
            pos: p,
            kind: SourceKind::PressureLocus,
            reach,
            axis: 0.,
            suitability,
            province: None,
            spent: false,
        });
    }
    Ok(())
}
fn sites<'a>(g: &Ground<'_>, t: &'a Terrain, seed: u64) -> Result<Vec<Site<'a>>, String> {
    let mut sites = vec![];
    for p in &t.structure.provinces {
        province_sites(g, p, seed, &mut sites)?;
    }
    pressure_sites(g, seed, &mut sites)?;
    for f in &t.forms.forms {
        if !g.mask.covers(&point(g.canonical(f.center)))? || !g.land(f.center)? {
            continue;
        }
        let eligible = match f.kind {
            Shape::Crater => Some((SourceKind::FallenCore, 0.92)),
            Shape::Basin => Some((SourceKind::SaltBasin, 0.75)),
            Shape::Volcano | Shape::Caldera | Shape::ShieldVolcano => {
                Some((SourceKind::FireVein, 1.))
            }
            _ => None,
        };
        if let Some((kind, suitability)) = eligible {
            sites.push(Site {
                id: f.id,
                pos: f.center,
                kind,
                reach: f.width.max(1.),
                axis: f.bearing,
                suitability,
                province: None,
                spent: f.extinct(),
            });
        }
        let key = Chance::for_seed(seed, "aurora deposition").about(&f.id.to_bytes());
        let lat = g
            .world
            .geography
            .unwrap_or_default()
            .latitude(g.world.bounds, f.center[1])
            .abs();
        let altitude = g.height(f.center)?;
        let supply = ((lat - 40.) / 38.).clamp(0., 1.) + (altitude / 5000.).clamp(0., 0.72);
        if supply > 0.3 {
            sites.push(Site {
                id: f.id,
                pos: f.center,
                kind: SourceKind::AuroraSupply,
                reach: span(g.world.bounds) * key.between(f.center, [0.06, 0.15]),
                axis: f.bearing,
                suitability: supply.min(1.),
                province: None,
                spent: false,
            });
        }
    }
    // Cold lowlands may have no named high ground. Sample polar deposition belts independently.
    for m in &t.continents.land {
        let draw = Chance::for_seed(seed, "sky charge belt").about(&m.id.to_bytes());
        let b = g.k.bounds(&m.geometry)?;
        let mask = g.k.prepare_area(&m.geometry)?;
        for i in 0..8 {
            let d = draw.nth(i);
            let pos = at(b, d.unit([0., 0.]), d.unit([1., 0.]));
            let lat = g
                .world
                .geography
                .unwrap_or_default()
                .latitude(g.world.bounds, pos[1])
                .abs();
            if lat < 48. || !mask.covers(&point(pos))? {
                continue;
            }
            sites.push(Site {
                id: Id::v5(m.id, &i.to_le_bytes()),
                pos,
                kind: SourceKind::AuroraSupply,
                reach: span(g.world.bounds) * 0.105,
                axis: 0.,
                suitability: (lat / 75.).min(1.),
                province: None,
                spent: false,
            });
        }
    }
    Ok(sites)
}

fn veins(
    g: &Ground<'_>,
    site: &Site<'_>,
    bearing: f64,
    reach: f64,
    draw: Chance,
) -> Result<Geometry, String> {
    let mut paths = vec![];
    let root = site.pos;
    if reach <= 0. {
        return Ok(point(root));
    }
    let eligible = site
        .province
        .map(|p| g.k.prepare_area(&p.geometry))
        .transpose()?;
    for arm in 0..3 {
        let mut p = root;
        let heading = bearing + [0., std::f64::consts::PI, draw.between(p, [0.45, 1.15])][arm];
        let mut path = vec![Position::XY(root)];
        for step in 0..6 {
            let drift = draw.nth(arm as i32).signed([step as f64, 0.]) * 0.38;
            let q = offset(p, heading + drift, reach / 6.);
            if !g.land(q)?
                || !eligible
                    .as_ref()
                    .map(|m| m.covers(&line([p, q])))
                    .transpose()?
                    .unwrap_or(true)
            {
                break;
            }
            path.push(Position::XY(q));
            p = q;
        }
        if path.len() > 1 {
            paths.push(path);
        }
    }
    Ok(if paths.is_empty() {
        point(root)
    } else {
        Geometry::MultiLineString { coordinates: paths }
    })
}

fn rays(
    g: &Ground<'_>,
    root: Point,
    bearing: f64,
    reach: f64,
    draw: Chance,
) -> Result<(Geometry, Vec<Point>), String> {
    let Some(ocean) = g.ocean.as_ref() else {
        return Ok((point(root), vec![]));
    };
    if reach <= 0. {
        return Ok((point(root), vec![]));
    }
    let mut paths = vec![];
    let mut bounces = vec![];
    let step = (reach / 32.).max(1.);
    // A locus sends out a few rays at uneven angles rather than a regular star.
    let arms = 3 + draw.one_of([9., 0.], 4) as i32;
    for arm in 0..arms {
        let mut angle =
            bearing + TAU * (f64::from(arm) + 0.4 * draw.nth(arm).signed(root)) / f64::from(arms);
        let mut p = root;
        let mut ray = vec![Position::XY(p)];
        let mut depth = g.height(p)?;
        let mut reflected = false;
        for _ in 0..32 {
            angle += refraction(g, p, angle, step)?;
            let mut q = offset(p, angle, step);
            if !contains(g.world.bounds, g.canonical(q)) {
                break;
            }
            let new_depth = g.height(q)?;
            let wet = ocean.covers(&line([p, q]))?;
            if !wet || (!reflected && depth < -350. && new_depth > -350.) {
                // Reflect the incident vector around the local depth gradient. Islands shadow rays
                // even when both sample points are wet because the full segment must be in water.
                let e = step * 0.28;
                let normal = (g.height([p[0], p[1] + e])? - g.height([p[0], p[1] - e])?)
                    .atan2(g.height([p[0] + e, p[1]])? - g.height([p[0] - e, p[1]])?);
                angle = 2. * normal + std::f64::consts::PI - angle;
                q = offset(p, angle, step);
                if !contains(g.world.bounds, g.canonical(q)) || !ocean.covers(&line([p, q]))? {
                    break;
                }
                bounces.push(p);
                reflected = true;
            } else {
                reflected = false;
            }
            depth = g.height(q)?;
            p = q;
            ray.push(Position::XY(q));
        }
        if ray.len() > 1 {
            paths.push(ray);
        }
    }
    Ok((
        if paths.is_empty() {
            point(root)
        } else {
            Geometry::MultiLineString { coordinates: paths }
        },
        bounces,
    ))
}
/// How far a ray turns over one step. Like a swell it slows over shallower water and bends
/// toward it, more sharply the steeper the seabed it crosses.
fn refraction(g: &Ground<'_>, p: Point, angle: f64, step: f64) -> Result<f64, String> {
    let e = step * 0.28;
    let gx = (g.height([p[0] + e, p[1]])? - g.height([p[0] - e, p[1]])?) / (2. * e);
    let gy = (g.height([p[0], p[1] + e])? - g.height([p[0], p[1] - e])?) / (2. * e);
    let rise = gx.hypot(gy) * step;
    if rise <= 0. {
        return Ok(0.);
    }
    let shallower = gy.atan2(gx);
    Ok(0.3 * (shallower - angle).sin() * (rise / 400.).min(1.))
}
fn realize(
    g: &Ground<'_>,
    site: &Site<'_>,
    seed: u64,
    c: &SourceControls,
    request: Option<&SourceRequest>,
) -> Result<Source, String> {
    let kind = site.kind;
    let id = request.map_or_else(|| Id::v5(site.id, kind.rule().as_bytes()), |r| r.id);
    let draw = Chance::for_seed(seed, kind.rule()).about(&site.id.to_bytes());
    let pos = site.pos;
    let strength = c.strength * draw.between(pos, [0.65, 1.25]);
    let bearing = request
        .and_then(|r| r.bearing)
        .or_else(|| {
            (kind == SourceKind::PressureLocus)
                .then_some(c.ray_bearing)
                .flatten()
        })
        .unwrap_or_else(|| {
            if kind == SourceKind::PressureLocus {
                draw.angle(pos)
            } else {
                site.axis
            }
        });
    let (geometry, body, radius) = match kind {
        SourceKind::FireVein => {
            let geom = veins(g, site, bearing, site.reach * c.vein_reach, draw)?;
            (
                geom,
                SourceBody::FracturedRock {
                    warming_c: strength * 4.,
                    relict: site.spent,
                },
                site.reach * 0.35,
            )
        }
        SourceKind::FallenCore => {
            let mut coordinates = vec![Position::XY(pos)];
            for i in 0..9 {
                let d = draw.nth(i);
                let q = offset(
                    pos,
                    bearing + d.signed(pos) * 0.37,
                    site.reach * d.between(pos, [0.15, 2.8]),
                );
                if g.land(q)? {
                    coordinates.push(Position::XY(q));
                }
            }
            (
                Geometry::MultiPoint { coordinates },
                SourceBody::ImpactDebris {
                    stock_kg: strength * site.reach * 2.5,
                },
                site.reach * 0.18,
            )
        }
        SourceKind::PressureLocus => {
            let reach = site.reach * c.ray_reach;
            let (geometry, reflections) = rays(g, pos, bearing, reach, draw)?;
            (
                geometry,
                SourceBody::DeepWater {
                    pressure: strength,
                    reflections,
                },
                site.reach * 0.042,
            )
        }
        SourceKind::AuroraSupply => (
            point(pos),
            SourceBody::SkyDeposition {
                supply: site.suitability * strength * c.deposition,
            },
            site.reach,
        ),
        SourceKind::GreenwoodAquifer => (point(pos), SourceBody::AquiferPotential, site.reach),
        SourceKind::SaltBasin => (point(pos), SourceBody::ClosedBasinPotential, site.reach),
        _ => return Err("Source requires evidence from a later owner".into()),
    };
    Ok(Source {
        id,
        origin: pos,
        evidence: site.id,
        radius_m: radius.max(1.),
        body,
        geometry,
        pinned: false,
    })
}
fn competition(
    k: &dyn SpatialKernel,
    records: &[Source],
    site: &Site<'_>,
    width: Option<f64>,
) -> Result<bool, String> {
    for s in records.iter().filter(|s| s.body.kind() == site.kind) {
        let mut q = s.origin;
        if let Some(w) = width {
            q[0] += ((site.pos[0] - q[0]) / w).round() * w;
        }
        if s.evidence == site.id
            || k.distance(&point(q), &point(site.pos))? < s.radius_m.min(site.reach) * 0.8
        {
            return Ok(true);
        }
    }
    Ok(false)
}
fn adopt_pin(g: &Ground<'_>, s: &Source) -> Result<(), String> {
    if s.id == Id::NIL
        || s.evidence == Id::NIL
        || !s.radius_m.is_finite()
        || s.radius_m <= 0.
        || !s.origin.iter().all(|n| n.is_finite())
    {
        return Err("A pinned magical origin needs an identity, evidence, a finite location and positive reach".into());
    }
    let supported = match s.body {
        SourceBody::FracturedRock { warming_c, .. } => {
            warming_c.is_finite() && warming_c >= 0. && g.land(s.origin)?
        }
        SourceBody::ImpactDebris { stock_kg } => {
            stock_kg.is_finite() && stock_kg >= 0. && g.land(s.origin)?
        }
        SourceBody::DeepWater { pressure, .. } => {
            pressure.is_finite() && pressure >= 0. && g.height(s.origin)? < -750.
        }
        SourceBody::SkyDeposition { supply } => supply >= 0. && supply.is_finite(),
        SourceBody::AquiferPotential | SourceBody::ClosedBasinPotential => g.land(s.origin)?,
        SourceBody::ChargedIce { ice } => ice != Id::NIL,
        SourceBody::GroundwaterSpring { spring } => spring != Id::NIL,
        SourceBody::BrineDeposit { basin_or_burial } => basin_or_burial != Id::NIL,
        SourceBody::Tear { first, second } => {
            first != second && first != Id::NIL && second != Id::NIL
        }
        SourceBody::Maintained { community } => community != Id::NIL,
    };
    if supported {
        Ok(())
    } else {
        Err("The pinned magical origin conflicts with its required medium or evidence".into())
    }
}
pub(super) fn generate(
    k: &dyn SpatialKernel,
    t: &Terrain,
    seed: u64,
    c: &SourceControls,
    parent: Option<&MagicSources>,
) -> Result<MagicSources, String> {
    let world = t.coordinates();
    let area = t
        .footprint
        .as_ref()
        .map(as_geometry)
        .unwrap_or_else(|| rectangle(t.frame));
    let mask = k.prepare_area(&area)?;
    let coast = t.continents.index_for(k, world, t.frame)?;
    let ocean = if parent.is_none() {
        let shapes = t
            .continents
            .waters_in(k, world)?
            .into_iter()
            .filter(|w| w.open)
            .flat_map(|w| world.copies(&w.geometry))
            .collect::<Vec<_>>();
        k.union_all(&shapes)?
            .map(|x| k.prepare_area(&x))
            .transpose()?
    } else {
        None
    };
    let g = Ground {
        k,
        world,
        frame: t.frame,
        surface: t.evaluator(k)?,
        coast,
        ocean,
        mask,
        fidelity: t.sampling_metres.unwrap_or(1.),
    };
    let mut output = inherited(&g, t, &area, parent)?;
    for pin in &c.pins {
        adopt_pin(&g, pin)?;
        let mut pin = pin.clone();
        pin.pinned = true;
        output.records.retain(|s| s.id != pin.id);
        output.records.push(pin);
    }
    let sites = sites(&g, t, seed)?;
    resolve_requests(&g, &mut output, c, seed, &sites, parent.is_some())?;
    draw_origins(&g, &mut output, c, seed, sites, t)?;
    check_interference(&output, &c.pins, parent)?;
    Ok(output)
}
fn check_interference(
    output: &MagicSources,
    pins: &[Source],
    parent: Option<&MagicSources>,
) -> Result<(), String> {
    let domain = |id| {
        output
            .records
            .iter()
            .chain(parent.into_iter().flat_map(|p| p.records.iter()))
            .find(|s| s.id == id && !s.body.potential())
            .map(|s| s.body.kind().domain())
    };
    for s in pins {
        if let SourceBody::Tear { first, second } = s.body {
            if domain(first)
                .zip(domain(second))
                .is_none_or(|(a, b)| a == b)
            {
                return Err(
                    "A Veil origin requires evidence from two distinct active magical systems"
                        .into(),
                );
            }
        }
    }
    Ok(())
}
fn inherited(
    g: &Ground<'_>,
    t: &Terrain,
    area: &Geometry,
    parent: Option<&MagicSources>,
) -> Result<MagicSources, String> {
    let k = g.k;
    let world = g.world;
    let mut output = MagicSources {
        periodic_width: world.width(),
        ..Default::default()
    };
    if let Some(parent) = parent {
        for s in &parent.records {
            let mut source = s.clone();
            let support = k.bounds(&s.geometry)?;
            if let Some(w) = world.width() {
                let dx = ((t.frame.0 + t.frame.2 - support.0 - support.2) / (2. * w)).round() * w;
                source.geometry = translate(&source.geometry, dx);
                source.origin[0] += dx;
                if let SourceBody::DeepWater {
                    ref mut reflections,
                    ..
                } = source.body
                {
                    for p in reflections {
                        p[0] += dx;
                    }
                }
            }
            if k.distance(area, &source.geometry)? > source.radius_m {
                continue;
            }
            // Retain off-map source origins and path ends. Publication clips to the footprint;
            // forcing on either side of a shared boundary sees the same source.
            refine(g, &mut source, t)?;
            output.records.push(source);
        }
        output.notices = parent.notices.clone();
        output.bindings.extend(
            parent
                .bindings
                .iter()
                .filter(|b| output.records.iter().any(|s| s.id == b.source))
                .copied(),
        );
    } else if t.parent.is_some() {
        return Err("Refining magic sources needs the captured parent source product".into());
    }
    Ok(output)
}
fn resolve_requests(
    g: &Ground<'_>,
    output: &mut MagicSources,
    c: &SourceControls,
    seed: u64,
    sites: &[Site<'_>],
    regional: bool,
) -> Result<(), String> {
    for r in &c.requests {
        output.notices.retain(|n| n.request != r.id);
        output.bindings.retain(|b| b.request != r.id);
        if let Some(s) = matching_origin(g, &output.records, r)? {
            output.bindings.push(SourceBinding {
                request: r.id,
                source: s,
            });
            continue;
        }
        let mut closest = None;
        for site in sites
            .iter()
            .filter(|s| s.kind == r.kind && c.abundance(s.kind) > 0.)
        {
            if regional && site.kind == SourceKind::PressureLocus {
                continue;
            }
            let d = g.k.distance(&r.target, &point(site.pos))?;
            if (d <= r.within_m || !r.required) && closest.is_none_or(|(old, _)| d < old) {
                closest = Some((d, site));
            }
        }
        if let Some((distance, site)) = closest {
            let id = Id::v5(site.id, site.kind.rule().as_bytes());
            if let Some(s) = output.records.iter().find(|s| {
                s.evidence == site.id && s.body.kind() == r.kind && (s.pinned || regional)
            }) {
                output.bindings.push(SourceBinding {
                    request: r.id,
                    source: s.id,
                });
                continue;
            }
            output.records.retain(|s| s.id != id || s.pinned);
            output.records.push(realize(g, site, seed, c, Some(r))?);
            output.bindings.push(SourceBinding {
                request: r.id,
                source: r.id,
            });
            if distance > r.within_m {
                output.notices.push(SourceNotice {
                    request: r.id,
                    required: false,
                    reason: "Used the nearest supported medium outside the preferred radius".into(),
                });
            }
        } else {
            output.notices.push(SourceNotice {
                request: r.id,
                required: r.required,
                reason: format!(
                    "No eligible {} evidence in the requested support",
                    r.kind.rule()
                ),
            });
        }
    }
    Ok(())
}
fn matching_origin(
    g: &Ground<'_>,
    records: &[Source],
    r: &SourceRequest,
) -> Result<Option<Id>, String> {
    let mut nearest = None;
    for s in records.iter().filter(|s| s.body.kind() == r.kind) {
        let d = g.k.distance(&r.target, &point(s.origin))?;
        if d <= r.within_m && nearest.is_none_or(|(_, old)| d < old) {
            nearest = Some((s.id, d));
        }
    }
    Ok(nearest.map(|(id, _)| id))
}
fn draw_origins(
    g: &Ground<'_>,
    output: &mut MagicSources,
    c: &SourceControls,
    seed: u64,
    sites: Vec<Site<'_>>,
    t: &Terrain,
) -> Result<(), String> {
    for site in sites {
        // Deep-sea origins are founded only on worlds. Smaller inherited regions can reveal
        // geological, arid-basin, and high-altitude origins whose local feature evidence did
        // not exist at the parent scale.
        if t.parent.is_some() && {
            !matches!(
                site.kind,
                SourceKind::FireVein
                    | SourceKind::FallenCore
                    | SourceKind::GreenwoodAquifer
                    | SourceKind::SaltBasin
                    | SourceKind::AuroraSupply
            ) || t.parent.as_ref().is_some_and(|p| {
                p.structure.provinces.iter().any(|s| s.id == site.id)
                    || p.forms.forms.iter().any(|s| s.id == site.id)
            })
        } {
            continue;
        }
        let abundance = c.abundance(site.kind)
            * if site.kind == SourceKind::FallenCore {
                c.fallen_cores
            } else {
                1.
            };
        let chance = Chance::for_seed(seed, site.kind.rule()).about(&site.id.to_bytes());
        if !chance.happens(site.pos, abundance * site.suitability * (1. - c.rarity))
            || competition(g.k, &output.records, &site, g.world.width())?
        {
            continue;
        }
        output.records.push(realize(g, &site, seed, c, None)?);
    }
    Ok(())
}

fn refine(g: &Ground<'_>, s: &mut Source, t: &Terrain) -> Result<(), String> {
    if s.pinned {
        return Ok(());
    }
    // Derive detail continuously from the map's physical span relative to the source radius.
    // Neighbouring selections at the same physical scale see identical conduits because the
    // draw depends only on source identity and physical scale octave, not child lineage.
    let frame_span = span(t.frame);
    let scale_ratio = (frame_span / (s.radius_m * 4.).max(1.)).clamp(0.04, 1.0);
    let scale_octave = (-scale_ratio.log2()).round().max(0.) as i32;
    let draw = Chance::named(scale_octave, "smaller mineral conduits").about(&s.id.to_bytes());
    if let (SourceBody::ImpactDebris { .. }, Geometry::MultiPoint { coordinates }) =
        (&s.body, &mut s.geometry)
    {
        let relative = (0.45 * scale_ratio.powf(0.65)).clamp(0.05, 0.42);
        // The root and parent fan retain their positions. Finer maps resolve closer fragments.
        for i in 0..6 {
            let d = draw.nth(i);
            let fragment = offset(
                s.origin,
                d.angle([0., 0.]),
                relative * s.radius_m * d.unit([1., 0.]),
            );
            let p = Position::XY(fragment);
            if g.mask.covers(&point(fragment))? && g.land(fragment)? && !coordinates.contains(&p) {
                coordinates.push(p);
            }
        }
    }
    if let (SourceBody::FracturedRock { .. }, Geometry::MultiLineString { coordinates }) =
        (&s.body, &mut s.geometry)
    {
        let Some(axis) = coordinates.first().cloned() else {
            return Ok(());
        };
        if axis.len() < 2 {
            return Ok(());
        }
        let anchor_idx =
            ((axis.len() - 1) * ((scale_octave as usize % 3) + 1) / 4).min(axis.len() - 2);
        let a = xy(axis[anchor_idx]);
        let b = xy(axis[anchor_idx + 1]);
        let anchor = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let sign = if scale_octave % 2 == 0 { 1. } else { -1. };
        let bearing = (b[1] - a[1]).atan2(b[0] - a[0]) + sign * draw.between(anchor, [0.4, 1.1]);
        let reach = (0.42 * scale_ratio.powf(0.65)).clamp(0.05, 0.40) * s.radius_m;
        let tip = offset(anchor, bearing, reach);
        if g.land(tip)? && g.land(anchor)? {
            let path = vec![Position::XY(anchor), Position::XY(tip)];
            if !coordinates.contains(&path) {
                coordinates.push(path);
            }
        }
    }
    Ok(())
}
