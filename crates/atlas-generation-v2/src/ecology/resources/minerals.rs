//! Mineral districts, each placed where the setting that made it lies and shaped as the
//! catalogue says its commodity's districts are: a belt along the arc, fold or fault that
//! carried its fluids; a field about a shield's or a range's core, a volcano or a craft's
//! landscape; the floor of a basin or a pan. Each setting has one chance at a system,
//! with a long-tailed richness, so most come to nothing and a few are rich; the
//! commodity is drawn among those the catalogue says the setting carries. Heavy, hard
//! commodities wash down the rivers that drain their districts into placers, and a
//! refined map adds the lenses inside the districts its parent fixed.
use super::formation::{Formation, Record, Site};
use super::*;
use crate::forming::{corridor, halo, level, reach, Contour, Network, Way};
use crate::landforms::Shape;
use atlas_catalogue::Closed;
use atlas_map::spatial::Overlay;
use atlas_materials::{District, Setting};

/// The richness at which a district reaches its full size; richer still raises only its
/// grade.
const FULL: f64 = 3.;
/// A full belt district's reach either way along its structure and its half width, as
/// shares of its setting's length.
const BELT: (f64, f64) = (0.25, 0.04);
/// A full field district's reach from its heart, as a share of its setting's breadth.
const FIELD: f64 = 0.3;
/// The share of a basin's height, from its floor, a floor district holds.
const FLOOR: f64 = 0.4;
/// Readings of a basin's ground taken to find its floor and rim heights.
const FLOOR_READINGS: usize = 400;
/// The settings, in the order they form.
pub(super) const SETTINGS: [Setting; 9] = [
    Setting::VolcanicArc,
    Setting::FoldBelt,
    Setting::FaultCorridor,
    Setting::ShieldCore,
    Setting::MetamorphicCore,
    Setting::SedimentaryBasin,
    Setting::ClosedBasin,
    Setting::ActiveVolcano,
    Setting::CraftLandscape,
];

/// The systems one kind of geological setting forms.
pub(super) struct Systems(pub Setting);
impl Formation for Systems {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        sites(w, self.0)
    }
    fn richness(&self, w: &Formations<'_>, site: &mut Site) -> f64 {
        let draw = w.draw(site.cause, ResourceKind::MineralVein);
        site.commodity = self.0.commodity(draw.unit([1., 1.]));
        if site.commodity.is_none() {
            return 0.;
        }
        // Salt pans, stirring volcanoes and craft landscapes always yield: their cause
        // is the yield. Rock systems draw their long-tailed chance.
        match self.0 {
            Setting::ClosedBasin | Setting::ActiveVolcano | Setting::CraftLandscape => 1.,
            _ => w.fertility(site.cause, ResourceKind::MineralVein),
        }
    }
    fn shape(
        &self,
        w: &Formations<'_>,
        site: &Site,
        richness: f64,
    ) -> Result<Option<Geometry>, String> {
        let k = w.d.k;
        let full = (richness / FULL).min(1.);
        let district = site
            .commodity
            .map_or(District::Field, |c| c.item().district);
        let edge = w.edge("mineral districts");
        let b = w.d.frame;
        let g = match (district, &site.line) {
            (District::Belt, Some(line)) => {
                let along = w
                    .draw(site.cause, ResourceKind::MineralVein)
                    .between([3., 0.], [0.2, 0.8]);
                let centre = crate::spatial::xy(k.line_at(line, along)?);
                let width = BELT.1 * site.size_m * full;
                let reach_m = BELT.0 * site.size_m * full;
                let h_margin = reach_m + edge.pull_m;
                if centre[0] + h_margin < b.0
                    || b.2 < centre[0] - h_margin
                    || centre[1] + h_margin < b.1
                    || b.3 < centre[1] - h_margin
                {
                    None
                } else {
                    let c_margin = width + edge.pull_m;
                    let local_line = k.clip_by_rect(
                        line,
                        Bounds(
                            b.0 - c_margin,
                            b.1 - c_margin,
                            b.2 + c_margin,
                            b.3 + c_margin,
                        ),
                    )?;
                    let c_edge = crate::forming::Edge {
                        mesh_m: edge.mesh_m.max(width * 0.25),
                        ..edge
                    };
                    let band = match local_line {
                        Some(ref ll) => corridor(k, ll, &|_, _| width, &c_edge)?,
                        None => None,
                    };
                    let h_edge = crate::forming::Edge {
                        mesh_m: edge.mesh_m.max(reach_m / 64.),
                        ..edge
                    };
                    let near = halo(k, centre, &|_| reach_m, &h_edge)?;
                    match (band, near) {
                        (Some(b), Some(n)) => k
                            .overlay(&b, &n, Overlay::Intersection)?
                            .and_then(atlas_map::regions::polygon),
                        _ => None,
                    }
                }
            }
            (District::Floor, _) if self.0 == Setting::ClosedBasin => Some(site.ground.clone()),
            (District::Floor, _) => {
                let local_ground = k
                    .overlay(&site.ground, &w.d.outline, Overlay::Intersection)?
                    .and_then(atlas_map::regions::polygon);
                match local_ground {
                    Some(lg) => floor(w, &lg)?,
                    None => None,
                }
            }
            _ => {
                let reach_m = FIELD * site.size_m * full;
                let margin = reach_m + edge.pull_m;
                if site.at[0] + margin < b.0
                    || b.2 < site.at[0] - margin
                    || site.at[1] + margin < b.1
                    || b.3 < site.at[1] - margin
                {
                    None
                } else {
                    let h_edge = crate::forming::Edge {
                        mesh_m: edge.mesh_m.max(reach_m / 64.),
                        ..edge
                    };
                    halo(k, site.at, &|_| reach_m, &h_edge)?
                }
            }
        };
        Ok(match g {
            Some(g) => k
                .overlay(&g, &site.ground, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon),
            None => None,
        })
    }
    fn record(&self, w: &Formations<'_>, site: &Site, richness: f64) -> Record {
        let commodity = site.commodity;
        let kind = match commodity {
            Some(Commodity::Heat) => ResourceKind::Geothermal,
            Some(Commodity::Salt) => ResourceKind::Evaporite,
            Some(Commodity::Arcane) => ResourceKind::MagicalDeposit,
            _ => ResourceKind::MineralVein,
        };
        let draw = w.draw(site.cause, kind);
        Record {
            kind,
            source: Id::v5(site.cause, class_name(kind).as_bytes()),
            grade: (richness / FULL).min(1.) * draw.between([5., 0.], [0.6, 1.]),
            commodity,
            species: None,
            drawn: true,
        }
    }
}

/// A place a system of some setting can arise: its cause, ground, structure line, heart
/// and breadth.
struct Found {
    cause: Id,
    ground: Geometry,
    line: Option<Geometry>,
    at: Point,
    size_m: f64,
}
/// Where systems of `setting` can arise on this map.
fn sites(w: &Formations<'_>, setting: Setting) -> Result<Vec<Site>, String> {
    let found = match setting {
        Setting::VolcanicArc => arcs(w)?,
        Setting::FoldBelt => fold_belts(w)?,
        Setting::FaultCorridor => fault_corridors(w)?,
        Setting::ShieldCore => cores(w, Crust::Shield)?,
        Setting::MetamorphicCore => cores(w, Crust::Metamorphic)?,
        Setting::SedimentaryBasin => basins(w)?,
        Setting::ClosedBasin => pans(w)?,
        Setting::ActiveVolcano => volcanoes(w)?,
        Setting::CraftLandscape => crafts(w)?,
    };
    let k = w.d.k;
    let b = w.d.frame;
    let mut sites = Vec::with_capacity(found.len());
    for f in found {
        let fb = k.bounds(&f.ground)?;
        if fb.2 < b.0 || b.2 < fb.0 || fb.3 < b.1 || b.3 < fb.1 {
            continue;
        }
        sites.push(Site {
            cause: f.cause,
            ground: f.ground,
            line: f.line,
            at: f.at,
            size_m: f.size_m,
            strength: 1.,
            width_m: 0.,
            setting: Some(setting),
            commodity: None,
        });
    }
    Ok(sites)
}
/// The volcanic arcs: each belt's axis and the ground within its width.
fn arcs(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let frame = w.d.frame;
    let mut out = vec![];
    for b in &w.d.terrain.structure.belts {
        if b.kind != crate::structure::BeltKind::VolcanicArc || b.axis.len() < 2 {
            continue;
        }
        let line = Geometry::LineString {
            coordinates: b.axis.iter().map(|&p| Position::XY(p)).collect(),
        };
        let lb = k.bounds(&line)?;
        if lb.2 + b.width < frame.0
            || frame.2 < lb.0 - b.width
            || lb.3 + b.width < frame.1
            || frame.3 < lb.1 - b.width
        {
            continue;
        }
        let Some(ground) = k.buffer(&line, b.width)? else {
            continue;
        };
        out.push(Found {
            cause: b.id,
            ground,
            at: crate::spatial::xy(k.line_at(&line, 0.5)?),
            size_m: k.length(&line)?,
            line: Some(line),
        });
    }
    Ok(out)
}
/// The fold belts: each range's or fold belt's crests and the ground within its width.
fn fold_belts(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let frame = w.d.frame;
    let mut out = vec![];
    for f in &w.d.terrain.forms.forms {
        if !matches!(f.kind, Shape::Range | Shape::FoldBelt | Shape::FaultBlocks) {
            continue;
        }
        let line = f.geometry();
        let lb = k.bounds(&line)?;
        if lb.2 + f.width < frame.0
            || frame.2 < lb.0 - f.width
            || lb.3 + f.width < frame.1
            || frame.3 < lb.1 - f.width
        {
            continue;
        }
        let Some(ground) = k.buffer(&line, f.width)? else {
            continue;
        };
        out.push(Found {
            cause: f.id,
            ground,
            line: Some(line),
            at: f.center,
            size_m: f.length,
        });
    }
    Ok(out)
}
/// The fault corridors: each land province's corridors, its ground the province.
fn fault_corridors(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let frame = w.d.frame;
    let mut out = vec![];
    for p in &w.d.terrain.structure.provinces {
        if p.crust.item().marine || p.corridors.edges.is_empty() {
            continue;
        }
        let pb = k.bounds(&p.geometry)?;
        if pb.2 < frame.0 || frame.2 < pb.0 || pb.3 < frame.1 || frame.3 < pb.1 {
            continue;
        }
        let segment = |e: &crate::spatial::Edge<crate::structure::Corridor>| {
            vec![
                Position::XY(p.corridors.nodes[&e.from]),
                Position::XY(p.corridors.nodes[&e.to]),
            ]
        };
        out.push(Found {
            cause: p.id,
            ground: p.geometry.clone(),
            line: Some(Geometry::MultiLineString {
                coordinates: p.corridors.edges.iter().map(segment).collect(),
            }),
            at: p.center,
            size_m: p.length,
        });
    }
    Ok(out)
}
/// The provinces of one crust, each about its heart.
fn cores(w: &Formations<'_>, crust: Crust) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let frame = w.d.frame;
    let mut out = vec![];
    for p in
        w.d.terrain
            .structure
            .provinces
            .iter()
            .filter(|p| p.crust == crust)
    {
        let pb = k.bounds(&p.geometry)?;
        if pb.2 < frame.0 || frame.2 < pb.0 || pb.3 < frame.1 || frame.3 < pb.1 {
            continue;
        }
        out.push(Found {
            cause: p.id,
            ground: p.geometry.clone(),
            line: None,
            at: crate::spatial::xy(k.interior_position(&p.geometry)?),
            size_m: p.length,
        });
    }
    Ok(out)
}
/// The basins on sedimentary rock.
fn basins(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let frame = w.d.frame;
    let sedimentary: Vec<&Geometry> =
        w.d.terrain
            .structure
            .provinces
            .iter()
            .filter(|p| p.crust == Crust::Sedimentary)
            .map(|p| &p.geometry)
            .collect();
    let mut out = vec![];
    for f in
        w.d.terrain
            .forms
            .forms
            .iter()
            .filter(|f| f.kind == Shape::Basin)
    {
        let ground = f.geometry();
        let fb = k.bounds(&ground)?;
        if fb.2 < frame.0 || frame.2 < fb.0 || fb.3 < frame.1 || frame.3 < fb.1 {
            continue;
        }
        let mut on = false;
        for g in &sedimentary {
            on |= k.covers_points(g, &[Position::XY(f.center)])?[0];
        }
        if on {
            out.push(Found {
                cause: f.id,
                ground,
                line: None,
                at: f.center,
                size_m: f.length,
            });
        }
    }
    Ok(out)
}
/// The salt pans and old lake beds hydrology placed.
fn pans(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let mut out = vec![];
    for b in &w.natural.bodies {
        if matches!(b.kind, BodyKind::SaltPan | BodyKind::LakeBed) {
            out.push(Found {
                cause: b.cause,
                ground: b.geometry.clone(),
                line: None,
                at: crate::spatial::xy(k.interior_position(&b.geometry)?),
                size_m: (b.area_km2 * 1e6).sqrt(),
            });
        }
    }
    Ok(out)
}
/// The volcanoes that still stir, each with the ground within its width.
fn volcanoes(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let frame = w.d.frame;
    let mut out = vec![];
    for f in &w.d.terrain.forms.forms {
        let volcano = matches!(
            f.kind,
            Shape::Volcano | Shape::Caldera | Shape::ShieldVolcano | Shape::CinderCone
        );
        if !volcano || f.extinct() {
            continue;
        }
        let geom = f.geometry();
        let fb = k.bounds(&geom)?;
        if fb.2 + f.width < frame.0
            || frame.2 < fb.0 - f.width
            || fb.3 + f.width < frame.1
            || frame.3 < fb.1 - f.width
        {
            continue;
        }
        let Some(ground) = k.buffer(&geom, f.width)? else {
            continue;
        };
        out.push(Found {
            cause: f.id,
            ground,
            line: None,
            at: f.center,
            size_m: f.width,
        });
    }
    Ok(out)
}
/// The fire and aurora crafts' landscapes.
fn crafts(w: &Formations<'_>) -> Result<Vec<Found>, String> {
    let k = w.d.k;
    let mut out = vec![];
    for s in w.d.supports(&[SupportKind::Fire, SupportKind::Aurora]) {
        if let g @ (Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }) = &s.geometry {
            out.push(Found {
                cause: s.id,
                ground: g.clone(),
                line: None,
                at: crate::spatial::xy(k.interior_position(g)?),
                size_m: k.area(g)?.sqrt(),
            });
        }
    }
    Ok(out)
}
/// A basin's floor: its ground below the lower `FLOOR` share of its height, floor to rim.
fn floor(w: &Formations<'_>, ground: &Geometry) -> Result<Option<Geometry>, String> {
    let k = w.d.k;
    let terrain = w.d.terrain.evaluator(k)?;
    let mesh_m = w.d.fidelity();
    let height = |p: Point| terrain.height(p, w.d.detail_map().at(p));
    let b = k.bounds(ground)?;
    let side = (FLOOR_READINGS as f64).sqrt() as usize;
    let mut heights = vec![];
    for i in 0..side {
        for j in 0..side {
            let p = [
                b.0 + (b.2 - b.0) * (i as f64 + 0.5) / side as f64,
                b.1 + (b.3 - b.1) * (j as f64 + 0.5) / side as f64,
            ];
            if k.covers_points(ground, &[Position::XY(p)])?[0] {
                heights.push(height(p)?);
            }
        }
    }
    let (low, high) = heights
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &v| {
            (l.min(v), h.max(v))
        });
    if !low.is_finite() {
        return Ok(None);
    }
    let contour = Contour {
        level: low + FLOOR * (high - low),
        above: false,
        mesh_m,
    };
    level(k, ground, &height, contour, &w.edge("basin floors"))
}

/// Placers: below each district of a heavy commodity, the reaches of the river that
/// drains it, for as far as the catalogue says its grains travel, as wide as the river's
/// bars or the map's terrain reading, whichever is wider.
pub(super) struct Placers;
impl Formation for Placers {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        let k = w.d.k;
        let mut out = vec![];
        let rivers: Vec<&Support> = w.d.supports(&[SupportKind::River]).collect();
        let courses: Vec<Geometry> = rivers.iter().map(|r| r.geometry.clone()).collect();
        let index = k.index(&courses)?;
        let terrain = w.d.terrain.evaluator(k)?;
        for s in &w.found {
            let Some(travel_km) = s.commodity.and_then(|c| c.item().placer_km) else {
                continue;
            };
            if s.kind != ResourceKind::MineralVein {
                continue;
            }
            // The district's water runs down to the nearest river whose water lies below
            // its ground; the grains travel the catalogue's distance in all, to the river
            // and on down it.
            let heart = crate::spatial::xy(k.interior_position(&s.geometry)?);
            let ground_m = terrain.height(heart, w.d.fidelity())?;
            let travel_m = travel_km * 1e3;
            let [x, y] = heart;
            let around = Bounds(x - travel_m, y - travel_m, x + travel_m, y + travel_m);
            let below = |i: usize| rivers[i].level_m.is_none_or(|l| l < ground_m);
            let drains = index
                .distances(around, Position::XY(heart))?
                .into_iter()
                .filter(|&(i, d)| d < travel_m && below(i))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((i, to_river_m)) = drains else {
                continue;
            };
            let river = rivers[i];
            let [on, _] = k.nearest_points(
                &river.geometry,
                &Geometry::Point {
                    coordinates: Position::XY(heart),
                },
            )?;
            out.push(Site {
                cause: Id::v5(s.source, &river.id.to_bytes()),
                ground: s.geometry.clone(),
                line: Some(river.geometry.clone()),
                at: crate::spatial::xy(on),
                size_m: travel_m - to_river_m,
                strength: s.grade,
                width_m: river.width_m,
                setting: None,
                commodity: s.commodity,
            });
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, site: &mut Site) -> f64 {
        site.strength
    }
    fn shape(&self, w: &Formations<'_>, site: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let k = w.d.k;
        let rivers: Vec<&Support> = w.d.supports(&[SupportKind::River]).collect();
        let lines: Vec<Vec<Point>> = rivers
            .iter()
            .map(|r| {
                crate::spatial::trace_paths(&r.geometry)
                    .into_iter()
                    .flatten()
                    .map(crate::spatial::xy)
                    .collect()
            })
            .collect();
        let next: Vec<Option<usize>> = rivers
            .iter()
            .map(|r| {
                r.downstream
                    .and_then(|d| rivers.iter().position(|x| x.id == d))
            })
            .collect();
        let net = Network {
            lines: &lines,
            next: &next,
        };
        let paths = reach(&net, site.at, site.size_m, Way::Down, w.d.fidelity());
        if paths.is_empty() {
            return Ok(None);
        }
        let reached = Geometry::MultiLineString {
            coordinates: paths
                .into_iter()
                .map(|p| p.into_iter().map(Position::XY).collect())
                .collect(),
        };
        let half = (PLACER_BARS * site.width_m).max(w.d.fidelity());
        corridor(
            k,
            &reached,
            &|_, along| half * (1. - 0.5 * (along / site.size_m).min(1.)),
            &w.edge("placers"),
        )
    }
    fn record(&self, _: &Formations<'_>, site: &Site, richness: f64) -> Record {
        Record {
            kind: ResourceKind::Placer,
            source: site.cause,
            grade: (richness * PLACER_GRADE).min(1.),
            commodity: site.commodity,
            species: None,
            drawn: true,
        }
    }
}
/// How wide a river's bars and benches are, in its own widths either side.
const PLACER_BARS: f64 = 1.5;
/// A placer's grade against its district's: the river sorts and thins what it carries.
const PLACER_GRADE: f64 = 0.5;

/// A refined map's lenses: inside each district it holds, as many lenses as the district's
/// grade earns, each where its structure runs or about its heart, of the map's least
/// size; none on a world, which shows districts only.
pub(super) struct Lenses;
impl Formation for Lenses {
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String> {
        if w.d.detail == Detail::World {
            return Ok(vec![]);
        }
        let k = w.d.k;
        let mut out = vec![];
        for s in w
            .found
            .iter()
            .filter(|s| s.kind == ResourceKind::MineralVein && s.drawn)
        {
            // The clustering control gathers more lenses into each district.
            let n = (s.grade * LENSES * (0.5 + w.c.clustering)).ceil() as usize;
            let draw = w.draw(s.source, ResourceKind::MineralVein);
            let b = k.bounds(&s.geometry)?;
            for t in 0..n * 8 {
                if out
                    .iter()
                    .filter(|o: &&Site| o.ground == s.geometry)
                    .count()
                    >= n
                {
                    break;
                }
                let p = [
                    b.0 + (b.2 - b.0) * draw.unit([t as f64, 7.]),
                    b.1 + (b.3 - b.1) * draw.unit([t as f64, 8.]),
                ];
                if k.covers_points(&s.geometry, &[Position::XY(p)])?[0] {
                    out.push(Site {
                        cause: Id::v5(s.source, &(t as u64).to_le_bytes()),
                        ground: s.geometry.clone(),
                        line: None,
                        at: p,
                        size_m: (w.natural.least_km2 * 1e6).sqrt(),
                        strength: s.grade,
                        width_m: 0.,
                        setting: None,
                        commodity: s.commodity,
                    });
                }
            }
        }
        Ok(out)
    }
    fn richness(&self, _: &Formations<'_>, _: &mut Site) -> f64 {
        1.
    }
    fn shape(&self, w: &Formations<'_>, site: &Site, _: f64) -> Result<Option<Geometry>, String> {
        let r = site.size_m / 2.;
        halo(
            w.d.k,
            site.at,
            &|d| r * (0.5 + 0.5 * d[0].abs()),
            &w.edge("lenses"),
        )
    }
    fn record(&self, w: &Formations<'_>, site: &Site, _: f64) -> Record {
        let grade = w
            .draw(site.cause, ResourceKind::MineralVein)
            .between([9., 0.], [0.4, 1.]);
        Record {
            kind: ResourceKind::MineralVein,
            source: site.cause,
            grade,
            commodity: site.commodity,
            species: None,
            drawn: true,
        }
    }
}
/// Lenses a district of full grade holds on a refined map at clustering one half.
const LENSES: f64 = 6.;
