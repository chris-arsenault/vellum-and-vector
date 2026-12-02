use super::*;
use crate::manifestations::{Practice, PracticeKind};
use crate::{elevation::Terrain, geology::HEIGHT, hydrology::Amendment};
use atlas_map::Bounds;
use std::borrow::Cow;

impl Stage<'_> {
    /// Maintained sacred sites acquire an influence only after an actual community and
    /// its place of worship exist. Upstream physical generation keeps its earlier revision.
    pub fn settled_magic<'a>(
        &self,
        k: &dyn SpatialKernel,
        g: &'a Geology,
    ) -> Result<Cow<'a, Manifestations>, String> {
        let early = Manifestations::require(g)?;
        let Some(places) = RegionalPlaces::get(g) else {
            return Ok(Cow::Borrowed(early));
        };
        let Some(cultures) = Cultures::get(g) else {
            return Ok(Cow::Borrowed(early));
        };
        let practices = places.practices(k, cultures)?;
        if practices.is_empty() {
            return Ok(Cow::Borrowed(early));
        }
        let mut effective = early.clone();
        effective.apply_practices(k, &practices, &self.controls::<Manifestations>()?)?;
        Ok(Cow::Owned(effective))
    }
    /// The magic a published map shows; none before the magical landscapes stage runs.
    pub fn published_magic<'a>(
        &self,
        k: &dyn SpatialKernel,
        g: &'a Geology,
    ) -> Result<Option<Cow<'a, Manifestations>>, String> {
        if Manifestations::get(g).is_none() {
            return Ok(None);
        }
        let mut magic = self.settled_magic(k, g)?;
        if let Some(services) = LocalWorks::get(g) {
            let mut practices = Vec::new();
            for s in &services.sites {
                if s.kind != crate::street::ServiceKind::Shrine || s.condition <= 0. {
                    continue;
                }
                if let Some(community) = s.evidence {
                    practices.push(Practice {
                        id: atlas_map::Id::v5(s.id, b"sustained magical practice"),
                        evidence: community,
                        kind: PracticeKind::MaintainedBoundary,
                        geometry: s.geometry.clone(),
                        reach_m: k.area(&s.geometry)?.sqrt().max(1.),
                        strength: s.condition.clamp(0., 1.),
                    });
                }
            }
            if !practices.is_empty() {
                magic.to_mut().apply_practices(
                    k,
                    &practices,
                    &self.controls::<Manifestations>()?,
                )?;
            }
        }
        Ok(Some(magic))
    }
}

impl Geology {
    pub fn effective_cover(
        &self,
        k: &dyn SpatialKernel,
        consumer: Option<&str>,
    ) -> Result<Cow<'_, Cover>, String> {
        use crate::ecology::{CoverChange, CoverKind};
        let mut cover = Cow::Borrowed(Cover::require(self)?);
        let precedes = |owner| consumer.is_none_or(|id| order(owner) < order(id));
        if let Some(farms) = WorkingLand::get(self).filter(|_| precedes(WorkingLand::ID)) {
            for change in &farms.clearings {
                cover = Cow::Owned(cover.amended(k, change)?);
            }
        }
        if let Some(buildings) = Premises::get(self).filter(|_| precedes(Premises::ID)) {
            for (cause, shape) in buildings.cover_clearance() {
                let change = CoverChange {
                    cause,
                    footprint: shape.clone(),
                    kind: CoverKind::Clearing,
                };
                cover = Cow::Owned(cover.amended(k, &change)?);
            }
        }
        Ok(cover)
    }
    pub fn settled_water(
        &self,
        k: &dyn SpatialKernel,
        magic: &Manifestations,
    ) -> Result<WaterNetwork, String> {
        let water = magic.effective_water(k, WaterNetwork::require(self)?)?;
        match RegionalPlaces::get(self).filter(|p| !p.dams.is_empty()) {
            Some(p) => p.effective_water(k, &water),
            None => Ok(water),
        }
    }
    pub fn published_water(
        &self,
        k: &dyn SpatialKernel,
        magic: &Manifestations,
    ) -> Result<WaterNetwork, String> {
        let water = self.settled_water(k, magic)?;
        match LocalWorks::get(self).filter(|s| !s.millraces.is_empty()) {
            Some(works) => works.effective_water(k, &water),
            None => Ok(water),
        }
    }
    /// The original elevation stays available to climate and ice. Later owners see the
    /// terrain with the approved ice and water operations applied once in causal order.
    pub fn effective_terrain(&self, k: &dyn SpatialKernel) -> Result<Arc<Terrain>, String> {
        self.terrain_before(k, None)
    }
    pub(super) fn terrain_before(
        &self,
        k: &dyn SpatialKernel,
        consumer: Option<&str>,
    ) -> Result<Arc<Terrain>, String> {
        use crate::elevation::SurfaceChange;
        let precedes =
            |owner| consumer.is_none_or(|consumer| super::order(owner) < super::order(consumer));
        let mut terrain = self.terrain()?.clone();
        if precedes(WaterNetwork::ID) {
            let land = self.effective_land(k)?;
            if !Arc::ptr_eq(&land, &terrain.continents) {
                let t = Arc::make_mut(&mut terrain);
                t.earthworks
                    .push(SurfaceChange::OriginalCoast(t.continents.clone()));
                t.continents = land;
            }
        }
        // Ground ice reshaped, then ground water reshaped, as later owners see it.
        let reshaped = [
            IceGeography::get(self)
                .and_then(|ice| ice.reshaping.clone().map(|r| (IceGeography::ID, r))),
            WaterNetwork::get(self)
                .and_then(|water| water.reshaping.clone().map(|r| (WaterNetwork::ID, r))),
        ];
        for (owner, field) in reshaped.into_iter().flatten() {
            if precedes(owner) {
                Arc::make_mut(&mut terrain)
                    .earthworks
                    .push(SurfaceChange::Reshaping(field));
            }
        }
        for (owner, ops) in self.terrain_operations() {
            if precedes(owner) {
                Arc::make_mut(&mut terrain)
                    .earthworks
                    .push(SurfaceChange::Displacement(ops.into()));
            }
        }
        for (owner, ops) in self.grades() {
            if precedes(owner) {
                Arc::make_mut(&mut terrain)
                    .earthworks
                    .push(SurfaceChange::Grading(ops.into()));
            }
        }
        Ok(terrain)
    }
    pub fn effective_land(
        &self,
        k: &dyn SpatialKernel,
    ) -> Result<Arc<crate::continents::Continents>, String> {
        use crate::continents::Landmass;
        use atlas_map::spatial::Predicate;
        let mut land = self.land()?.clone();
        // Ground ice wore or pressed below the sea where it opens onto it: fjords and
        // drowned lowlands.
        let drowned: Vec<&atlas_map::Geometry> = IceGeography::get(self)
            .into_iter()
            .flat_map(|ice| ice.records.iter())
            .filter(|f| f.kind == "drowned-ground")
            .map(|f| &f.geometry)
            .collect();
        for sea in drowned {
            let masses = &mut Arc::make_mut(&mut land).land;
            for mass in masses.iter_mut().filter(|m| !m.pinned) {
                if !k.relation(&mass.geometry, sea, Predicate::Intersects)? {
                    continue;
                }
                if let Some(left) = k
                    .overlay(&mass.geometry, sea, atlas_map::spatial::Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon)
                {
                    Arc::make_mut(mass).geometry = left;
                }
            }
        }
        let Some(water) = WaterNetwork::get(self) else {
            return Ok(land);
        };
        for f in water
            .landforms
            .iter()
            .filter(|f| f.kind == "emergent-shore")
        {
            let mut contact = None;
            for (idx, mass) in land.land.iter().enumerate() {
                if k.relation(&mass.geometry, &f.geometry, Predicate::Intersects)? {
                    contact = Some(idx);
                    break;
                }
            }
            let masses = &mut Arc::make_mut(&mut land).land;
            if let Some(idx) = contact {
                if masses[idx].pinned {
                    continue;
                }
                let merged = k
                    .overlay(
                        &masses[idx].geometry,
                        &f.geometry,
                        atlas_map::spatial::Overlay::Union,
                    )?
                    .and_then(atlas_map::regions::polygon)
                    .ok_or("Accretion has no land surface")?;
                Arc::make_mut(&mut masses[idx]).geometry = merged;
            } else {
                masses.push(Arc::new(Landmass {
                    id: atlas_map::Id::v5(f.id, b"emergent island"),
                    geometry: f.geometry.clone(),
                    pinned: false,
                    origin: Default::default(),
                }));
            }
        }
        Ok(land)
    }
    fn grades(&self) -> impl Iterator<Item = (&'static str, Vec<crate::street::Grade>)> {
        [
            AccessNetwork::get(self).map(|a| (AccessNetwork::ID, a.grade_operations())),
            Premises::get(self).map(|a| (Premises::ID, a.grade_operations())),
            LocalWorks::get(self).map(|a| (LocalWorks::ID, a.grade_operations())),
        ]
        .into_iter()
        .flatten()
        .filter(|(_, a)| !a.is_empty())
    }
    pub fn changed_surfaces(
        &self,
    ) -> impl Iterator<Item = (&'static str, Vec<(atlas_map::Id, &atlas_map::Geometry)>)> {
        let cut = self
            .terrain_operations()
            .map(|(id, ops)| (id, ops.iter().map(|op| (op.cause, &op.support)).collect()));
        let roads = AccessNetwork::get(self).map(|a| {
            (
                AccessNetwork::ID,
                a.grades
                    .iter()
                    .map(|g| (g.cause, &g.support))
                    .collect::<Vec<_>>(),
            )
        });
        let buildings = Premises::get(self).map(|p| {
            (
                Premises::ID,
                p.foundations
                    .iter()
                    .filter(|f| f.height_m.is_some())
                    .map(|f| (f.building, &f.support))
                    .collect::<Vec<_>>(),
            )
        });
        let millraces = LocalWorks::get(self).map(|w| {
            (
                LocalWorks::ID,
                w.millraces
                    .iter()
                    .map(|r| (r.mill, &r.bed))
                    .collect::<Vec<_>>(),
            )
        });
        cut.chain(
            [roads, buildings, millraces]
                .into_iter()
                .flatten()
                .filter(|(_, ops)| !ops.is_empty()),
        )
    }
    pub fn terrain_operations(&self) -> impl Iterator<Item = (&'static str, &[Amendment])> {
        self.hydrological_operations()
            .chain(
                Manifestations::get(self)
                    .map(|m| (Manifestations::ID, m.earthworks.as_slice()))
                    .filter(|(_, ops)| !ops.is_empty()),
            )
            .chain(
                RegionalPlaces::get(self)
                    .map(|p| (RegionalPlaces::ID, p.earthworks.as_slice()))
                    .filter(|(_, ops)| !ops.is_empty()),
            )
    }
    fn hydrological_operations(&self) -> impl Iterator<Item = (&'static str, &[Amendment])> {
        [
            IceGeography::get(self).map(|ice| (IceGeography::ID, ice.amendments.as_slice())),
            WaterNetwork::get(self).map(|water| (WaterNetwork::ID, water.amendments.as_slice())),
        ]
        .into_iter()
        .flatten()
        .filter(|(_, ops)| !ops.is_empty())
    }
    /// Describe the effective elevation revisions using the same revision identity as the
    /// rest of the checkpoint. The operation payload already lives in its producing revision.
    pub fn terrain_revisions(&self, k: &dyn SpatialKernel) -> Result<Vec<Revision<()>>, String> {
        let mut base = self.products.get(HEIGHT).ok_or("Missing base terrain")?.id;
        let mut result = vec![];
        for (owner, operations) in self.changed_surfaces() {
            let cause = &self.products[owner];
            let mut extent = k.bounds(operations[0].1)?;
            for (_, support) in &operations[1..] {
                let b = k.bounds(support)?;
                extent = Bounds(
                    extent.0.min(b.0),
                    extent.1.min(b.1),
                    extent.2.max(b.2),
                    extent.3.max(b.3),
                );
            }
            let origin = Origin {
                owner: HEIGHT.into(),
                producer: owner.into(),
                base: Some(base),
                cause: Some(cause.id),
                change: Change::Local(extent),
                inputs: vec![base, cause.id],
                notices: Default::default(),
                ..cause.origin.clone()
            };
            let revision = Revision::create(origin, ())?;
            base = revision.id;
            result.push(revision);
        }
        Ok(result)
    }
}
