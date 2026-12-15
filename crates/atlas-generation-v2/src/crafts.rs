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
mod confluences;
mod fire;
mod greenwood;
mod hallowed;
mod loci;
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
pub use confluences::{
    ConfluenceSetting, CraftMeetingDomain, CraftMeetingForm, CraftMeetingFormFacts,
    CRAFT_MEETING_FORMS,
};
pub use loci::MagicLocusDomain;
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
    resolve_craft_families(ground, terrain, up, c, parent, &mut out)?;
    out.protect(ground.d.kernel, c)?;
    out.answer(ground.d.kernel, c)?;
    Ok(out)
}

fn craft_and_barrows_of_owner(id: crate::processes::ProcessId) -> Option<(Craft, bool)> {
    use crate::geography::Owned;
    match id {
        FireCraft::ID => Some((Craft::Fire, false)),
        AuroraCraft::ID => Some((Craft::Aurora, false)),
        PressureCraft::ID => Some((Craft::Pressure, false)),
        SaltCraft::ID => Some((Craft::Salt, false)),
        BarrowCraft::ID => Some((Craft::Salt, true)),
        GreenwoodCraft::ID => Some((Craft::Greenwood, false)),
        VeilCraft::ID => Some((Craft::Veil, false)),
        HallowedCraft::ID => Some((Craft::Hallowed, false)),
        _ => None,
    }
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

fn resolve_craft_families(
    ground: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    up: &crate::geography::Upstream<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
    out: &mut CraftProduct,
) -> Result<(), String> {
    use crate::hydrology::{Earthwork, Shaping};
    let Some((craft, barrows)) = craft_and_barrows_of_owner(up.owner()) else {
        return Ok(());
    };
    let d = ground.d;
    let k = d.kernel;
    let scale = d.scale_context();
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
    let water_geoms: Vec<Geometry> = water
        .into_iter()
        .flat_map(|w| {
            w.reaches
                .iter()
                .map(|r| r.geometry.clone())
                .chain(w.lakes.iter().map(|l| l.geometry.clone()))
        })
        .collect();
    let ice_geoms: Vec<Geometry> = ice
        .into_iter()
        .flat_map(|ic| {
            ic.records
                .iter()
                .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"))
                .map(|r| r.geometry.clone())
        })
        .collect();
    let wind_at = |p: Point| wind.and_then(|w| w.sample(p)).map(|s| s.vector);
    let rival_reach = (scale.span_m * 0.08).max(4_000.);
    let rival_strength_at = |p: Point| -> Result<f64, String> {
        if craft != Craft::Veil {
            return Ok(0.);
        }
        let pt = Geometry::Point {
            coordinates: atlas_map::Position::XY(p),
        };
        let mut distinct = 0usize;
        let mut strongest = 0.0f64;
        for (other, prod) in magic.crafts() {
            if other == up.owner() {
                continue;
            }
            let mut best = 0.0f64;
            for l in &prod.landscapes {
                if k.distance(&l.geometry, &pt)? <= rival_reach {
                    best = best.max(l.strength);
                }
            }
            if best > 0.1 {
                distinct += 1;
                strongest = strongest.max(best);
            }
        }
        if let Some((_, aura)) =
            d.presences
                .strongest(k, crate::resolution::EffectMedium::CraftAura, p)?
        {
            if aura > 0.12 {
                distinct += 1;
                strongest = strongest.max(aura);
            }
        }
        Ok(if distinct >= 2 { strongest } else { 0. })
    };

    let shaping = Shaping::default();
    let resolved_loci = loci::resolve_magic_loci(loci::MagicLocusContext {
        ground,
        scale,
        seed: ground.seed,
        craft,
        barrows,
        strength_control: c.strength,
        extent_control: c.extent,
        landscapes: &out.landscapes,
        tears: &out.tears,
        faults,
        water_geoms,
        ice_geoms,
        wind_at: &wind_at,
        rival_strength_at: &rival_strength_at,
        parent: parent.map(|p| &*p.loci),
    })?;
    for g in resolved_loci.ground {
        out.earthworks.retain(|a| a.cause != g.place_id);
        for piece in &g.earthworks {
            let kind = if piece.displacement_m >= 0. {
                Earthwork::Alluvium
            } else {
                Earthwork::ChannelBed
            };
            if let Some(work) = shaping.amendment(
                d,
                g.place_id,
                kind,
                &piece.axis,
                piece.radius_m,
                piece.displacement_m,
            )? {
                out.earthworks.push(work);
            }
        }
        if let Some(ls) = g.local_site {
            out.local_sites.retain(|s| s.id != ls.id);
            out.local_sites.push(ls);
        }
    }

    let resolved_meetings =
        confluences::resolve_craft_meetings(confluences::CraftMeetingContext {
            ground,
            scale,
            seed: ground.seed,
            meetings: &out.meetings,
            wild_zones: &out.landscapes,
            parent: parent.map(|p| &*p.meeting_subjects),
        })?;
    for g in resolved_meetings.ground {
        out.earthworks.retain(|a| a.cause != g.place_id);
        for piece in &g.earthworks {
            let kind = if piece.displacement_m >= 0. {
                Earthwork::Alluvium
            } else {
                Earthwork::ChannelBed
            };
            if let Some(work) = shaping.amendment(
                d,
                g.place_id,
                kind,
                &piece.axis,
                piece.radius_m,
                piece.displacement_m,
            )? {
                out.earthworks.push(work);
            }
        }
    }

    *out.loci = resolved_loci.set;
    *out.meeting_subjects = resolved_meetings.set;
    Ok(())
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
        *self.loci = parent.loci.slice_bounds(d.bounds)?;
        *self.meeting_subjects = parent.meeting_subjects.slice_bounds(d.bounds)?;
        Ok(())
    }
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
    #[serde(default)]
    pub loci: Box<crate::resolution::SubjectSet<MagicLocusDomain>>,
    #[serde(default)]
    pub meeting_subjects: Box<crate::resolution::SubjectSet<CraftMeetingDomain>>,
}
impl CraftProduct {
    pub fn features(&self) -> Vec<ProcessFeature> {
        if !self.loci.is_empty() || !self.meeting_subjects.is_empty() {
            let mut out = loci::features_from_locus_set(&self.loci, &self.tears);
            out.extend(confluences::features_from_meeting_set(
                &self.meeting_subjects,
                &self.tears,
            ));
            return out;
        }
        let mut out = Vec::new();
        for s in &self.landscapes {
            let Some((kind, rule, _)) = loci::anchor_of_landscape(s.kind) else {
                if s.kind == LandscapeKind::WildZone {
                    out.push(ProcessFeature {
                        id: s.id,
                        layer: "magic",
                        kind: "wild-zone".into(),
                        geometry: s.geometry.clone(),
                        attributes: serde_json::json!({
                            "system": s.craft(), "rule": "wild", "source": s.source, "carrier": s.carrier,
                            "strength": s.strength, "reachMetres": s.reach_m,
                            "tear": self.tears.iter().find(|t| t.id == s.id),
                        }),
                        subject: Default::default(),
                    });
                }
                continue;
            };
            out.push(ProcessFeature {
                id: s.id,
                layer: "magic",
                kind: kind.into(),
                geometry: s.geometry.clone(),
                attributes: serde_json::json!({
                    "system": s.craft(), "rule": rule, "source": s.source, "carrier": s.carrier,
                    "strength": s.strength, "reachMetres": s.reach_m,
                    "tear": self.tears.iter().find(|t| t.id == s.id),
                }),
                subject: Default::default(),
            });
        }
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
    use atlas_map::{regions::rectangle, Bounds};
    use atlas_spatial::geometry::NativeGeos;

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
