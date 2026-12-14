//! The seven magical crafts. Each is a process of its own on its own medium: a stock
//! moves through that medium, gathers into landscapes and changes the world. A craft
//! runs where its medium and sources exist in the causal chain and reads everything made
//! before it; the later of two crafts resolves where they meet. Later processes read the
//! crafts through [`Magic`], and the world's own products through the changes the crafts
//! command of them.
use crate::{
    forming::Edge, hydrology::Amendment, magic_foundations::Source, spatial::Point,
    stage::ProcessFeature,
};
use atlas_catalogue::Closed;
use atlas_map::{Geometry, Id};
/// The seven crafts are the materials catalogue's, read by every process.
pub use atlas_materials::Craft;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod aurora;
pub mod catalogue;
mod fire;
mod greenwood;
mod hallowed;
mod meeting;
mod pressure;
mod salt;
#[cfg(test)]
pub(crate) mod testing;
mod veil;
mod view;
pub use catalogue::{
    FormationShape, LocalMagicGround, LocalMagicSite, LocalMagicSiteFacts, LocalSite,
    LOCAL_MAGIC_SITES,
};
pub use view::{AirReader, GroundAlteration, Magic};

/// The ground a craft runs on: the terrain as ice, water and every earlier owner left it,
/// read at points, and the map's land.
pub(crate) struct Ground<'a> {
    pub d: &'a crate::hydrology::Domain<'a>,
    pub seed: u64,
    detail: crate::detail::DetailMap,
    land: Option<Geometry>,
}
impl<'a> Ground<'a> {
    pub fn of_terrain(
        d: &'a crate::hydrology::Domain<'a>,
        terrain: &crate::elevation::Terrain,
        seed: u64,
    ) -> Result<Self, String> {
        let detail = terrain.detail();
        let mut dry = Vec::new();
        for m in &terrain.continents.land {
            let local = atlas_publication::features::chart::working(
                &m.geometry,
                d.bounds,
                d.wrap,
                d.kernel,
            )?;
            if let Some(cut) = d
                .kernel
                .overlay(
                    &local,
                    &d.outline,
                    atlas_map::spatial::Overlay::Intersection,
                )?
                .and_then(atlas_map::regions::polygon)
            {
                dry.extend(atlas_map::regions::parts(&cut));
            }
        }
        let land = crate::spatial::gather(d.kernel, dry)?;
        Ok(Self {
            d,
            seed,
            detail,
            land,
        })
    }

    #[cfg(test)]
    pub fn new(
        d: &'a crate::hydrology::Domain<'a>,
        seed: u64,
        reading_m: f64,
    ) -> Result<Self, String> {
        let detail = crate::detail::DetailMap::uniform(d.bounds, reading_m);
        Self::with_detail(d, seed, detail)
    }

    #[cfg(test)]
    fn with_detail(
        d: &'a crate::hydrology::Domain<'a>,
        seed: u64,
        detail: crate::detail::DetailMap,
    ) -> Result<Self, String> {
        use crate::forming::{level, Contour};
        // The land is where the ground stands above the sea: the coast as it is, unmoved
        // by noise.
        let coast = |p: Point| d.coast(onto(d, p));
        let still = Edge::still_detail(seed, "craft land", &detail);
        let contour = Contour {
            level: 0.,
            above: true,
            mesh_m: detail.base_m(),
        };
        let land = level(d.kernel, &d.outline, &coast, contour, &still)?;
        Ok(Self {
            d,
            seed,
            detail,
            land,
        })
    }
    pub fn k(&self) -> &'a dyn atlas_map::spatial::SpatialKernel {
        self.d.kernel
    }
    /// The map's land, if it has any.
    pub fn land(&self) -> Option<&Geometry> {
        self.land.as_ref()
    }
    /// The ground and climate at a point, read as `onto` places it.
    pub fn site(&self, p: Point) -> Result<crate::hydrology::Site, String> {
        (self.d.sample)(onto(self.d, p))
    }
    pub fn on_land(&self, p: Point) -> Result<bool, String> {
        Ok(self.d.coast(onto(self.d, p))? >= 0.)
    }
    /// The coarse terrain scale the crafts measure minimum physical corridors against.
    pub fn mesh_m(&self) -> f64 {
        self.detail.base_m()
    }
    pub fn detail(&self) -> &crate::detail::DetailMap {
        &self.detail
    }
    /// The world's adaptive edge noise for `purpose`.
    pub fn edge(&'a self, purpose: &'a str) -> Edge<'a> {
        Edge::of_detail(self.seed, purpose, &self.detail)
    }
    /// `g`'s land, if any: a craft of the land keeps to it.
    pub fn ashore(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let Some(land) = &self.land else {
            return Ok(None);
        };
        areal_overlay(self.k(), g, land, atlas_map::spatial::Overlay::Intersection)
    }
    /// Points along the edge of `area`, two terrain readings apart: where something
    /// carried off it sets out.
    pub fn rim(&self, area: &Geometry) -> Result<Vec<Point>, String> {
        let k = self.k();
        let rim = match area {
            Geometry::Point { .. } | Geometry::MultiPoint { .. } => {
                return Ok(vec![crate::spatial::xy(k.interior_position(area)?)])
            }
            _ => match atlas_map::regions::polygon(area.clone()) {
                Some(area) => k.boundary(&area)?,
                None => None,
            },
        };
        let Some(rim) = rim else {
            return Ok(vec![]);
        };
        let n = (k.length(&rim)? / (2. * self.mesh_m())).ceil().max(1.) as usize;
        (0..n)
            .map(|s| Ok(crate::spatial::xy(k.line_at(&rim, s as f64 / n as f64)?)))
            .collect()
    }
    /// The way the ground falls at `p`, as a unit heading; none where it is level.
    pub fn downhill(&self, p: Point) -> Result<Option<Point>, String> {
        self.falling(p, &|s| s.height)
    }
    /// Valley-scale downhill heading averaged over `scale_m` so groundwater/brine plumes
    /// follow regional valleys instead of trapping in micro-pits at fine resolution.
    pub fn valley_downhill(&self, p: Point, scale_m: f64) -> Result<Option<Point>, String> {
        let h = scale_m.max(self.detail.at(p));
        let around = [
            [p[0] + h, p[1]],
            [p[0] - h, p[1]],
            [p[0], p[1] + h],
            [p[0], p[1] - h],
        ];
        if !around.iter().all(|&q| self.d.holds(q)) {
            return self.downhill(p);
        }
        let mut v = [0.; 4];
        for (slot, &q) in v.iter_mut().zip(&around) {
            *slot = self.site(q)?.height;
        }
        if let Some(dir) = unit([v[1] - v[0], v[3] - v[2]]) {
            Ok(Some(dir))
        } else {
            self.downhill(p)
        }
    }
    /// The way `of` the ground's site falls at `p`, as a unit heading; none where it is
    /// level, or where reading it would leave the map.
    pub fn falling(
        &self,
        p: Point,
        of: &dyn Fn(&crate::hydrology::Site) -> f64,
    ) -> Result<Option<Point>, String> {
        let h = self.detail.at(p);
        let around = [
            [p[0] + h, p[1]],
            [p[0] - h, p[1]],
            [p[0], p[1] + h],
            [p[0], p[1] - h],
        ];
        if !around.iter().all(|&q| self.d.holds(q)) {
            return Ok(None);
        }
        let mut v = [0.; 4];
        for (slot, &q) in v.iter_mut().zip(&around) {
            *slot = of(&self.site(q)?);
        }
        Ok(unit([v[1] - v[0], v[3] - v[2]]))
    }
    /// `g`'s sea, if any.
    pub fn at_sea(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        match &self.land {
            Some(land) => areal_overlay(self.k(), g, land, atlas_map::spatial::Overlay::Difference),
            None => areal(Some(g.clone())),
        }
    }
}
/// Where the ground at `p` is read: past the map's frame, at the nearest point of it,
/// across the seam of a world that wraps. A form's working lattice reaches a step past
/// its area, and the ground carries on past the frame as it stands at its edge.
fn onto(d: &crate::hydrology::Domain<'_>, p: Point) -> Point {
    let b = d.bounds;
    let x = match d.wrap {
        Some(w) if b.2 - b.0 >= w - 1e-6 => b.0 + (p[0] - b.0).rem_euclid(w),
        _ => p[0].clamp(b.0, b.2),
    };
    [x, p[1].clamp(b.1, b.3)]
}
/// `v` as a unit heading; none where it has no length.
fn unit(v: Point) -> Option<Point> {
    let n = v[0].hypot(v[1]);
    (n > 1e-12).then(|| [v[0] / n, v[1] / n])
}
/// The way the wind blows at `p`, from a wind reader, as a unit heading.
fn downwind(wind: &dyn Fn(Point) -> Option<Point>, p: Point) -> Option<Point> {
    wind(p).and_then(unit)
}
/// The areal union of `shapes`, none where there are none.
fn union(
    k: &dyn atlas_map::spatial::SpatialKernel,
    shapes: &[Geometry],
) -> Result<Option<Geometry>, String> {
    let polys: Vec<Geometry> = shapes
        .iter()
        .filter_map(|s| atlas_map::regions::polygon(s.clone()))
        .collect();
    if polys.is_empty() {
        Ok(None)
    } else {
        areal(k.union_all(&polys)?)
    }
}
/// The areal part of an overlay's result, if it has one.
fn areal(g: Option<Geometry>) -> Result<Option<Geometry>, String> {
    Ok(g.and_then(atlas_map::regions::polygon))
}
/// Overlay two areas and keep the areal part of the result, sanitizing both inputs to
/// polygons first so GEOS fixed-precision line/point slivers never trigger
/// mixed-dimension overlay errors.
fn areal_overlay(
    k: &dyn atlas_map::spatial::SpatialKernel,
    a: &Geometry,
    b: &Geometry,
    op: atlas_map::spatial::Overlay,
) -> Result<Option<Geometry>, String> {
    let Some(a) = atlas_map::regions::polygon(a.clone()) else {
        return Ok(None);
    };
    let Some(b) = atlas_map::regions::polygon(b.clone()) else {
        return Ok(match op {
            atlas_map::spatial::Overlay::Difference => Some(a),
            _ => None,
        });
    };
    areal(k.overlay(&a, &b, op)?)
}
/// The 1D linear part of a geometry, stripping 0D point or 2D polygon fragments.
fn linear_only(g: Geometry) -> Option<Geometry> {
    let paths: Vec<_> = crate::spatial::trace_paths(&g)
        .into_iter()
        .filter(|p| p.len() >= 2)
        .collect();
    match paths.len() {
        0 => None,
        1 => Some(Geometry::LineString {
            coordinates: paths.into_iter().next().unwrap(),
        }),
        _ => Some(Geometry::MultiLineString { coordinates: paths }),
    }
}
/// The separate pieces of an area.
fn pieces(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        Geometry::Polygon { .. } => vec![g],
        _ => vec![],
    }
}
/// Realize one craft process on its ground from the terrain and the products it declares
/// among its reads.
pub(crate) fn realize(
    ground: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    up: &crate::geography::Upstream<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
) -> Result<CraftProduct, String> {
    use crate::geography::Owned;
    if c.strength == 0. {
        return Ok(CraftProduct::default());
    }
    let mut out = match up.owner() {
        FireCraft::ID => fire::realize(ground, terrain, up, c)?,
        AuroraCraft::ID => aurora::realize(ground, up, c)?,
        PressureCraft::ID => pressure::realize(ground, up, c)?,
        SaltCraft::ID => salt::realize(ground, up, c)?,
        BarrowCraft::ID => salt::barrows(ground, up, c)?,
        GreenwoodCraft::ID => greenwood::realize(ground, up, c)?,
        VeilCraft::ID => veil::realize(ground, up, c, parent)?,
        HallowedCraft::ID => hallowed::realize(ground, up, c, parent)?,
        owner => return Err(format!("{} is not a magical craft", owner.owner())),
    };
    if let Some(parent) = parent {
        out.inherit(ground.d, parent)?;
    }
    if ground.d.detail != crate::hydrology::Detail::World {
        if let Some(craft) = craft_of_owner(up.owner()) {
            discover_local_sites(ground, terrain, up, craft, c, &mut out)?;
        }
    }
    out.protect(ground.d.kernel, c)?;
    out.answer(ground.d.kernel, c)?;
    Ok(out)
}
fn craft_of_owner(id: crate::processes::ProcessId) -> Option<Craft> {
    use crate::geography::Owned;
    match id {
        FireCraft::ID => Some(Craft::Fire),
        AuroraCraft::ID => Some(Craft::Aurora),
        PressureCraft::ID => Some(Craft::Pressure),
        SaltCraft::ID => Some(Craft::Salt),
        GreenwoodCraft::ID => Some(Craft::Greenwood),
        VeilCraft::ID => Some(Craft::Veil),
        HallowedCraft::ID => Some(Craft::Hallowed),
        _ => None,
    }
}

/// Candidate geographic cause for a terrain-carved regional magical formation.
struct LocalAnchor {
    evidence: Id,
    point: Point,
    cause_name: String,
    geometry: Option<Geometry>,
    volcanic: bool,
    basin: bool,
    near_ice_hint: bool,
}

/// Gather candidate geographic causes from real landforms, hydrology, ice, and coasts.
fn gather_local_anchors(
    ground: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    water: Option<&crate::hydrology::WaterNetwork>,
    ice: Option<&crate::hydrology::IceGeography>,
    craft: Craft,
) -> Result<Vec<LocalAnchor>, String> {
    let d = ground.d;
    let k = d.kernel;
    let mut candidates: Vec<LocalAnchor> = Vec::new();
    for f in &terrain.forms.forms {
        if !d.holds(f.center) {
            continue;
        }
        let volcanic = matches!(
            f.kind,
            crate::landforms::Shape::Volcano
                | crate::landforms::Shape::Caldera
                | crate::landforms::Shape::ShieldVolcano
                | crate::landforms::Shape::CinderCone
                | crate::landforms::Shape::Crater
        );
        let basin = matches!(
            f.kind,
            crate::landforms::Shape::Basin | crate::landforms::Shape::Valley
        );
        candidates.push(LocalAnchor {
            evidence: f.id,
            point: f.center,
            cause_name: format!("{:?}", f.kind).to_lowercase(),
            geometry: Some(f.geometry()),
            volcanic,
            basin,
            near_ice_hint: false,
        });
    }
    // Whatever warms this map from beyond its edge anchors fire and thermal formations here too:
    // the anchor stands where the map's ground lies nearest the source.
    let warmth = crate::resolution::Presences::gather([terrain
        .forms
        .volcanics
        .presences(crate::resolution::FamilyKey::Volcanics)?]);
    let b = d.bounds;
    let pad_x = (b.2 - b.0) * 0.08;
    let pad_y = (b.3 - b.1) * 0.08;
    for (source, _) in warmth.reaching(crate::resolution::EffectMedium::Heat, b) {
        if d.holds(source.at) || candidates.iter().any(|c| c.evidence == source.place_id) {
            continue;
        }
        let edge_pt = [
            source.at[0].clamp(b.0 + pad_x, b.2 - pad_x),
            source.at[1].clamp(b.1 + pad_y, b.3 - pad_y),
        ];
        let felt = warmth.strongest(k, crate::resolution::EffectMedium::Heat, edge_pt)?;
        if felt.is_some_and(|(from, heat)| from == source.place_id && heat > 0.05) {
            candidates.push(LocalAnchor {
                evidence: source.place_id,
                point: edge_pt,
                cause_name: format!("off-map {} geothermal heat", source.kind),
                geometry: None,
                volcanic: true,
                basin: false,
                near_ice_hint: false,
            });
        }
    }
    if let Some(w) = water {
        for f in w
            .landforms
            .iter()
            .filter(|f| matches!(f.kind.as_str(), "spring" | "salt-pan" | "pluvial-lake-bed"))
        {
            let p = crate::spatial::xy(k.interior_position(&f.geometry)?);
            if d.holds(p) {
                candidates.push(LocalAnchor {
                    evidence: f.id,
                    point: p,
                    cause_name: f.kind.replace('-', " "),
                    geometry: Some(f.geometry.clone()),
                    volcanic: false,
                    basin: f.kind != "spring",
                    near_ice_hint: false,
                });
            }
        }
    }
    if let Some(ic) = ice {
        for r in ic
            .records
            .iter()
            .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"))
        {
            let p = crate::spatial::xy(k.interior_position(&r.geometry)?);
            if d.holds(p) {
                candidates.push(LocalAnchor {
                    evidence: r.id,
                    point: p,
                    cause_name: r.kind.replace('-', " "),
                    geometry: Some(r.geometry.clone()),
                    volcanic: false,
                    basin: false,
                    near_ice_hint: true,
                });
            }
        }
    }
    if craft == Craft::Pressure {
        if let Some(land) = ground.land() {
            for (idx, path) in crate::spatial::trace_paths(land).into_iter().enumerate() {
                let stride = (path.len() / 6).max(1);
                for (j, &pos) in path.iter().step_by(stride).enumerate() {
                    let p = crate::spatial::xy(pos);
                    if d.holds(p) {
                        candidates.push(LocalAnchor {
                            evidence: d.id("coastal-headland", idx * 16 + j),
                            point: p,
                            cause_name: "exposed headland".into(),
                            geometry: None,
                            volcanic: false,
                            basin: false,
                            near_ice_hint: false,
                        });
                    }
                }
            }
        }
    }
    Ok(candidates)
}

/// The evidence a craft's formations weigh, where the craft declares that it reads it. Wind,
/// water and ice each bear on some crafts' formations only, and a craft that does not read one
/// weighs its sites without it.
fn declared<'a, T: crate::geography::Owned + 'static>(
    up: &crate::geography::Upstream<'a>,
) -> Result<Option<&'a T>, String> {
    if up.reads(T::ID) {
        up.optional::<T>()
    } else {
        Ok(None)
    }
}

/// Discover localized regional/local magical formations from `LOCAL_MAGIC_SITES`, anchored
/// strictly on real landforms, hydrology, ice, faults, and coasts, and carved into organic
/// terrain-hugging geometries (corridors, valley seeps, wind plumes, elevation contours, or
/// coastal strips — never compass circles).
fn discover_local_sites(
    ground: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    up: &crate::geography::Upstream<'_>,
    craft: Craft,
    c: &CraftControls,
    out: &mut CraftProduct,
) -> Result<(), String> {
    use atlas_catalogue::Weighed;
    let d = ground.d;
    let k = d.kernel;
    let span_m = crate::spatial::span(d.bounds);
    let min_sep = (span_m * 0.14).max(ground.mesh_m() * 2.5);
    let wind = declared::<crate::climate::Wind>(up)?;
    let water = declared::<crate::hydrology::WaterNetwork>(up)?;
    let ice = declared::<crate::hydrology::IceGeography>(up)?;
    let magic = Magic::read(up)?;
    let faults: Vec<Geometry> = terrain
        .structure
        .belts
        .iter()
        .map(|b| b.geometry())
        .collect();
    let fault_idx = (!faults.is_empty()).then(|| k.index(&faults)).transpose()?;
    let water_geoms: Vec<Geometry> = water
        .into_iter()
        .flat_map(|w| {
            w.reaches
                .iter()
                .map(|r| r.geometry.clone())
                .chain(w.lakes.iter().map(|l| l.geometry.clone()))
        })
        .collect();
    let water_idx = (!water_geoms.is_empty())
        .then(|| k.index(&water_geoms))
        .transpose()?;
    let ice_geoms: Vec<Geometry> = ice
        .into_iter()
        .flat_map(|ic| {
            ic.records
                .iter()
                .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"))
                .map(|r| r.geometry.clone())
        })
        .collect();
    let ice_idx = (!ice_geoms.is_empty())
        .then(|| k.index(&ice_geoms))
        .transpose()?;

    let candidates = gather_local_anchors(ground, terrain, water, ice, craft)?;

    let draw = crate::chance::Chance::for_seed(ground.seed, "local magic site")
        .about(atlas_catalogue::id_of(&craft).as_bytes());
    let fault_reach = (span_m * 0.06).max(2_500.);
    let water_reach = (span_m * 0.04).max(1_200.);
    let coast_reach = (span_m * 0.045).max(1_500.);
    let near_craft_reach = (span_m * 0.08).max(4_000.);

    // Existing formations from earlier crafts prevent two conflicting regional zones from
    // stamping onto the exact same landform anchor.
    let prior_points: Vec<Point> = magic
        .crafts()
        .flat_map(|(_, prod)| prod.local_sites.iter().map(|s| s.point))
        .collect();

    for anchor in candidates {
        let p = anchor.point;
        if !ground.on_land(p)? {
            continue;
        }
        if out
            .local_sites
            .iter()
            .any(|s| (s.point[0] - p[0]).hypot(s.point[1] - p[1]) < min_sep)
            || prior_points
                .iter()
                .any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < min_sep * 0.65)
        {
            continue;
        }
        let site = ground.site(p)?;
        let pos = atlas_map::Position::XY(p);
        let nearest_fault = fault_idx
            .as_ref()
            .map(|idx| idx.nearest_with_distance(pos))
            .transpose()?
            .flatten();
        let fault_near = nearest_fault.is_some_and(|(_, dist)| dist <= fault_reach);
        let near_water = water_idx
            .as_ref()
            .map(|idx| idx.nearest_with_distance(pos))
            .transpose()?
            .flatten()
            .is_some_and(|(_, dist)| dist <= water_reach);
        let near_ice = anchor.near_ice_hint
            || ice_idx
                .as_ref()
                .map(|idx| idx.nearest_with_distance(pos))
                .transpose()?
                .flatten()
                .is_some_and(|(_, dist)| dist <= water_reach);
        let coastal = site.coast >= 0. && site.coast <= coast_reach;
        let wind_vec = wind.and_then(|w| w.sample(p)).map(|w| w.vector);
        let wind_speed_m_s = wind_vec.map_or(
            site.climate.marine_exposure * 7. + (site.height / 500.).clamp(0., 10.),
            |v| v[0].hypot(v[1]),
        );
        let pt = Geometry::Point { coordinates: pos };
        let mut parent_craft_strength = 0.0f64;
        for l in &out.landscapes {
            if k.distance(&l.geometry, &pt)? <= near_craft_reach {
                parent_craft_strength = parent_craft_strength.max(l.strength);
            }
        }
        let mut rival_craft_strength = 0.0f64;
        if craft == Craft::Veil {
            use crate::geography::Owned;
            let mut distinct = 0usize;
            for (other_craft, prod) in magic.crafts() {
                if other_craft == VeilCraft::ID {
                    continue;
                }
                let mut best = 0.0f64;
                for l in &prod.landscapes {
                    if k.distance(&l.geometry, &pt)? <= near_craft_reach {
                        best = best.max(l.strength);
                    }
                }
                if best > 0.1 {
                    distinct += 1;
                    rival_craft_strength = rival_craft_strength.max(best);
                }
            }
            if distinct < 2 {
                rival_craft_strength = 0.;
            }
        }
        let cond = LocalMagicGround {
            craft,
            map_span_m: span_m,
            elevation_m: site.height,
            temperature_c: site.climate.temperature_c,
            rainfall_mm_year: site.climate.rainfall_mm_year,
            wind_speed_m_s,
            aurora_potential: site.climate.aurora_potential,
            permeability: site.permeability,
            volcanic: anchor.volcanic || site.crater,
            fault_near,
            basin: anchor.basin,
            coastal,
            near_water,
            near_ice,
            parent_craft_strength,
            rival_craft_strength,
        };
        let Some(chosen) =
            draw.about(&anchor.evidence.to_bytes())
                .item(&LOCAL_MAGIC_SITES, p, &cond)
        else {
            continue;
        };
        let weight = chosen.weight(&cond);
        // Scale-invariant odds: strong physical/world alignment reliably forms a regional
        // magic zone, while unconditioned ground stays quiet.
        let odds = ((weight - 1.6).max(0.) / (weight + 7.5)) * c.strength.clamp(0., 2.) * 0.65;
        if !draw
            .about(&anchor.evidence.to_bytes())
            .happens(p, odds.clamp(0., 0.85))
        {
            continue;
        }
        let id = Id::v5(
            anchor.evidence,
            atlas_catalogue::id_of(&chosen.entry.key).as_bytes(),
        );
        if out.local_sites.iter().any(|s| s.id == id) {
            continue;
        }
        let reach_m = (chosen.reach_fraction * span_m * c.extent).max(ground.mesh_m() * 2.);
        let strength = (weight / (weight + 4.0) * c.strength).clamp(0.18, 1.0);
        let fault_geom =
            nearest_fault.and_then(|(idx, dist)| (dist <= fault_reach).then(|| &faults[idx]));
        let Some(geometry) = carve_regional_formation(
            ground,
            chosen,
            &anchor,
            wind,
            fault_geom,
            (reach_m, strength),
        )?
        else {
            continue;
        };
        let reason = describe_formation(chosen, &anchor, &cond);
        out.local_sites.push(LocalSite {
            id,
            site: chosen.entry.key,
            evidence: anchor.evidence,
            point: p,
            geometry,
            strength,
            reach_m,
            reason,
        });
    }
    Ok(())
}

/// Carve an organic, terrain-hugging polygon for a regional magic formation according to its
/// catalogue [`FormationShape`] — never a compass circle.
fn carve_regional_formation(
    ground: &Ground<'_>,
    chosen: &LocalMagicSiteFacts,
    anchor: &LocalAnchor,
    wind: Option<&crate::climate::Wind>,
    fault: Option<&Geometry>,
    scale: (f64, f64),
) -> Result<Option<Geometry>, String> {
    let (reach_m, strength) = scale;
    use crate::forming::{corridor, form, plume, shore, Carry, Extent, Seed, Style, Swell};
    let k = ground.k();
    let p = anchor.point;
    let mesh_m = ground.mesh_m().max(1.);
    let edge = ground.edge(chosen.entry.name);

    let raw = match chosen.shape {
        FormationShape::FaultCorridor => {
            // Walk a jagged fault-aligned fissure corridor and give it fractal rock width.
            let dir = fault
                .and_then(|g| fault_tangent(g, p))
                .or_else(|| {
                    let draw = crate::chance::Chance::for_seed(ground.seed, "fissure bearing")
                        .about(&anchor.evidence.to_bytes());
                    let a = draw.unit(p) * std::f64::consts::TAU;
                    Some([a.cos(), a.sin()])
                })
                .unwrap_or([1., 0.]);
            let half_len = (reach_m * 1.45).max(mesh_m * 3.);
            let steps = 5usize;
            let step_len = (2. * half_len) / steps as f64;
            let draw = crate::chance::Chance::for_seed(ground.seed, "fissure jog")
                .about(&anchor.evidence.to_bytes());
            let mut line = Vec::with_capacity(steps + 1);
            let mut cur = [p[0] - dir[0] * half_len, p[1] - dir[1] * half_len];
            let perp = [-dir[1], dir[0]];
            for s in 0..=steps {
                let wobble = if s == 0 || s == steps {
                    0.
                } else {
                    (draw.unit([cur[0], cur[1]]) - 0.5) * step_len * 0.55
                };
                line.push(atlas_map::Position::XY([
                    cur[0] + perp[0] * wobble,
                    cur[1] + perp[1] * wobble,
                ]));
                cur = [cur[0] + dir[0] * step_len, cur[1] + dir[1] * step_len];
            }
            let crack = Geometry::LineString { coordinates: line };
            let width_m = (reach_m * 0.28).max(mesh_m * 0.9);
            let total_len = (2. * half_len).max(1.);
            corridor(
                k,
                &crack,
                &|_, along| {
                    let t = (along / total_len).clamp(0., 1.);
                    let taper = (t * std::f64::consts::PI).sin().powf(0.55).max(0.2);
                    width_m * taper * (0.75 + 0.35 * strength)
                },
                &edge,
            )?
        }
        FormationShape::ValleySeep => {
            let valley_scale = (reach_m * 0.14).min(6_000.).max(mesh_m);
            let downhill = |q: Point| ground.valley_downhill(q, valley_scale);
            let carry = Carry {
                reach_m: (reach_m * 2.1).max(mesh_m * 3.),
                step_m: (reach_m * 0.18).max(mesh_m * 0.5),
                width_m: (reach_m * 0.32).max(mesh_m * 1.1),
                spread: 0.28,
            };
            let sources = match &anchor.geometry {
                Some(g) => {
                    let rim = ground.rim(g)?;
                    if rim.is_empty() {
                        vec![p]
                    } else {
                        rim
                    }
                }
                None => vec![p],
            };
            let run = plume(k, &sources, &downhill, carry, &edge)?;
            match (
                run,
                anchor
                    .geometry
                    .as_ref()
                    .and_then(|g| atlas_map::regions::polygon(g.clone())),
            ) {
                (Some(r), Some(base)) => union(k, &[base, r])?,
                (Some(r), None) => Some(r),
                (None, Some(base)) => Some(base),
                (None, None) => None,
            }
        }
        FormationShape::WindPlume => {
            let wind_fn = |q: Point| {
                let w = wind.and_then(|wf| wf.sample(q)).map(|s| s.vector);
                Ok(w.and_then(unit))
            };
            let carry = Carry {
                reach_m: (reach_m * 2.4).max(mesh_m * 3.5),
                step_m: (reach_m * 0.2).max(mesh_m * 0.5),
                width_m: (reach_m * 0.26).max(mesh_m * 1.0),
                spread: 0.34,
            };
            let sources = match &anchor.geometry {
                Some(g) => {
                    let rim = ground.rim(g)?;
                    if rim.is_empty() {
                        vec![p]
                    } else {
                        rim
                    }
                }
                None => vec![p],
            };
            plume(k, &sources, &wind_fn, carry, &edge)?
        }
        FormationShape::CoastStrip => {
            if let Some(land) = ground.land() {
                let strip_w = (reach_m * 0.45).max(mesh_m * 1.4);
                let band = shore(k, land, &|_, _| strip_w, true, &edge)?;
                // Use a fractal-warped halo (never a hard rectangle) so coastal strips
                // feather organically along headlands and coves with no square clip corners.
                let focus = crate::forming::halo(k, p, &|_| reach_m * 1.6, &edge)?;
                match (band, focus) {
                    (Some(b), Some(f)) => {
                        areal_overlay(k, &b, &f, atlas_map::spatial::Overlay::Intersection)?
                    }
                    _ => None,
                }
            } else {
                None
            }
        }
        FormationShape::TerrainContour => {
            // Grow an organic elevation- and climate-guided contour inside a local window,
            // paying steep elevation tolls so the shape traces real topographic contour lines.
            let win = atlas_map::regions::rectangle(atlas_map::Bounds(
                p[0] - reach_m * 2.4,
                p[1] - reach_m * 2.4,
                p[0] + reach_m * 2.4,
                p[1] + reach_m * 2.4,
            ));
            let Some(area) = ground.ashore(&win)? else {
                return Ok(None);
            };
            let base_site = ground.site(p)?;
            let base_h = base_site.height;
            let relief_scale = (reach_m * 0.035).clamp(25., 320.);
            let craft = chosen.craft;
            let sample = |q: Point| {
                let s = ground.site(q)?;
                Ok((
                    s.height,
                    s.climate.temperature_c,
                    s.climate.rainfall_mm_year,
                ))
            };
            let favour = |(h, t, rain): &(f64, f64, f64)| -> f64 {
                let dh = (h - base_h).abs() / relief_scale;
                let contour = (-0.5 * dh * dh).exp();
                let climate_fit = match craft {
                    Craft::Aurora => ((12. - *t) / 22.).clamp(0.12, 1.3),
                    Craft::Salt => (1. - *rain / 900.).clamp(0.08, 1.3),
                    Craft::Greenwood => (*rain / 1_100.).clamp(0.15, 1.3),
                    _ => 0.75,
                };
                (0.08 + 0.92 * contour * climate_fit).clamp(0.04, 1.3)
            };
            let toll = |a: &(f64, f64, f64), b: &(f64, f64, f64)| -> f64 {
                ((a.0 - b.0).abs() / relief_scale) * reach_m * 0.85
            };
            let km2 = (std::f64::consts::PI * reach_m * reach_m * (0.9 + 0.7 * strength)) / 1e6;
            let step = (reach_m * 0.14).max(mesh_m * 0.45);
            let places = form(
                k,
                &crate::forming::Ground {
                    area: &area,
                    parts: &[],
                },
                &Style {
                    purpose: chosen.entry.name,
                    seed: crate::chance::Chance::for_seed(ground.seed, chosen.entry.name)
                        .about(&anchor.evidence.to_bytes())
                        .seed() as u64,
                    mesh_m: step,
                    detail: None,
                    sample: &sample,
                    favour: &favour,
                    toll: &toll,
                    drag: None,
                    seeds: vec![Seed {
                        at: p,
                        cause: Some(anchor.evidence),
                        km2: km2.max((step * step * 4.) / 1e6),
                        reach_m: reach_m * 2.4,
                    }],
                    scattered: None,
                    extent: Extent::Budget,
                    pace: Swell {
                        strength: 0.55,
                        scale_m: (reach_m * 0.75).max(step * 2.),
                    },
                    warp: Swell {
                        strength: (step * 0.9).min(reach_m * 0.22),
                        scale_m: (reach_m * 0.65).max(step * 2.),
                    },
                },
            )?;
            places.into_iter().next().map(|pl| pl.geometry)
        }
    };
    let Some(geom) = raw else {
        return Ok(None);
    };
    let Some(ashore) = ground.ashore(&geom)? else {
        return Ok(None);
    };
    Ok(ground
        .d
        .clip(&ashore)?
        .and_then(atlas_map::regions::polygon))
}

fn fault_tangent(fault: &Geometry, near: Point) -> Option<Point> {
    let mut best_d2 = f64::INFINITY;
    let mut best_dir = None;
    for path in crate::spatial::trace_paths(fault) {
        for seg in path.windows(2) {
            let a = crate::spatial::xy(seg[0]);
            let b = crate::spatial::xy(seg[1]);
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let d2 = (mid[0] - near[0]).powi(2) + (mid[1] - near[1]).powi(2);
            if d2 < best_d2 {
                best_d2 = d2;
                best_dir = unit([b[0] - a[0], b[1] - a[1]]);
            }
        }
    }
    best_dir
}

fn describe_formation(
    chosen: &LocalMagicSiteFacts,
    anchor: &LocalAnchor,
    cond: &LocalMagicGround,
) -> String {
    let mut drivers: Vec<String> = Vec::new();
    drivers.push(anchor.cause_name.clone());
    if cond.volcanic {
        drivers.push("volcanic heat".into());
    }
    if cond.fault_near {
        drivers.push("fault fracture".into());
    }
    if cond.near_ice {
        drivers.push("ice/snowfield".into());
    }
    if cond.wind_speed_m_s >= chosen.wind_threshold_m_s && chosen.wind_boost > 0. {
        drivers.push(format!("{:.1} m/s wind", cond.wind_speed_m_s));
    }
    if chosen.aridity_boost >= 1.5 {
        drivers.push(format!("{:.0} mm/yr arid basin", cond.rainfall_mm_year));
    } else if chosen.cold_boost >= 1.5 {
        drivers.push(format!(
            "{:.1}°C, {:.0} m",
            cond.temperature_c, cond.elevation_m
        ));
    } else if chosen.moisture_boost >= 1.5 {
        drivers.push(format!("{:.0} mm/yr wet ground", cond.rainfall_mm_year));
    } else if cond.coastal {
        drivers.push("exposed coast".into());
    }
    format!("{} shaped by {}", chosen.entry.name, drivers.join(", "))
}
impl CraftProduct {
    /// A refined region keeps its parent's landscapes, meetings, world changes, Veil tear
    /// pairings, source bindings, earthworks, and localized sites where they reach it, so
    /// boundaries stay seamless while child refinements sit alongside without duplicating IDs.
    fn inherit(
        &mut self,
        d: &crate::hydrology::Domain<'_>,
        parent: &CraftProduct,
    ) -> Result<(), String> {
        let own_land: std::collections::BTreeSet<_> =
            self.landscapes.iter().map(|s| s.id).collect();
        for old in parent
            .landscapes
            .iter()
            .filter(|s| !own_land.contains(&s.id))
        {
            if let Some(geometry) = d.clip(&old.geometry)? {
                self.landscapes.push(Landscape {
                    geometry,
                    ..old.clone()
                });
            }
        }
        let own_meet: std::collections::BTreeSet<_> = self.meetings.iter().map(|m| m.id).collect();
        for old in parent.meetings.iter().filter(|m| !own_meet.contains(&m.id)) {
            if let Some(geometry) = d.clip(&old.geometry)? {
                self.meetings.push(Meeting {
                    geometry,
                    ..old.clone()
                });
            }
        }
        let own_bind: std::collections::BTreeSet<_> = self.bindings.iter().map(|b| b.id).collect();
        for old in parent.bindings.iter().filter(|b| !own_bind.contains(&b.id)) {
            if d.kernel.distance(&d.outline, &old.geometry)? <= old.radius_m {
                self.bindings.push(old.clone());
            }
        }
        let own_change: std::collections::BTreeSet<_> = self
            .changes
            .iter()
            .map(|c| (c.cause(), c.target()))
            .collect();
        for old in &parent.changes {
            if own_change.contains(&(old.cause(), old.target())) {
                continue;
            }
            if let Some(geometry) = d.clip(old.geometry())? {
                let mut cloned = old.clone();
                *cloned.geometry_mut() = geometry;
                self.changes.push(cloned);
            }
        }
        let own_earth: std::collections::BTreeSet<_> =
            self.earthworks.iter().map(|a| a.cause).collect();
        for old in parent
            .earthworks
            .iter()
            .filter(|a| !own_earth.contains(&a.cause))
        {
            if let Some(support) = d.clip(&old.support)? {
                self.earthworks.push(Amendment {
                    support,
                    ..old.clone()
                });
            }
        }
        let own_tear: std::collections::BTreeSet<_> = self.tears.iter().map(|t| t.id).collect();
        for old in parent.tears.iter().filter(|t| !own_tear.contains(&t.id)) {
            if d.holds(old.point) || self.landscapes.iter().any(|s| s.id == old.id) {
                let alternate = old
                    .alternate
                    .as_ref()
                    .map(|g| d.clip(g))
                    .transpose()?
                    .flatten();
                self.tears.push(Tear {
                    alternate,
                    ..old.clone()
                });
            }
        }
        let own_sites: std::collections::BTreeSet<_> =
            self.local_sites.iter().map(|s| s.id).collect();
        for old in parent
            .local_sites
            .iter()
            .filter(|s| !own_sites.contains(&s.id))
        {
            if let Some(geometry) = d.clip(&old.geometry)?.and_then(atlas_map::regions::polygon) {
                self.local_sites.push(LocalSite {
                    geometry,
                    ..old.clone()
                });
            }
        }
        Ok(())
    }
    /// Ground an author protects keeps out of the changes the craft makes to the world.
    fn protect(
        &mut self,
        k: &dyn atlas_map::spatial::SpatialKernel,
        c: &CraftControls,
    ) -> Result<(), String> {
        if c.protected.is_empty() {
            return Ok(());
        }
        let mut kept = vec![];
        for mut x in self.changes.drain(..) {
            let mut g = atlas_map::regions::polygon(x.geometry().clone());
            for mask in &c.protected {
                if let Some(shape) = g {
                    g = areal_overlay(k, &shape, mask, atlas_map::spatial::Overlay::Difference)?;
                }
            }
            if let Some(g) = g {
                *x.geometry_mut() = g;
                kept.push(x);
            }
        }
        self.changes = kept;
        Ok(())
    }
    /// Each author request the craft could not meet: an error when it was required, a
    /// notice otherwise.
    fn answer(
        &mut self,
        k: &dyn atlas_map::spatial::SpatialKernel,
        c: &CraftControls,
    ) -> Result<(), String> {
        for r in &c.requests {
            let near = Geometry::Point {
                coordinates: atlas_map::Position::XY(r.near),
            };
            let mut met = false;
            if let Some(reaction) = r.reaction {
                for m in self.meetings.iter().filter(|m| m.reaction == reaction) {
                    met |= k.distance(&near, &m.geometry)? <= r.within_m;
                }
            } else {
                for s in &self.landscapes {
                    let kind = r.landscape.is_none_or(|kind| kind == s.kind);
                    met |= kind && k.distance(&near, &s.geometry)? <= r.within_m;
                }
            }
            if met {
                continue;
            }
            let reason =
                "No landscape of this craft with its source and medium in the requested area";
            if r.required {
                return Err(format!("{}: {reason}", r.id));
            }
            self.notices.insert(r.id, reason.into());
        }
        Ok(())
    }
}

/// What people did that a craft grows from: maintained boundaries for Hallowed, mass
/// death for Salt, and old groves and peat for Greenwood.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PracticeKind {
    MaintainedBoundary,
    DeathSite,
    AncientGrove,
    Peat,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub id: Id,
    pub evidence: Id,
    pub kind: PracticeKind,
    pub geometry: Geometry,
    pub reach_m: f64,
    pub strength: f64,
}

/// An author's request that a landscape or a meeting lie near a place.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: Id,
    pub near: Point,
    pub within_m: f64,
    pub required: bool,
    pub landscape: Option<LandscapeKind>,
    pub reaction: Option<Reaction>,
    pub paired_door: bool,
}
/// How strongly and how far one craft works in a world, the ground an author keeps
/// from it, and the landscapes the author asks of it. A strength of zero leaves the
/// craft out of the world.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CraftControls {
    pub strength: f64,
    pub extent: f64,
    pub protected: Vec<Geometry>,
    pub requests: Vec<Request>,
}
impl Default for CraftControls {
    fn default() -> Self {
        Self {
            strength: 1.,
            extent: 1.,
            protected: vec![],
            requests: vec![],
        }
    }
}
impl CraftControls {
    pub fn validate(&self) -> Result<(), String> {
        if !self.strength.is_finite()
            || !self.extent.is_finite()
            || self.extent <= 0.
            || self.strength < 0.
        {
            return Err("A craft's extent must be positive and its strength nonnegative".into());
        }
        for r in &self.requests {
            if r.id == Id::NIL
                || !r.within_m.is_finite()
                || r.within_m < 0.
                || !r.near.iter().all(|v| v.is_finite())
            {
                return Err(
                    "A magical landscape request needs an identity and finite search area".into(),
                );
            }
        }
        Ok(())
    }
}

/// The landscapes the crafts make.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum LandscapeKind {
    ActiveVein,
    SpentVein,
    EmberGround,
    ThawBelt,
    FallenDebris,
    WarmRiver,
    CoreGravel,
    ChargedIce,
    RimeGround,
    RelictColdValley,
    MeltLine,
    CrushShore,
    FogCoast,
    ShelteredWake,
    StormTrack,
    SaltPan,
    GlassFlat,
    BrineSeep,
    BrineDust,
    Sabkha,
    BarrowHeath,
    Deepwood,
    WendingFen,
    WellMeadow,
    OasisChain,
    Door,
    WildZone,
    WardInterior,
    WardRim,
}
impl LandscapeKind {
    pub fn craft(self) -> Craft {
        use LandscapeKind::*;
        match self {
            ActiveVein | SpentVein | EmberGround | ThawBelt | FallenDebris | WarmRiver
            | CoreGravel => Craft::Fire,
            ChargedIce | RimeGround | RelictColdValley | MeltLine => Craft::Aurora,
            CrushShore | FogCoast | ShelteredWake | StormTrack => Craft::Pressure,
            SaltPan | GlassFlat | BrineSeep | BrineDust | Sabkha | BarrowHeath => Craft::Salt,
            Deepwood | WendingFen | WellMeadow | OasisChain => Craft::Greenwood,
            Door | WildZone => Craft::Veil,
            WardInterior | WardRim => Craft::Hallowed,
        }
    }
    fn name(self) -> String {
        serde_json::json!(self)
            .as_str()
            .unwrap_or("landscape")
            .to_owned()
    }
    /// Presentation rule id matched by `magicPlacePresentations` in the viewer.
    pub fn rule(self) -> &'static str {
        use LandscapeKind::*;
        match self {
            ActiveVein | SpentVein => "vein",
            EmberGround => "vent",
            ThawBelt => "halo",
            FallenDebris => "fan",
            WarmRiver => "spring",
            CoreGravel => "placer",
            ChargedIce => "field",
            RimeGround => "prism",
            RelictColdValley => "well",
            MeltLine => "melt",
            CrushShore => "crush",
            FogCoast => "front",
            ShelteredWake => "wake",
            StormTrack => "deviation",
            SaltPan => "pan",
            GlassFlat => "flat",
            BrineSeep | Sabkha => "ground",
            BrineDust => "dust",
            BarrowHeath => "ground",
            Deepwood => "stand",
            WendingFen => "verdant",
            WellMeadow => "wellspring",
            OasisChain => "oasis",
            Door => "door",
            WildZone => "wild",
            WardInterior => "ring",
            WardRim => "line",
        }
    }
}
/// Ground a craft's stock gathered on: the share of the craft's landscape kind there, its
/// source and the carrier it reached the ground through.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Landscape {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_id")]
    pub source: Id,
    #[serde(with = "crate::store::compact_id")]
    pub carrier: Id,
    pub kind: LandscapeKind,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub strength: f64,
    pub reach_m: f64,
}
impl Landscape {
    pub fn craft(&self) -> Craft {
        self.kind.craft()
    }
    /// Degrees warmer (below nought, cooler) and millimetres a year wetter the landscape
    /// makes the air over it.
    pub fn air(&self) -> (f64, f64) {
        match self.craft() {
            Craft::Fire => fire::air(self.kind, self.strength),
            Craft::Aurora => aurora::air(self.kind, self.strength),
            Craft::Pressure => pressure::air(self.kind, self.strength),
            _ => (0., 0.),
        }
    }
}
/// What happens where two crafts meet: a process of its own, never a net of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reaction {
    CrackedRim,
    SteamShore,
    RotHalo,
    ScaldedSpring,
    BurntClean,
    BreachedCoast,
    FrozenForest,
    PreservedDead,
    SaltedSpring,
    FogSabkha,
    DyingTrees,
    /// Another craft's ground inside a Hallowed ward, held weaker there.
    Warded,
    /// The same craft's force gathered at the ward's rim instead.
    WardEdge,
    /// A Veil door inside a ward, sealed.
    SealedDoor,
}
impl Reaction {
    /// Presentation rule id matched by `magicPlacePresentations` in the viewer.
    pub fn rule(self) -> &'static str {
        use Reaction::*;
        match self {
            CrackedRim => "melt",
            SteamShore => "steam",
            RotHalo => "rot",
            ScaldedSpring => "spring",
            BurntClean => "fired",
            BreachedCoast => "breach",
            FrozenForest => "frozen",
            PreservedDead => "preserved",
            SaltedSpring => "pan",
            FogSabkha => "brine-shore",
            DyingTrees => "standing-dead",
            Warded => "ring",
            WardEdge => "line",
            SealedDoor => "door",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: Id,
    pub first: Id,
    pub second: Id,
    pub reaction: Reaction,
    pub geometry: Geometry,
    pub strength: f64,
}
/// A tear in space where crafts strain against each other: the landscape it opens, the
/// point it opens at, the door it pairs with if it is stable, or the ground of its wild
/// zone as another survey finds it if it is not.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tear {
    pub id: Id,
    pub point: Point,
    pub partner: Option<Id>,
    pub alternate: Option<Geometry>,
}
/// A change a craft commands of a product it does not own; the owner's effective
/// product applies it for every later reader.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorldChange {
    /// Rock altered at the surface without moving.
    Rock {
        cause: Id,
        geometry: Geometry,
        alteration: GroundAlteration,
    },
    /// A reach of river warmed by the ground it crosses.
    WarmWater {
        cause: Id,
        reach: Id,
        geometry: Geometry,
        warming_c: f64,
    },
    /// Banks bound by roots, where a river runs through living ground.
    RootedBanks {
        cause: Id,
        reach: Id,
        geometry: Geometry,
    },
    /// Ice that lasts beyond its climate: the share of its melt it keeps.
    PreserveIce {
        cause: Id,
        ice: Id,
        geometry: Geometry,
        fraction: f64,
    },
    /// Ice melted away by the ground beneath it.
    MeltIce {
        cause: Id,
        ice: Id,
        geometry: Geometry,
    },
    /// Land worn away into the sea.
    Coast { cause: Id, geometry: Geometry },
}
impl WorldChange {
    pub fn cause(&self) -> Id {
        match self {
            Self::Rock { cause, .. }
            | Self::WarmWater { cause, .. }
            | Self::RootedBanks { cause, .. }
            | Self::PreserveIce { cause, .. }
            | Self::MeltIce { cause, .. }
            | Self::Coast { cause, .. } => *cause,
        }
    }
    /// What the change alters, for revision lineage: the carrier when it has one.
    pub fn target(&self) -> Option<Id> {
        match self {
            Self::Rock { .. } | Self::Coast { .. } => None,
            Self::WarmWater { reach, .. } | Self::RootedBanks { reach, .. } => Some(*reach),
            Self::PreserveIce { ice, .. } | Self::MeltIce { ice, .. } => Some(*ice),
        }
    }
    pub fn geometry(&self) -> &Geometry {
        match self {
            Self::Rock { geometry, .. }
            | Self::WarmWater { geometry, .. }
            | Self::RootedBanks { geometry, .. }
            | Self::PreserveIce { geometry, .. }
            | Self::MeltIce { geometry, .. }
            | Self::Coast { geometry, .. } => geometry,
        }
    }
    fn geometry_mut(&mut self) -> &mut Geometry {
        match self {
            Self::Rock { geometry, .. }
            | Self::WarmWater { geometry, .. }
            | Self::RootedBanks { geometry, .. }
            | Self::PreserveIce { geometry, .. }
            | Self::MeltIce { geometry, .. }
            | Self::Coast { geometry, .. } => geometry,
        }
    }
}
/// What one craft made of a map.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CraftProduct {
    pub landscapes: Vec<Landscape>,
    pub meetings: Vec<Meeting>,
    /// Sources this craft bound to the medium it realized them in.
    pub bindings: Vec<Source>,
    pub changes: Vec<WorldChange>,
    /// Ground the craft moved.
    pub earthworks: Vec<Amendment>,
    /// Veil's tears: each a door with its partner far off, or a wild zone with the
    /// ground as another survey finds it.
    #[serde(default)]
    pub tears: Vec<Tear>,
    /// Localized magical POIs discovered at regional/local scale from `LOCAL_MAGIC_SITES`.
    #[serde(default)]
    pub local_sites: Vec<LocalSite>,
    pub notices: BTreeMap<Id, String>,
}
impl CraftProduct {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .landscapes
            .iter()
            .map(|s| ProcessFeature {
                id: s.id,
                layer: "magic",
                kind: s.kind.name(),
                geometry: s.geometry.clone(),
                attributes: serde_json::json!({
                    "system": s.craft(), "rule": s.kind.rule(), "source": s.source, "carrier": s.carrier,
                    "strength": s.strength, "reachMetres": s.reach_m,
                    "tear": self.tears.iter().find(|t| t.id == s.id),
                }),
                subject: Default::default(),
            })
            .collect();
        out.extend(self.meetings.iter().map(|m| ProcessFeature {
            id: m.id,
            layer: "magic",
            kind: serde_json::json!(m.reaction)
                .as_str()
                .unwrap_or("confluence")
                .into(),
            geometry: m.geometry.clone(),
            attributes: serde_json::json!({
                "rule": m.reaction.rule(),
                "first": m.first, "second": m.second, "strength": m.strength, "confluence": true,
            }),
            subject: Default::default(),
        }));
        // Rock the craft altered at the surface shows with the geology.
        out.extend(self.changes.iter().filter_map(|x| {
            let WorldChange::Rock {
                cause,
                geometry,
                alteration,
            } = x
            else {
                return None;
            };
            Some(ProcessFeature {
                id: Id::v5(*cause, b"surface alteration"),
                layer: "geology",
                kind: serde_json::json!(alteration).as_str()?.to_owned(),
                geometry: geometry.clone(),
                attributes: serde_json::json!({ "cause": cause }),
                subject: Default::default(),
            })
        }));
        // Localized regional/local magic formations carry their catalogue rule and physical cause.
        out.extend(self.local_sites.iter().map(|s| {
            let mut subject = crate::resolution::SubjectMeta::default().with_place_id(s.id);
            if s.site.item().volcanic_boost >= 1.5 {
                subject =
                    subject.with_relation(crate::resolution::SemanticRelation::ManifestationOf {
                        cause: s.evidence,
                    });
            }
            ProcessFeature {
                id: s.id,
                layer: "magic",
                kind: atlas_catalogue::id_of(&s.site),
                geometry: s.geometry.clone(),
                attributes: serde_json::json!({
                    "system": s.craft(),
                    "rule": s.rule(),
                    "title": s.site.item().entry.name,
                    "siteKind": s.site,
                    "evidence": s.evidence,
                    "strength": s.strength,
                    "reachMetres": s.reach_m,
                    "reason": s.reason,
                    "scaleTier": "local",
                }),
                subject,
            }
        }));
        out
    }
}

macro_rules! craft_owners {
    ($($ty:ident => $craft:ident),+ $(,)?) => {$(
        #[doc = concat!("The ", stringify!($craft), " craft's landscapes of a map.")]
        #[derive(Clone, Debug, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $ty(pub CraftProduct);
        impl $ty {
            pub const CRAFT: Craft = Craft::$craft;
            pub fn features(&self) -> Vec<ProcessFeature> {
                self.0.features()
            }
        }
        impl std::ops::Deref for $ty {
            type Target = CraftProduct;
            fn deref(&self) -> &CraftProduct {
                &self.0
            }
        }
        impl From<CraftProduct> for $ty {
            fn from(p: CraftProduct) -> Self {
                Self(p)
            }
        }
    )+};
}
craft_owners! {
    FireCraft => Fire,
    AuroraCraft => Aurora,
    PressureCraft => Pressure,
    SaltCraft => Salt,
    BarrowCraft => Salt,
    GreenwoodCraft => Greenwood,
    VeilCraft => Veil,
    HallowedCraft => Hallowed,
}

#[cfg(test)]
mod local_site_tests {
    use super::*;
    use crate::geography::{Owned, Upstream};

    /// Local formations run for every craft on every map finer than the world, and weigh wind,
    /// water and ice only where the craft reads them: none of the three may stop a craft that
    /// does not declare it.
    #[test]
    fn a_craft_weighs_its_local_sites_without_evidence_it_does_not_read() {
        let crafts = [
            FireCraft::ID,
            AuroraCraft::ID,
            PressureCraft::ID,
            SaltCraft::ID,
            BarrowCraft::ID,
            GreenwoodCraft::ID,
            VeilCraft::ID,
            HallowedCraft::ID,
        ];
        for craft in crafts {
            let up = Upstream::of(craft);
            // Nothing is supplied, so a craft that reads one finds none and one that does not
            // is not asked: either way no error.
            let wind = declared::<crate::climate::Wind>(&up).map(|found| found.is_some());
            let water = declared::<crate::hydrology::WaterNetwork>(&up).map(|f| f.is_some());
            let ice = declared::<crate::hydrology::IceGeography>(&up).map(|f| f.is_some());
            assert_eq!(
                (wind, water, ice),
                (Ok(false), Ok(false), Ok(false)),
                "{}",
                craft.owner()
            );
        }
    }
}

#[cfg(test)]
mod inherit_tests {
    use super::*;
    use crate::store::SpatialItem;
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::{regions::rectangle, Bounds};

    #[test]
    fn spatial_bounds_pad_by_influence_and_inherit_retains_full_product() {
        let off_map_source = Source {
            id: Id::from_name("off-map-pressure"),
            evidence: Id::from_name("trench"),
            origin: [-200_000., 150_000.],
            geometry: Geometry::Point {
                coordinates: atlas_map::Position::xy(-200_000., 150_000.),
            },
            radius_m: 350_000.,
            body: crate::magic_foundations::SourceBody::DeepWater {
                pressure: 0.9,
                reflections: vec![],
            },
            pinned: false,
        };
        let b = off_map_source.item_bounds();
        assert!(
            b.2 >= 150_000. && b.0 <= -550_000.,
            "Source::item_bounds must pad by radius_m so off-map sources survive slicing: {b:?}"
        );

        let k = NativeGeos::new(0.01).unwrap();
        let d = testing::domain(&k, |p| testing::site(p, 200., Default::default()));
        let parent = CraftProduct {
            landscapes: vec![Landscape {
                id: Id::from_name("p-land"),
                source: off_map_source.id,
                carrier: off_map_source.id,
                kind: LandscapeKind::ActiveVein,
                geometry: rectangle(Bounds(50_000., 120_000., 180_000., 220_000.)),
                strength: 0.7,
                reach_m: 25_000.,
            }],
            meetings: vec![Meeting {
                id: Id::from_name("p-meet"),
                first: Id::from_name("a"),
                second: Id::from_name("b"),
                reaction: Reaction::CrackedRim,
                geometry: rectangle(Bounds(60_000., 130_000., 120_000., 190_000.)),
                strength: 0.6,
            }],
            bindings: vec![off_map_source.clone()],
            changes: vec![WorldChange::Rock {
                cause: Id::from_name("p-land"),
                geometry: rectangle(Bounds(60_000., 130_000., 120_000., 190_000.)),
                alteration: GroundAlteration::BakedRock,
            }],
            tears: vec![Tear {
                id: Id::from_name("p-door"),
                point: [100_000., 150_000.],
                partner: Some(Id::from_name("off-map-partner")),
                alternate: None,
            }],
            local_sites: vec![LocalSite {
                id: Id::from_name("p-poi"),
                site: LocalMagicSite::ThermalFissure,
                evidence: Id::from_name("volc"),
                point: [100_000., 150_000.],
                geometry: rectangle(Bounds(96_000., 146_000., 104_000., 154_000.)),
                strength: 0.75,
                reach_m: 8_000.,
                reason: "Thermal fissure shaped by volcano, fault fracture".into(),
            }],
            ..Default::default()
        };
        let mut child = CraftProduct::default();
        child.inherit(&d, &parent).unwrap();
        assert_eq!(child.landscapes.len(), 1);
        assert_eq!(child.meetings.len(), 1);
        assert_eq!(child.bindings.len(), 1);
        assert_eq!(child.changes.len(), 1);
        assert_eq!(child.tears.len(), 1);
        assert_eq!(child.local_sites.len(), 1);
        // Calling inherit a second time does not duplicate any inherited record.
        child.inherit(&d, &parent).unwrap();
        assert_eq!(child.landscapes.len(), 1);
        assert_eq!(child.meetings.len(), 1);
        assert_eq!(child.changes.len(), 1);
        assert_eq!(child.local_sites.len(), 1);
    }
}
