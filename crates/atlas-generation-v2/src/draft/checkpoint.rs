//! Pack a generation checkpoint and open only the selected revisions.
use super::{error, Draft, PriorEntry};
use crate::{
    geology::Geology,
    store::{
        ledger::{self, PriorRef, RevisionManifest},
        ByteStore,
    },
};
use atlas_map::{Bounds, MapRef};
use std::{io, sync::Arc};

pub(super) fn write_with(store: &dyn ByteStore, r: &MapRef, d: &Draft) -> io::Result<()> {
    let parent_id = d.parent.as_ref().map(|p| p.map_id);
    let tail_start = d.prior.len().saturating_sub(ledger::MAX_PRIOR_REVISIONS);
    let kept_prior = &d.prior[tail_start..];
    let mut prior = Vec::with_capacity(kept_prior.len());
    for entry in kept_prior {
        match entry {
            PriorEntry::Stored(p) => prior.push(p.clone()),
            PriorEntry::InMemory(snap) => {
                let (prior_geo, prior_settings, prior_inputs) = snap.as_ref();
                let prior_ref = MapRef {
                    map_id: r.map_id,
                    revision: prior_geo.id,
                };
                if !ledger::available(store, &prior_ref).map_err(error)? {
                    let prior_products = ledger::write_geology_products(store, r.map_id, prior_geo)
                        .map_err(error)?;
                    let prior_manifest = RevisionManifest {
                        frame: d.frame,
                        space: d.space,
                        world: d.world,
                        parent: parent_id,
                        footprint: d.footprint.clone(),
                        settings: prior_settings.clone(),
                        checkpoint: prior_geo.id,
                        products: prior_products,
                        parent_inputs: prior_inputs.clone(),
                        prior: prior.clone(),
                        surface: None,
                    };
                    ledger::write_manifest(store, &prior_ref, &prior_manifest).map_err(error)?;
                }
                prior.push(PriorRef {
                    checkpoint: prior_geo.id,
                    reference: prior_ref,
                });
            }
        }
    }
    let products = ledger::write_geology_products(store, r.map_id, &d.geology).map_err(error)?;
    let surface = match &d.published {
        Some(surface) => Some(ledger::write_surface(store, r, surface).map_err(error)?),
        None => d.surface_key.clone(),
    };
    let manifest = RevisionManifest {
        frame: d.frame,
        space: d.space,
        world: d.world,
        parent: parent_id,
        footprint: d.footprint.clone(),
        settings: d.settings.clone(),
        checkpoint: d.geology.id,
        products,
        parent_inputs: d.parent_inputs.clone(),
        prior,
        surface,
    };
    ledger::write_manifest(store, r, &manifest).map_err(error)
}

/// Open an immediate (`depth = 1`) parent manifest as an unloaded lazy [`Geology`] handle sliced
/// to `child_frame`. Reads zero product packs and zero grandparent manifests on open.
pub(super) fn open_parent_lazy(
    store: Arc<dyn ByteStore>,
    parent: &MapRef,
    child_frame: Bounds,
) -> io::Result<Geology> {
    let m = ledger::read_manifest(store.clone(), parent).map_err(error)?;
    let slice = ledger::refinement_slice_bounds(child_frame);
    Ok(ledger::open_lazy_geology(store, &m, Some(slice)))
}

pub(super) fn open(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
    parent_override: Option<&MapRef>,
) -> io::Result<Draft> {
    let m = ledger::read_manifest(store.clone(), r).map_err(error)?;
    if m.parent != parent_override.map(|r| r.map_id) {
        return Err(error("Checkpoint parent mismatch"));
    }
    let parent_ref = parent_override.cloned();
    let ancestor = match &parent_ref {
        Some(parent) => Some(Arc::new(open_parent_lazy(store.clone(), parent, m.frame)?)),
        None => None,
    };
    let geology = ledger::open_lazy_geology(store, &m, None);
    let prior = m.prior.into_iter().map(PriorEntry::Stored).collect();
    Ok(Draft {
        published: None,
        surface_key: m.surface,
        frame: m.frame,
        space: m.space,
        world: m.world,
        base: Some(r.clone()),
        base_checkpoint: Some(geology.id),
        parent: parent_ref,
        footprint: m.footprint,
        settings: m.settings,
        ancestor,
        geology,
        parent_inputs: m.parent_inputs,
        prior,
        surface: None,
    })
}
