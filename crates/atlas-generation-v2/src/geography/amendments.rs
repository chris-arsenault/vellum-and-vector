use super::*;
use crate::crafts::Magic;
use crate::{elevation::Terrain, hydrology::Amendment};
use atlas_map::Bounds;
use std::borrow::Cow;

impl Geology {
    /// The crafts a published map shows; none before any craft runs.
    pub fn published_magic(&self) -> Option<Magic<'_>> {
        let magic = Magic::of(self);
        (!magic.is_empty()).then_some(magic)
    }
    pub fn effective_cover(
        &self,
        k: &dyn SpatialKernel,
        consumer: Option<ProcessId>,
    ) -> Result<Cow<'_, Cover>, String> {
        use crate::ecology::{CoverChange, CoverKind};
        let mut cover = Cow::Borrowed(Cover::require(self)?);
        let precedes = |owner| consumer.is_none_or(|id| owner < id);
        if let Some(farms) = WorkingLand::get(self).filter(|_| precedes(WorkingLand::ID)) {
            for change in &farms.clearings {
                cover = Cow::Owned(cover.amended(k, change)?);
            }
        }
        if let Some(places) = RegionalPlaces::get(self).filter(|_| precedes(RegionalPlaces::ID)) {
            for change in &places.clearings {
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
        magic: &Magic<'_>,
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
        magic: &Magic<'_>,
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
        consumer: Option<ProcessId>,
    ) -> Result<Arc<Terrain>, String> {
        use crate::elevation::SurfaceChange;
        let precedes = |owner| consumer.is_none_or(|consumer| owner < consumer);
        let mut terrain = self.terrain()?.clone();
        if precedes(IceGeography::ID) {
            let land = self.land_before(k, consumer)?;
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
        self.append_detail_changes(consumer, &mut terrain);
        Ok(terrain)
    }

    fn append_detail_changes(&self, consumer: Option<ProcessId>, terrain: &mut Arc<Terrain>) {
        use crate::elevation::SurfaceChange;
        let precedes = |owner| consumer.is_none_or(|consumer| owner < consumer);
        if let Some(ice) = IceGeography::get(self)
            .filter(|ice| precedes(IceGeography::ID) && !ice.detail_triggers.is_empty())
        {
            Arc::make_mut(terrain)
                .earthworks
                .push(SurfaceChange::Detail(ice.detail_triggers.clone().into()));
        }
        if let Some(water) = WaterNetwork::get(self)
            .filter(|w| precedes(WaterNetwork::ID) && !w.detail_triggers.is_empty())
        {
            Arc::make_mut(terrain)
                .earthworks
                .push(SurfaceChange::Detail(water.detail_triggers.clone().into()));
        }
    }
    pub fn effective_land(
        &self,
        k: &dyn SpatialKernel,
    ) -> Result<Arc<crate::continents::Continents>, String> {
        self.land_before(k, None)
    }
    /// The land as `consumer` sees it: every coast change made before it applied.
    pub(super) fn land_before(
        &self,
        k: &dyn SpatialKernel,
        consumer: Option<ProcessId>,
    ) -> Result<Arc<crate::continents::Continents>, String> {
        // The land a consumer sees follows from the land and the ice, water and crafts
        // before it: every consumer after the same of those sees the same land.
        let precedes = |owner| consumer.is_none_or(|consumer| owner < consumer);
        let crafts: Vec<ProcessId> = Magic::of(self).crafts().map(|(owner, _)| owner).collect();
        let mut key = vec![];
        for (owner, revision) in &self.products {
            let owner = process_of(owner);
            let land = owner == ProcessId::LandmassTopology;
            let shaping = land
                || owner == IceGeography::ID
                || owner == WaterNetwork::ID
                || crafts.contains(&owner);
            if shaping && (land || precedes(owner)) {
                key.extend(revision.id.to_bytes());
            }
        }
        let key = atlas_map::Id::v5(atlas_map::Id::from_name("land before"), &key);
        self.derived.get_or(key, || self.shape_land(k, consumer))
    }
    fn shape_land(
        &self,
        k: &dyn SpatialKernel,
        consumer: Option<ProcessId>,
    ) -> Result<Arc<crate::continents::Continents>, String> {
        use crate::continents::Landmass;
        use crate::crafts::WorldChange;
        use atlas_map::spatial::Predicate;
        let precedes = |owner| consumer.is_none_or(|consumer| owner < consumer);
        let mut land = self.land()?.clone();
        // Ground ice wore or pressed below the sea where it opens onto it, fjords and
        // drowned lowlands, and coasts the crafts wore away.
        let magic = Magic::of(self);
        let mut drowned: Vec<&atlas_map::Geometry> = IceGeography::get(self)
            .into_iter()
            .flat_map(|ice| ice.records.iter())
            .filter(|f| f.kind == "drowned-ground")
            .map(|f| &f.geometry)
            .collect();
        drowned.extend(magic.changes().filter_map(|(owner, x)| match x {
            WorldChange::Coast { geometry, .. } if precedes(owner) => Some(geometry),
            _ => None,
        }));
        if !drowned.is_empty() {
            drown(k, Arc::make_mut(&mut land), &drowned)?;
        }
        let Some(water) = WaterNetwork::get(self) else {
            return Ok(land);
        };
        // Ground the water left above the sea joins the land it touches, all of it in one
        // union per landmass, or stands as an island of its own.
        let mut joining: std::collections::BTreeMap<usize, Vec<atlas_map::Geometry>> =
            Default::default();
        let mut islands = vec![];
        let bounds: Vec<_> = land
            .land
            .iter()
            .map(|m| k.bounds(&m.geometry))
            .collect::<Result<_, _>>()?;
        for f in water
            .landforms
            .iter()
            .filter(|f| f.kind == "emergent-shore")
        {
            let fb = k.bounds(&f.geometry)?;
            let mut contact = None;
            for (idx, mass) in land.land.iter().enumerate() {
                if crate::spatial::intersects(bounds[idx], fb)
                    && k.relation(&mass.geometry, &f.geometry, Predicate::Intersects)?
                {
                    contact = Some(idx);
                    break;
                }
            }
            match contact {
                Some(idx) if land.land[idx].pinned => {}
                Some(idx) => joining.entry(idx).or_default().push(f.geometry.clone()),
                None => islands.push(Arc::new(Landmass {
                    id: atlas_map::Id::v5(f.id, b"emergent island"),
                    geometry: f.geometry.clone(),
                    pinned: false,
                    origin: Default::default(),
                    reaches: Vec::new(),
                })),
            }
        }
        if joining.is_empty() && islands.is_empty() {
            return Ok(land);
        }
        let masses = &mut Arc::make_mut(&mut land).land;
        for (idx, mut parts) in joining {
            parts.push(masses[idx].geometry.clone());
            let merged = k
                .union_all(&parts)?
                .and_then(atlas_map::regions::polygon)
                .ok_or("Accretion has no land surface")?;
            Arc::make_mut(&mut masses[idx]).geometry = merged;
        }
        masses.extend(islands);
        Ok(land)
    }
    fn grades(&self) -> impl Iterator<Item = (ProcessId, Vec<crate::street::Grade>)> {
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
    ) -> impl Iterator<Item = (ProcessId, Vec<(atlas_map::Id, &atlas_map::Geometry)>)> {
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
    pub fn terrain_operations(&self) -> impl Iterator<Item = (ProcessId, &[Amendment])> {
        self.hydrological_operations()
            .chain(
                crate::crafts::Magic::of(self)
                    .crafts()
                    .map(|(owner, c)| (owner, c.earthworks.as_slice()))
                    .filter(|(_, ops)| !ops.is_empty())
                    .collect::<Vec<_>>(),
            )
            .chain(
                RegionalPlaces::get(self)
                    .map(|p| (RegionalPlaces::ID, p.earthworks.as_slice()))
                    .filter(|(_, ops)| !ops.is_empty()),
            )
    }
    fn hydrological_operations(&self) -> impl Iterator<Item = (ProcessId, &[Amendment])> {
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
        let mut base = self
            .revision(ProcessId::Elevation)
            .ok_or("Missing base terrain")?
            .id;
        let mut result = vec![];
        for (owner, operations) in self.changed_surfaces() {
            let cause = &self.products[owner.owner()];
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
                owner: ProcessId::Elevation.owner().into(),
                producer: owner.owner().into(),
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
/// Each unpinned landmass loses, in one cut, all the drowned ground that reaches it.
fn drown(
    k: &dyn SpatialKernel,
    land: &mut crate::continents::Continents,
    drowned: &[&atlas_map::Geometry],
) -> Result<(), String> {
    use atlas_map::spatial::{Overlay, Predicate};
    let bounds: Vec<_> = drowned
        .iter()
        .map(|g| k.bounds(g))
        .collect::<Result<_, _>>()?;
    for mass in land.land.iter_mut().filter(|m| !m.pinned) {
        let b = k.bounds(&mass.geometry)?;
        let mut seas = vec![];
        for (sea, sb) in drowned.iter().zip(&bounds) {
            if crate::spatial::intersects(b, *sb)
                && k.relation(&mass.geometry, sea, Predicate::Intersects)?
            {
                seas.push((*sea).clone());
            }
        }
        if seas.is_empty() {
            continue;
        }
        let Some(sea) = k.union_all(&seas)? else {
            continue;
        };
        if let Some(left) = k
            .overlay(&mass.geometry, &sea, Overlay::Difference)?
            .and_then(atlas_map::regions::polygon)
        {
            Arc::make_mut(mass).geometry = left;
        }
    }
    Ok(())
}
