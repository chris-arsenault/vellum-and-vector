use super::*;
use crate::{
    crafts::{Practice, PracticeKind},
    ecology::{Cover, CoverChange, CoverKind, ObjectKind},
    hydrology::{Amendment, Earthwork, Lake, Reach, WaterNetwork},
};
mod reservoir;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DamRequest {
    pub id: Id,
    pub settlement: Id,
    pub reach: Id,
    /// Fraction along the accepted reach, from upstream to downstream.
    pub station: f64,
    pub rise_m: f64,
    pub name: Option<String>,
}

/// Authored material evidence for a mass-death site at a particular footprint.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MassBurial {
    pub id: Id,
    pub settlement: Id,
    pub name: Option<String>,
    pub geometry: Geometry,
    pub strength: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DamWork {
    pub id: Id,
    pub reach: Id,
    pub inlet: Point,
    pub footprint: Geometry,
    pub reservoir: Lake,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WorksControls {
    pub permit_dams: bool,
    pub permit_excavation: bool,
    pub excavation_m: f64,
    pub dams: Vec<DamRequest>,
    pub footprint: Option<Geometry>,
    pub protected: Vec<Geometry>,
}
impl Default for WorksControls {
    fn default() -> Self {
        Self {
            permit_dams: false,
            permit_excavation: false,
            excavation_m: 3.,
            dams: vec![],
            footprint: None,
            protected: vec![],
        }
    }
}

impl WorkingLand {
    pub fn realize_clearing(
        &mut self,
        k: &dyn SpatialKernel,
        cover: &Cover,
        controls: &LandUseControls,
    ) -> Result<(), String> {
        if !controls.permit_clearing {
            return Ok(());
        }
        let mut stands = atlas_map::spatial::BoundsIndex::default();
        for stand in cover.areas() {
            stands.push(k.bounds(&stand.geometry)?);
        }
        let mut protected = controls.protected.clone();
        for obj in cover
            .objects
            .iter()
            .filter(|o| o.pinned || matches!(o.kind, ObjectKind::Boulder))
        {
            if let Some(g) = k.buffer(&point(obj.point), obj.crown_m.max(1.))? {
                protected.push(g);
            }
        }
        let mut locks = atlas_map::spatial::BoundsIndex::default();
        for shape in &protected {
            locks.push(k.bounds(shape)?);
        }
        let mut changes = self.clearings.clone();
        for tract in &self.tracts {
            if changes.iter().any(|c| c.cause == tract.id) {
                continue;
            }
            let kind = match tract.use_kind {
                LandUse::Arable | LandUse::Irrigated | LandUse::Orchard => CoverKind::Clearing,
                LandUse::Pasture => CoverKind::Grass,
                _ => continue,
            };
            let Some(g) = woody_cover(k, cover, tract, &stands)? else {
                continue;
            };
            if let Some(footprint) = subtract_masks(k, g, &protected, &locks)? {
                changes.push(CoverChange {
                    cause: tract.id,
                    footprint,
                    kind,
                });
            }
        }
        self.clearings = changes;
        Ok(())
    }
}

/// Later habitat patches are the effective cover at overlaps, as in Cover::query.
fn woody_cover(
    k: &dyn SpatialKernel,
    cover: &Cover,
    tract: &Tract,
    index: &atlas_map::spatial::BoundsIndex,
) -> Result<Option<Geometry>, String> {
    let areas: Vec<_> = cover.areas().collect();
    let mut ordered = index.query(k.bounds(&tract.geometry)?);
    ordered.sort_unstable();
    let mut remainder = Some(tract.geometry.clone());
    let mut woods = vec![];
    let mut pinned = vec![];
    for i in ordered.into_iter().rev() {
        let s = areas[i];
        if s.pinned {
            pinned.push(s.geometry.clone());
        }
        let Some(g) = &remainder else { continue };
        if let Some(part) = k
            .overlay(g, &s.geometry, Overlay::Intersection)?
            .and_then(polygon)
        {
            if !s.pinned && matches!(s.value.kind, CoverKind::Woodland | CoverKind::Shrub) {
                woods.push(part);
            }
            remainder = k
                .overlay(g, &s.geometry, Overlay::Difference)?
                .and_then(polygon);
        }
    }
    if woods.is_empty() {
        return Ok(None);
    }
    let mut result = k.union_all(&woods)?.and_then(polygon);
    for lock in pinned {
        if let Some(g) = result {
            result = k.overlay(&g, &lock, Overlay::Difference)?.and_then(polygon);
        }
    }
    Ok(result)
}

fn subtract_masks(
    k: &dyn SpatialKernel,
    mut g: Geometry,
    masks: &[Geometry],
    index: &atlas_map::spatial::BoundsIndex,
) -> Result<Option<Geometry>, String> {
    for i in index.query(k.bounds(&g)?) {
        let Some(part) = k
            .overlay(&g, &masks[i], Overlay::Difference)?
            .and_then(polygon)
        else {
            return Ok(None);
        };
        g = part;
    }
    Ok(Some(g))
}

impl RegionalPlaces {
    pub fn realize_works(
        &mut self,
        d: &Domain<'_>,
        water: &WaterNetwork,
        towns: &Settlements,
        ways: &RegionalWays,
        c: &PlaceControls,
    ) -> Result<(), String> {
        if !c.works.permit_dams && !c.works.dams.is_empty() {
            return Err(
                "Constructing a requested dam requires permission to alter water and terrain"
                    .into(),
            );
        }
        let mut built = self.clone();
        let reservations = Reservations::new(d.kernel, towns, ways, &self.sites, water, &c.works)?;
        if c.works.permit_excavation {
            built.excavate(d, &reservations, &c.works)?;
        }
        if c.works.permit_dams {
            let mut planner = DamPlanner {
                d,
                water,
                towns,
                reservations,
                controls: c,
                built: &mut built,
            };
            planner.construct()?;
        }
        *self = built;
        Ok(())
    }
    fn excavate(
        &mut self,
        d: &Domain<'_>,
        reserved: &Reservations,
        c: &WorksControls,
    ) -> Result<(), String> {
        if !c.excavation_m.is_finite() || c.excavation_m <= 0. {
            return Err("Quarry excavation depth must be positive".into());
        }
        for site in self.sites.iter().filter(|s| s.kind == PlaceKind::Quarry) {
            if self.earthworks.iter().any(|a| a.cause == site.id) {
                continue;
            }
            let source = d
                .inputs
                .opportunities
                .iter()
                .find(|o| o.kind == OpportunityKind::Mineral && site.evidence.contains(&o.id));
            let Some(source) = source else { continue };
            if !d
                .kernel
                .relation(&source.geometry, &site.geometry, Predicate::Intersects)?
            {
                continue;
            }
            let Some(mut g) = d.workable(&site.geometry)? else {
                continue;
            };
            if let Some(mask) = &c.footprint {
                let Some(part) = d
                    .kernel
                    .overlay(&g, mask, Overlay::Intersection)?
                    .and_then(polygon)
                else {
                    continue;
                };
                g = part;
            }
            let Some(support) = reserved.available(d.kernel, g, site.id)? else {
                continue;
            };
            let axis = xy(d.kernel.interior_position(&support)?);
            let radius_m = (d.kernel.area(&support)? / std::f64::consts::PI).sqrt();
            if radius_m >= 1. {
                self.earthworks.push(Amendment {
                    cause: site.id,
                    kind: Earthwork::QuarryExcavation,
                    axis: point(axis),
                    support,
                    radius_m,
                    displacement_m: -c.excavation_m,
                });
            }
        }
        Ok(())
    }
    pub(super) fn inherit_works(&mut self, d: &Domain<'_>, parent: &Self) -> Result<(), String> {
        for record in &parent.mass_burials {
            if let Some(geometry) = d.clip_area(&record.geometry)? {
                self.mass_burials.push(MassBurial {
                    geometry,
                    ..record.clone()
                });
            }
        }
        for dam in &parent.dams {
            let Some(pool) = d.clip_area(&dam.reservoir.geometry)? else {
                continue;
            };
            let mut local = dam.clone();
            local.reservoir.geometry = pool;
            local.inlet = d.point_in_chart(dam.inlet);
            local.reservoir.spill = dam.reservoir.spill.map(|p| d.point_in_chart(p));
            local.reservoir.outlet.position = d.point_in_chart(local.reservoir.outlet.position);
            local.footprint = atlas_publication::features::chart::working(
                &dam.footprint,
                d.frame,
                d.wrap,
                d.kernel,
            )?;
            self.dams.push(local);
        }
        for op in &parent.earthworks {
            if let Some(support) = d.clip_area(&op.support)? {
                self.earthworks.push(Amendment {
                    support,
                    axis: atlas_publication::features::chart::working(
                        &op.axis, d.frame, d.wrap, d.kernel,
                    )?,
                    ..op.clone()
                });
            }
        }
        Ok(())
    }
    pub(super) fn bind_burials(
        &mut self,
        d: &Domain<'_>,
        towns: &Settlements,
        records: &[MassBurial],
    ) -> Result<(), String> {
        for record in records {
            if self.mass_burials.iter().any(|p| p.id == record.id) {
                continue;
            }
            if record.id == Id::NIL || !towns.centers.iter().any(|s| s.id == record.settlement) {
                return Err(
                    "A recorded burial needs an origin identity and an existing settlement".into(),
                );
            }
            shares(&[record.strength])?;
            let Some(geometry) = d.workable(&record.geometry)? else {
                return Err("Burial evidence requires dry ground".into());
            };
            let id = child(record.id, "burial ground");
            if self.sites.iter().any(|s| s.id == id) {
                return Err("Burial identity conflicts with a pinned place".into());
            }
            self.sites.push(Place {
                id,
                kind: PlaceKind::BurialGround,
                center: xy(d.kernel.interior_position(&geometry)?),
                geometry: geometry.clone(),
                sponsor: record.settlement,
                settlement: record.settlement,
                purpose: "recorded mass burial".into(),
                evidence: vec![record.id],
                access: None,
                condition: 0.,
                name: record.name.clone(),
            });
            self.mass_burials.push(MassBurial {
                geometry,
                ..record.clone()
            });
        }
        Ok(())
    }
    pub fn practices(
        &self,
        k: &dyn SpatialKernel,
        cultures: &Cultures,
    ) -> Result<Vec<Practice>, String> {
        let mut result = vec![];
        for site in &self.sites {
            if site.kind == PlaceKind::BurialGround {
                if let Some(record) = self
                    .mass_burials
                    .iter()
                    .find(|r| r.strength > 0. && site.evidence.contains(&r.id))
                {
                    result.push(Practice {
                        id: child(site.id, "burial brine"),
                        evidence: record.id,
                        kind: PracticeKind::DeathSite,
                        geometry: record.geometry.clone(),
                        strength: record.strength,
                        reach_m: k.area(&record.geometry)?.sqrt().max(1.),
                    });
                }
                continue;
            }
            if site.kind != PlaceKind::Sanctuary || site.condition <= 0. {
                continue;
            }
            let community = cultures.communities.iter().find(|c| {
                c.settlement == site.settlement
                    && c.affiliation == Affiliation::Faith
                    && c.members
                        .iter()
                        .any(|(id, share)| *id == site.sponsor && *share > 0.)
            });
            if community.is_some() && site.evidence.contains(&site.sponsor) {
                result.push(Practice {
                    id: child(site.id, "sustained magical practice"),
                    evidence: site.sponsor,
                    kind: PracticeKind::MaintainedBoundary,
                    geometry: site.geometry.clone(),
                    strength: site.condition,
                    reach_m: k.area(&site.geometry)?.sqrt().max(1.),
                });
            }
        }
        Ok(result)
    }
}

struct Reserved {
    id: Id,
    shape: Geometry,
}
struct Reservations {
    areas: Vec<Reserved>,
    index: atlas_map::spatial::BoundsIndex,
}
impl Reservations {
    fn new(
        k: &dyn SpatialKernel,
        towns: &Settlements,
        ways: &RegionalWays,
        sites: &[Place],
        water: &WaterNetwork,
        c: &WorksControls,
    ) -> Result<Self, String> {
        let mut reserved = Self {
            areas: vec![],
            index: Default::default(),
        };
        for (id, shape) in towns
            .centers
            .iter()
            .map(|s| (s.id, &s.envelope))
            .chain(sites.iter().map(|s| (s.id, &s.geometry)))
            .chain(water.lakes.iter().map(|l| (l.id, &l.geometry)))
            .chain(c.protected.iter().map(|g| (Id::NIL, g)))
        {
            reserved.add(k, id, shape.clone())?;
        }
        for way in &ways.segments {
            if let Some(g) = k.buffer(&way.geometry, 2.)? {
                reserved.add(k, way.id, g)?;
            }
        }
        Ok(reserved)
    }
    fn add(&mut self, k: &dyn SpatialKernel, id: Id, shape: Geometry) -> Result<(), String> {
        self.index.push(k.bounds(&shape)?);
        self.areas.push(Reserved { id, shape });
        Ok(())
    }
    fn conflict(&self, k: &dyn SpatialKernel, g: &Geometry) -> Result<Option<Id>, String> {
        for i in self.index.query(k.bounds(g)?) {
            let lock = &self.areas[i];
            if k.relation(&lock.shape, g, Predicate::Intersects)? {
                return Ok(Some(lock.id));
            }
        }
        Ok(None)
    }
    fn available(
        &self,
        k: &dyn SpatialKernel,
        mut g: Geometry,
        owner: Id,
    ) -> Result<Option<Geometry>, String> {
        for i in self.index.query(k.bounds(&g)?) {
            let lock = &self.areas[i];
            if lock.id == owner {
                continue;
            }
            let Some(part) = k
                .overlay(&g, &lock.shape, Overlay::Difference)?
                .and_then(polygon)
            else {
                return Ok(None);
            };
            g = part;
        }
        Ok(Some(g))
    }
}

struct DamPlanner<'a, 'b> {
    d: &'a Domain<'b>,
    water: &'a WaterNetwork,
    towns: &'a Settlements,
    reservations: Reservations,
    controls: &'a PlaceControls,
    built: &'a mut RegionalPlaces,
}
impl DamPlanner<'_, '_> {
    fn construct(&mut self) -> Result<(), String> {
        for dam in &self.built.dams {
            self.reservations
                .add(self.d.kernel, dam.id, dam.reservoir.geometry.clone())?;
        }
        for request in &self.controls.works.dams {
            if let Some(why) = self.propose(request)? {
                return Err(why);
            }
        }
        if self.controls.works.dams.is_empty() && self.controls.density > 0. {
            self.seek_sites()?;
        }
        Ok(())
    }
    fn seek_sites(&mut self) -> Result<(), String> {
        let index = self.d.kernel.index(
            &self
                .water
                .reaches
                .iter()
                .map(|r| r.geometry.clone())
                .collect::<Vec<_>>(),
        )?;
        for town in &self.towns.centers {
            if town.development < 0.35 + 0.5 * self.controls.rarity
                || self.built.dams.iter().any(|d| {
                    self.built
                        .sites
                        .iter()
                        .any(|s| s.id == d.id && s.settlement == town.id)
                })
            {
                continue;
            }
            let Some((i, distance)) = index.nearest_with_distance(Position::XY(town.center))?
            else {
                continue;
            };
            if distance > town.reach_m {
                continue;
            }
            let reach = &self.water.reaches[i];
            if !matches!(reach.geometry, Geometry::LineString { .. }) {
                continue;
            }
            let station = self
                .d
                .kernel
                .line_fraction(&reach.geometry, Position::XY(town.center))?
                .clamp(0.15, 0.85);
            let request = DamRequest {
                id: child(reach.id, "regional impoundment"),
                settlement: town.id,
                reach: reach.id,
                station,
                rise_m: (1. + self.controls.scale * 5.)
                    .min((reach.stages_m[0] - reach.stages_m[1]) * station * 0.5),
                name: None,
            };
            self.propose(&request)?;
        }
        Ok(())
    }
    fn propose(&mut self, req: &DamRequest) -> Result<Option<String>, String> {
        if let Some(existing) = self.built.dams.iter().find(|d| d.id == req.id) {
            return Ok((existing.reach != req.reach)
                .then(|| "Inherited dam is bound to a different reach".into()));
        }
        if self.built.sites.iter().any(|s| s.id == req.id) {
            return Ok(Some(
                "Dam identity conflicts with another reserved place".into(),
            ));
        }
        if self.built.dams.iter().any(|d| d.reach == req.reach) {
            return Ok(Some(
                "Another accepted work already impounds this reach".into(),
            ));
        }
        let Some(town) = self.towns.centers.iter().find(|t| t.id == req.settlement) else {
            return Ok(Some(
                "Dam requires an existing sponsoring settlement".into(),
            ));
        };
        let Some(reach) = self.water.reaches.iter().find(|r| r.id == req.reach) else {
            return Ok(Some("Dam requires an accepted river reach".into()));
        };
        let Some((dam, op)) = reservoir::propose(self.d, req, reach, self.water)? else {
            return Ok(Some("The requested reach lacks a bounded inundation basin and a viable downstream outlet".into()));
        };
        let sill = dam
            .reservoir
            .spill
            .ok_or("Impoundment requires an outlet")?;
        if dist(town.center, sill) > town.reach_m {
            return Ok(Some(
                "Dam is outside its sponsor's area of interaction".into(),
            ));
        }
        for shape in [&dam.footprint, &dam.reservoir.geometry] {
            if let Some(mask) = &self.controls.works.footprint {
                if !self.d.kernel.relation(mask, shape, Predicate::Covers)? {
                    return Ok(Some(
                        "Dam or reservoir extends beyond the approved work footprint".into(),
                    ));
                }
            }
            if let Some(id) = self.reservations.conflict(self.d.kernel, shape)? {
                return Ok(Some(format!(
                    "Dam or reservoir conflicts with a protected feature ({id:?})"
                )));
            }
            if !self
                .d
                .kernel
                .relation(&self.d.outline, shape, Predicate::Covers)?
            {
                return Ok(Some(
                    "The chart cannot contain the full proposed work".into(),
                ));
            }
        }
        self.reservations
            .add(self.d.kernel, dam.id, dam.footprint.clone())?;
        self.reservations
            .add(self.d.kernel, dam.id, dam.reservoir.geometry.clone())?;
        self.built.sites.push(Place {
            id: req.id,
            kind: PlaceKind::Dam,
            geometry: dam.footprint.clone(),
            center: sill,
            settlement: town.id,
            sponsor: town.id,
            evidence: vec![reach.id, dam.reservoir.id],
            access: None,
            condition: self.controls.condition,
            name: req.name.clone(),
            purpose: "water storage and regulated downstream release".into(),
        });
        self.built.earthworks.push(op);
        self.built.dams.push(dam);
        Ok(None)
    }
}
