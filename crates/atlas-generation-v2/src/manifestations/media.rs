use super::construction::Space;
use super::*;
use crate::{chance::Chance, hydrology::OutletKind, magic_foundations::SourceBody};
use atlas_map::{spatial::BoundsIndex, Bounds};

struct WaterCarriers {
    reaches: BoundsIndex,
    springs: BoundsIndex,
    lakes: BoundsIndex,
    spring_ids: Vec<usize>,
    downstream: BTreeMap<Id, usize>,
}
impl WaterCarriers {
    fn new(k: &dyn SpatialKernel, water: &WaterNetwork) -> Result<Self, String> {
        let mut c = Self {
            reaches: Default::default(),
            springs: Default::default(),
            lakes: Default::default(),
            spring_ids: vec![],
            downstream: Default::default(),
        };
        for (n, r) in water.reaches.iter().enumerate() {
            c.reaches.push(k.bounds(&r.geometry)?);
            c.downstream.insert(r.id, n);
        }
        for (n, f) in water
            .landforms
            .iter()
            .enumerate()
            .filter(|(_, f)| f.kind == "spring")
        {
            c.springs.push(k.bounds(&f.geometry)?);
            c.spring_ids.push(n);
        }
        for lake in &water.lakes {
            c.lakes.push(k.bounds(&lake.geometry)?);
        }
        Ok(c)
    }
}
fn window(k: &dyn SpatialKernel, g: &Geometry, r: f64) -> Result<Bounds, String> {
    let Bounds(w, s, e, n) = k.bounds(g)?;
    Ok(Bounds(w - r, s - r, e + r, n + r))
}
fn line(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}
fn bind(
    out: &mut Manifestations,
    src: &Source,
    body: SourceBody,
    carrier: Id,
    origin: Point,
    geometry: &Geometry,
) {
    if out
        .supports
        .iter()
        .any(|s| s.source == src.id && s.carrier == carrier)
        && !out.bindings.iter().any(|s| s.id == src.id)
    {
        out.bindings.push(Source {
            body,
            origin,
            geometry: geometry.clone(),
            ..src.clone()
        });
    }
}
pub(super) fn realize(
    s: &Space<'_>,
    i: &Inputs<'_>,
    out: &mut Manifestations,
) -> Result<(), String> {
    let carriers = WaterCarriers::new(s.k, i.water)?;
    for src in &i.sources.records {
        let domain = match src.body {
            SourceBody::FracturedRock { .. } | SourceBody::ImpactDebris { .. } => Domain::Fire,
            SourceBody::SkyDeposition { .. } | SourceBody::ChargedIce { .. } => Domain::Aurora,
            SourceBody::DeepWater { .. } => Domain::Pressure,
            SourceBody::AquiferPotential | SourceBody::GroundwaterSpring { .. } => {
                Domain::Greenwood
            }
            SourceBody::ClosedBasinPotential | SourceBody::BrineDeposit { .. } => Domain::Salt,
            SourceBody::Tear { .. } | SourceBody::Maintained { .. } => continue,
        };
        let ctrl = s.c.control(domain);
        if !ctrl.enabled || ctrl.strength == 0. {
            continue;
        }
        let draw = Chance::for_seed(s.seed, "magical landscape margins").about(&src.id.to_bytes());
        let r = (src.radius_m * ctrl.extent * draw.between(src.origin, [0.8, 1.2])).max(0.1);
        match domain {
            Domain::Fire => fire(s, i, out, src, r, &carriers)?,
            Domain::Aurora => aurora(s, i, out, src, r)?,
            Domain::Pressure => pressure(s, i, out, src, r)?,
            Domain::Greenwood => greenwood(s, i, out, src, r, &carriers)?,
            Domain::Salt => salt(s, i, out, src, r, &carriers)?,
            _ => (),
        }
    }
    Ok(())
}
fn fire(
    s: &Space<'_>,
    i: &Inputs<'_>,
    out: &mut Manifestations,
    src: &Source,
    r: f64,
    c: &WaterCarriers,
) -> Result<(), String> {
    use Landscape::*;
    let (kind, amount, river) = match src.body {
        SourceBody::FracturedRock {
            warming_c,
            relict: false,
        } => (ActiveVein, warming_c / 4., Some(WarmRiver)),
        SourceBody::FracturedRock { relict: true, .. } => (SpentVein, 0.3, None),
        SourceBody::ImpactDebris { stock_kg } => (
            FallenDebris,
            (stock_kg / 500.).ln_1p() / 4.,
            Some(CoreGravel),
        ),
        _ => return Ok(()),
    };
    let Some(support) = area(s.k, &src.geometry, r)? else {
        return Ok(());
    };
    let dry = s.land.cut(s.k, support, true)?;
    s.push(out, kind, src.id, src.evidence, dry, r, amount)?;
    let Some(kind) = river else { return Ok(()) };
    let mut seen = std::collections::BTreeSet::new();
    for start in c.reaches.query(window(s.k, &src.geometry, r)?) {
        if s.k
            .distance(&i.water.reaches[start].geometry, &src.geometry)?
            > r
        {
            continue;
        }
        let mut next = Some(start);
        let mut distance = 0.;
        while let Some(n) = next {
            let reach = &i.water.reaches[n];
            if !seen.insert(reach.id) || distance > r * 7. {
                break;
            }
            let width = (reach.width_m * 3.).max(r * 0.1);
            s.push(
                out,
                kind,
                src.id,
                reach.id,
                area(s.k, &reach.geometry, width)?,
                width,
                amount / (1. + distance / r),
            )?;
            distance += s.k.length(&reach.geometry)?;
            next = reach
                .downstream
                .and_then(|id| c.downstream.get(&id).copied());
        }
    }
    Ok(())
}
fn aurora(
    s: &Space<'_>,
    i: &Inputs<'_>,
    out: &mut Manifestations,
    src: &Source,
    r: f64,
) -> Result<(), String> {
    for binding in i.ice.aurora.iter().filter(|a| a.source == src.id) {
        if matches!(src.body,SourceBody::ChargedIce{ice} if ice!=binding.ice) {
            continue;
        }
        let Some(ice) = i.ice.records.iter().find(|f| f.id == binding.ice) else {
            continue;
        };
        let kind = if ice.kind == "relict-icefield" {
            Landscape::RelictColdValley
        } else {
            Landscape::ChargedIce
        };
        let g = area(s.k, &ice.geometry, 0.)?;
        s.push(out, kind, src.id, ice.id, g.clone(), r, binding.charge)?;
        bind(
            out,
            src,
            SourceBody::ChargedIce { ice: ice.id },
            ice.id,
            binding.point,
            &ice.geometry,
        );
        if let Some(g) = g {
            if let Some(outer) = area(s.k, &g, r * 0.09)? {
                if let Some(strip) = overlay(s.k, &outer, &g, Overlay::Difference)? {
                    let dry = s.land.cut(s.k, strip, true)?;
                    s.push(
                        out,
                        Landscape::ThawStrip,
                        src.id,
                        ice.id,
                        dry,
                        r * 0.09,
                        binding.charge * 0.6,
                    )?;
                }
            }
        }
    }
    Ok(())
}
fn pressure(
    s: &Space<'_>,
    i: &Inputs<'_>,
    out: &mut Manifestations,
    src: &Source,
    r: f64,
) -> Result<(), String> {
    let SourceBody::DeepWater {
        pressure,
        ref reflections,
    } = src.body
    else {
        return Ok(());
    };
    let Some(g) = area(s.k, &src.geometry, r)? else {
        return Ok(());
    };
    s.push(
        out,
        Landscape::DeepRay,
        src.id,
        src.evidence,
        s.land.cut(s.k, g, false)?,
        r,
        pressure,
    )?;
    for (n, p) in reflections.iter().enumerate() {
        let carrier = Id::v5(src.id, &n.to_le_bytes());
        let Some(g) = area(s.k, &point(*p), r * 1.8)? else {
            continue;
        };
        let exposure = i.ocean.sample(*p).map_or(0.45, |v| v.exposure);
        s.push(
            out,
            Landscape::CrushShore,
            src.id,
            carrier,
            s.land.cut(s.k, g, true)?,
            r,
            pressure * (0.4 + 0.6 * exposure),
        )?;
    }
    for route in i
        .ocean
        .routes
        .iter()
        .filter(|q| q.pressure_source == Some(src.id))
    {
        let g = area(s.k, &line(&route.points), route.width_metres.max(1.) * 0.5)?;
        if let Some(g) = g {
            s.push(
                out,
                Landscape::ShelteredWake,
                src.id,
                route.id,
                s.land.cut(s.k, g, false)?,
                route.width_metres,
                route.strength,
            )?;
        }
    }
    for storm in i.ocean.storms.iter().filter(|x| x.source == src.id) {
        s.push(
            out,
            Landscape::StormTrack,
            src.id,
            storm.id,
            area(s.k, &line(&storm.points), storm.width_metres * 0.5)?,
            storm.width_metres,
            pressure,
        )?;
    }
    Ok(())
}
fn greenwood(
    s: &Space<'_>,
    i: &Inputs<'_>,
    out: &mut Manifestations,
    src: &Source,
    r: f64,
    c: &WaterCarriers,
) -> Result<(), String> {
    for index in c.springs.query(window(s.k, &src.geometry, r)?) {
        let f = &i.water.landforms[c.spring_ids[index]];
        if matches!(src.body,SourceBody::GroundwaterSpring{spring} if spring!=f.id) {
            continue;
        }
        if s.k.distance(&src.geometry, &f.geometry)? > r {
            continue;
        }
        let p = center(s.k, &f.geometry)?;
        let Some(t) = i.thermal.sample(p) else {
            continue;
        };
        let Some(m) = i.moisture.sample(p) else {
            continue;
        };
        if t.summer_c() < 2. {
            continue;
        }
        let kind = if m.aridity > 0.65 {
            Landscape::OasisChain
        } else {
            Landscape::Springwood
        };
        let reach = c.downstream.get(&f.cause).map(|&n| &i.water.reaches[n]);
        let guide = reach.map_or(&f.geometry, |q| &q.geometry);
        let width = (r * (0.04 + 0.11 * (1. - m.aridity))).max(2.);
        let (Some(corridor), Some(aquifer)) =
            (area(s.k, guide, width)?, area(s.k, &f.geometry, r * 0.8)?)
        else {
            continue;
        };
        let Some(rooted) = overlay(s.k, &corridor, &aquifer, Overlay::Intersection)? else {
            continue;
        };
        let Some(dry) = s.land.cut(s.k, rooted, true)? else {
            continue;
        };
        let shape = s.frozen.cut(s.k, dry, false)?;
        s.push(
            out,
            kind,
            src.id,
            f.id,
            shape,
            width,
            0.45 + 0.45 * (1. - m.aridity),
        )?;
        bind(
            out,
            src,
            SourceBody::GroundwaterSpring { spring: f.id },
            f.id,
            p,
            &f.geometry,
        );
    }
    Ok(())
}
fn salt(
    s: &Space<'_>,
    i: &Inputs<'_>,
    out: &mut Manifestations,
    src: &Source,
    r: f64,
    c: &WaterCarriers,
) -> Result<(), String> {
    for index in c.lakes.query(window(s.k, &src.geometry, r)?) {
        let lake = &i.water.lakes[index];
        if matches!(src.body,SourceBody::BrineDeposit{basin_or_burial} if basin_or_burial!=lake.id)
        {
            continue;
        }
        if !lake.saline
            || lake.outlet.kind != OutletKind::ClosedBasin
            || s.k.distance(&src.geometry, &lake.geometry)? > r
        {
            continue;
        }
        let p = center(s.k, &lake.geometry)?;
        let Some(m) = i.moisture.sample(p) else {
            continue;
        };
        if m.aridity < 0.3 {
            continue;
        }
        let Some(outer) = area(s.k, &lake.geometry, r * 0.2)? else {
            continue;
        };
        let Some(pan) = overlay(s.k, &outer, &lake.geometry, Overlay::Difference)? else {
            continue;
        };
        let pan = s.land.cut(s.k, pan, true)?;
        s.push(
            out,
            Landscape::SaltPan,
            src.id,
            lake.id,
            pan.clone(),
            r * 0.2,
            m.aridity,
        )?;
        if m.aridity > 0.6 {
            if let Some(pan) = pan {
                let glass =
                    s.k.buffer(&pan, -r * 0.035)?
                        .and_then(atlas_map::regions::polygon);
                s.push(
                    out,
                    Landscape::GlassFlat,
                    src.id,
                    lake.id,
                    glass,
                    r * 0.1,
                    m.aridity,
                )?;
            }
        }
        if let Some(w) = i.wind.sample(p) {
            let end = [p[0] + r * w.vector[0], p[1] + r * w.vector[1]];
            let dust = dust(s, lake, [p, end], r)?;
            s.push(
                out,
                Landscape::BrineDust,
                src.id,
                lake.id,
                dust,
                r * 0.065,
                m.aridity * 0.65,
            )?;
        }
        bind(
            out,
            src,
            SourceBody::BrineDeposit {
                basin_or_burial: lake.id,
            },
            lake.id,
            p,
            &lake.geometry,
        );
    }
    Ok(())
}
fn dust(
    s: &Space<'_>,
    lake: &crate::hydrology::Lake,
    ends: [Point; 2],
    r: f64,
) -> Result<Option<Geometry>, String> {
    if ends[0] == ends[1] {
        return Ok(None);
    }
    let Some(g) = area(s.k, &line(&ends), r * 0.065)? else {
        return Ok(None);
    };
    let Some(dust) = overlay(s.k, &g, &lake.geometry, Overlay::Difference)? else {
        return Ok(None);
    };
    s.land.cut(s.k, dust, true)
}
