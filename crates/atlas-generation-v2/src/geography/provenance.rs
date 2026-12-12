use super::*;
use crate::crafts::{Magic, WorldChange};
use atlas_map::{Bounds, Geometry, Id};
use std::collections::BTreeMap;

/// What each process changed of each product it does not own, by (owner, producer).
type Changes<'a> = BTreeMap<(ProcessId, ProcessId), Vec<(Id, &'a Geometry)>>;

impl Geology {
    /// Immutable source products remain available to earlier consumers after later owners
    /// alter their local effective values. GIS records both sides of each such alteration.
    pub fn geographic_amendments(
        &self,
        k: &dyn SpatialKernel,
        magic: Option<&Magic<'_>>,
    ) -> Result<Vec<Revision<Vec<Id>>>, String> {
        let mut changes = Changes::new();
        if let Some(magic) = magic {
            Self::craft_changes(magic, &mut changes);
        }
        self.water_changes(&mut changes);
        self.construction_changes(&mut changes);
        self.amendment_history(k, changes)
    }
    /// Each craft's bindings of sources to their media, and the changes it commanded of
    /// products it does not own.
    fn craft_changes<'a>(magic: &Magic<'a>, changes: &mut Changes<'a>) {
        for (craft, product) in magic.crafts() {
            for b in &product.bindings {
                changes
                    .entry((MagicSources::ID, craft))
                    .or_default()
                    .push((b.id, &b.geometry));
            }
            for x in &product.changes {
                let owner = match x {
                    WorldChange::PreserveIce { .. } | WorldChange::MeltIce { .. } => {
                        IceGeography::ID
                    }
                    WorldChange::WarmWater { .. } | WorldChange::RootedBanks { .. } => {
                        WaterNetwork::ID
                    }
                    WorldChange::Rock { .. } => ProcessId::GeologicalProvinces,
                    WorldChange::Coast { .. } => ProcessId::LandmassTopology,
                };
                changes
                    .entry((owner, craft))
                    .or_default()
                    .push((x.target().unwrap_or(x.cause()), x.geometry()));
            }
        }
    }
    fn water_changes<'a>(&'a self, changes: &mut Changes<'a>) {
        let Some(water) = WaterNetwork::get(self) else {
            return;
        };
        for w in water
            .landforms
            .iter()
            .filter(|w| w.kind == "emergent-shore")
        {
            changes
                .entry((ProcessId::LandmassTopology, WaterNetwork::ID))
                .or_default()
                .push((w.id, &w.geometry));
        }
    }
    fn construction_changes<'a>(&'a self, changes: &mut Changes<'a>) {
        if let Some(farms) = WorkingLand::get(self) {
            for c in &farms.clearings {
                changes
                    .entry((Cover::ID, WorkingLand::ID))
                    .or_default()
                    .push((Id::v5(c.cause, b"effective cover"), &c.footprint));
            }
        }
        if let Some(places) = RegionalPlaces::get(self) {
            for d in &places.dams {
                changes
                    .entry((WaterNetwork::ID, RegionalPlaces::ID))
                    .or_default()
                    .push((d.reservoir.id, &d.reservoir.geometry));
            }
        }
        if let Some(buildings) = Premises::get(self) {
            for (cause, g) in buildings.cover_clearance() {
                changes
                    .entry((Cover::ID, Premises::ID))
                    .or_default()
                    .push((Id::v5(cause, b"effective cover"), g));
            }
        }
        if let Some(works) = LocalWorks::get(self) {
            for r in &works.millraces {
                let changes = changes
                    .entry((WaterNetwork::ID, LocalWorks::ID))
                    .or_default();
                changes.push((r.reach, &r.support));
                changes.extend(
                    [
                        "millrace",
                        "bypassed reach",
                        "tailwater reach",
                        "race surface",
                        "mill-intake",
                        "mill-tailrace",
                    ]
                    .map(|key| (Id::v5(r.mill, key.as_bytes()), &r.support)),
                );
            }
        }
    }
    fn amendment_history(
        &self,
        k: &dyn SpatialKernel,
        changes: Changes<'_>,
    ) -> Result<Vec<Revision<Vec<Id>>>, String> {
        let mut grouped: Vec<_> = changes.into_iter().collect();
        grouped.sort_by_key(|((_, producer), _)| *producer);
        let mut bases = BTreeMap::new();
        let mut revisions = vec![];
        for ((owner, producer), features) in grouped {
            let (Some(cause), Some(owner_rev)) = (self.revision(producer), self.revision(owner))
            else {
                continue;
            };
            let base = *bases.entry(owner).or_insert(owner_rev.id);
            let mut extent = k.bounds(features[0].1)?;
            for (_, g) in features.iter().skip(1) {
                let b = k.bounds(g)?;
                extent = Bounds(
                    extent.0.min(b.0),
                    extent.1.min(b.1),
                    extent.2.max(b.2),
                    extent.3.max(b.3),
                );
            }
            let origin = Origin {
                owner: owner.owner().into(),
                producer: producer.owner().into(),
                base: Some(base),
                cause: Some(cause.id),
                inputs: vec![base, cause.id],
                change: Change::Local(extent),
                notices: Default::default(),
                ..cause.origin.clone()
            };
            let revision =
                Revision::create(origin, features.into_iter().map(|(id, _)| id).collect())?;
            bases.insert(owner, revision.id);
            revisions.push(revision);
        }
        Ok(revisions)
    }
}
