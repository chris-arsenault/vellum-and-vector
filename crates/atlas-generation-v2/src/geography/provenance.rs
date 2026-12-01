use super::*;
use crate::{
    geology::{LAND, ROCK},
    manifestations::PhysicalEffect,
};
use atlas_map::{Bounds, Geometry, Id};
use std::collections::{BTreeMap, BTreeSet};

type Changes<'a> = BTreeMap<(&'static str, &'static str), Vec<(Id, &'a Geometry)>>;

impl Geology {
    /// Immutable source products remain available to earlier consumers after later owners
    /// alter their local effective values. GIS records both sides of each such alteration.
    pub fn geographic_amendments(
        &self,
        k: &dyn SpatialKernel,
        published: Option<&Manifestations>,
    ) -> Result<Vec<Revision<Vec<Id>>>, String> {
        let mut changes = Changes::new();
        let (Some(early), Some(published)) = (Manifestations::get(self), published) else {
            return Ok(vec![]);
        };
        self.physical_changes(early, &mut changes)?;
        self.construction_changes(&mut changes);
        self.practice_changes(early, published, &mut changes);
        self.amendment_history(k, changes)
    }
    fn physical_changes<'a>(
        &'a self,
        early: &'a Manifestations,
        changes: &mut Changes<'a>,
    ) -> Result<(), String> {
        for b in &early.bindings {
            changes
                .entry((MagicSources::ID, Manifestations::ID))
                .or_default()
                .push((b.id, &b.geometry));
        }
        for a in &early.amendments {
            let owner = match a.effect {
                PhysicalEffect::PreserveIce { .. } => IceGeography::ID,
                PhysicalEffect::WarmReach { .. } => WaterNetwork::ID,
                PhysicalEffect::ShoreScour { .. } => continue,
                _ => ROCK,
            };
            changes
                .entry((owner, Manifestations::ID))
                .or_default()
                .push((a.target.unwrap_or(a.cause), &a.geometry));
        }
        for w in WaterNetwork::require(self)?
            .landforms
            .iter()
            .filter(|w| w.kind == "emergent-shore")
        {
            changes
                .entry((LAND, WaterNetwork::ID))
                .or_default()
                .push((w.id, &w.geometry));
        }
        Ok(())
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
    fn practice_changes<'a>(
        &self,
        early: &Manifestations,
        published: &'a Manifestations,
        changes: &mut Changes<'a>,
    ) {
        let early_ids: BTreeSet<_> = early.bindings.iter().map(|b| b.id).collect();
        let shrines: BTreeSet<_> = LocalWorks::get(self)
            .into_iter()
            .flat_map(|s| &s.sites)
            .map(|s| Id::v5(s.id, b"sustained magical practice"))
            .collect();
        for b in published
            .bindings
            .iter()
            .filter(|b| !early_ids.contains(&b.id))
        {
            let local_tear = match b.body {
                crate::magic_foundations::SourceBody::Tear { first, second } => published
                    .supports
                    .iter()
                    .any(|s| (s.id == first || s.id == second) && shrines.contains(&s.source)),
                _ => false,
            };
            let producer = if shrines.contains(&b.id) || local_tear {
                LocalWorks::ID
            } else {
                RegionalPlaces::ID
            };
            changes
                .entry((MagicSources::ID, producer))
                .or_default()
                .push((b.id, &b.geometry));
            for s in published.supports.iter().filter(|s| s.source == b.id) {
                changes
                    .entry((Manifestations::ID, producer))
                    .or_default()
                    .push((s.id, &s.geometry));
            }
        }
    }
    fn amendment_history(
        &self,
        k: &dyn SpatialKernel,
        changes: Changes<'_>,
    ) -> Result<Vec<Revision<Vec<Id>>>, String> {
        let mut grouped: Vec<_> = changes.into_iter().collect();
        grouped.sort_by_key(|((_, producer), _)| order(producer));
        let mut bases = BTreeMap::new();
        let mut revisions = vec![];
        for ((owner, producer), features) in grouped {
            let cause = &self.products[producer];
            let base = *bases.entry(owner).or_insert(self.products[owner].id);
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
                owner: owner.into(),
                producer: producer.into(),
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
