use super::chronicle::PlaceStatus;
use super::*;
use crate::{
    crafts::{Practice, PracticeKind},
    ecology::{CoverChange, CoverKind},
    hydrology::{Amendment, Earthwork, Lake, Reach, WaterNetwork},
};
use atlas_catalogue::Closed;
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
            permit_dams: true,
            permit_excavation: true,
            excavation_m: 3.,
            dams: vec![],
            footprint: None,
            protected: vec![],
        }
    }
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
        let prev_sites = self.sites.len();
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
        if built.sites.len() > prev_sites {
            let (cw_set, cw_ground) = super::crossings_works::resolve_crossings_and_works(
                d,
                d.scale(),
                water,
                towns,
                ways,
                &built.sites,
                0xDA11_5EED,
                Some(&built.crossings_works).filter(|s| !s.is_empty()),
            )?;
            built.crossings_works = cw_set;
            for op in cw_ground {
                if !built.earthworks.iter().any(|e| e.cause == op.cause) {
                    built.earthworks.push(op);
                }
            }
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
        for site in self.sites.iter().filter(|s| {
            s.kind.item().excavates || (s.kind == PlaceKind::Mine && s.purpose.contains("placer"))
        }) {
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
                self.clearings.push(CoverChange {
                    cause: site.id,
                    footprint: support.clone(),
                    kind: CoverKind::Clearing,
                });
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
        for clearing in &parent.clearings {
            if let Some(footprint) = d.clip_area(&clearing.footprint)? {
                self.clearings.push(CoverChange {
                    footprint,
                    ..clearing.clone()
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
                archetype: None,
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
    /// What people do at places that crafts grow from: the dead laid in numbers, and
    /// holy ground walked by the faithful of a vowed faith.
    pub fn practices(
        &self,
        k: &dyn SpatialKernel,
        settlements: &Settlements,
        cultures: &Cultures,
    ) -> Result<Vec<Practice>, String> {
        let mut result = vec![];
        for site in &self.sites {
            if matches!(
                site.kind,
                PlaceKind::BurialGround | PlaceKind::Battlefield | PlaceKind::Ruin
            ) {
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
            if !matches!(site.kind, PlaceKind::Sanctuary | PlaceKind::Temple)
                || site.condition <= 0.
            {
                continue;
            }
            if !cultures.get_faith(site.sponsor).is_some_and(|f| f.vow) {
                continue;
            }
            let community = settlements.centers.iter().find(|c| {
                c.id == site.settlement
                    && c.community
                        .faiths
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
            if town.status == PlaceStatus::Ruined {
                continue;
            }
            let qualified = if self.d.detail == Detail::World {
                town.order >= Order::City
                    && town.census.unwrap_or(0) >= 30_000
                    && town.development >= 0.50 + 0.35 * self.controls.rarity
            } else {
                town.order >= Order::Town && town.development >= 0.45 + 0.40 * self.controls.rarity
            };
            if !qualified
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
            archetype: None,
        });
        self.built.clearings.push(CoverChange {
            cause: dam.id,
            footprint: dam.reservoir.geometry.clone(),
            kind: CoverKind::Clearing,
        });
        self.built.clearings.push(CoverChange {
            cause: dam.id,
            footprint: dam.footprint.clone(),
            kind: CoverKind::Clearing,
        });
        self.built.earthworks.push(op);
        self.built.dams.push(dam);
        Ok(None)
    }
}
