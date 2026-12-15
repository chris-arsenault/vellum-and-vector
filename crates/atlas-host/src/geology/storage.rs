//! Host storage bridge over `atlas-generation-v2::store::ledger` and the host-provided byte store.
//!
//! Replaces the old loose-file CBOR `.geology` directory cleanly ([ADR 0026], [ADR 0034]):
//! - Each published revision writes one compact `RevisionManifest` (linking `parent` by living
//!   `Id`), content-addressed product packs (reusing unchanged products across revisions), and one
//!   macro-tiled `AdaptiveSurface`.
//! - Opening a revision reads only its manifest and immediate (`depth = 1`) parent head manifest;
//!   products, parent slices, surface tiles, and `prior` undo revisions load lazily on demand.
use super::{error, Draft, PriorEntry};
use atlas_generation_v2::{
    geology::Geology,
    store::{
        ledger::{self, PriorRef, RevisionManifest},
        ByteStore,
    },
};
use atlas_map::{Bounds, Id, MapRef};
use std::{io, sync::Arc};

fn resolve_ref(store: Arc<dyn ByteStore>, r: &MapRef) -> io::Result<MapRef> {
    if ledger::available(store.as_ref(), r).map_err(error)? {
        Ok(r.clone())
    } else {
        ledger::live_head(store, r.map_id).map_err(error)
    }
}

pub(super) fn sampling_with(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
) -> io::Result<(
    atlas_generation_v2::scale::Scale,
    Option<atlas_generation_v2::geology::LocalScale>,
)> {
    let resolved = resolve_ref(store.clone(), r)?;
    let manifest = ledger::read_manifest(store, &resolved).map_err(error)?;
    Ok((manifest.settings.scale, manifest.settings.local))
}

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

pub(super) fn commit_head_and_gc(store: Arc<dyn ByteStore>, r: &MapRef) -> io::Result<()> {
    ledger::write_head(store.as_ref(), r).map_err(error)?;
    ledger::gc_map_packs(store, r).map_err(error)?;
    Ok(())
}

pub(super) fn read_manifest_with(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
) -> io::Result<RevisionManifest> {
    let resolved = resolve_ref(store.clone(), r)?;
    ledger::read_manifest(store, &resolved).map_err(error)
}

/// Open an immediate (`depth = 1`) parent manifest as an unloaded lazy [`Geology`] handle sliced
/// to `child_frame`. Reads zero product packs and zero grandparent manifests on open.
pub(super) fn open_parent_lazy(
    store: Arc<dyn ByteStore>,
    parent: &MapRef,
    child_frame: Bounds,
) -> io::Result<Geology> {
    let m = read_manifest_with(store.clone(), parent)?;
    let slice = ledger::refinement_slice_bounds(child_frame);
    Ok(ledger::open_lazy_geology(store, &m, Some(slice)))
}

pub(super) fn reload_ancestor(
    store: Arc<dyn ByteStore>,
    parent_map_id: Id,
    child_frame: Bounds,
) -> io::Result<(MapRef, Arc<Geology>)> {
    let live = ledger::live_head(store.clone(), parent_map_id).map_err(error)?;
    let geo = open_parent_lazy(store, &live, child_frame)?;
    Ok((live, Arc::new(geo)))
}

pub(super) fn read_with(store: Arc<dyn ByteStore>, r: &MapRef) -> io::Result<Draft> {
    read_with_store_and_parent(store, r, None)
}

pub(super) fn read_with_store_and_parent(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
    parent_override: Option<&MapRef>,
) -> io::Result<Draft> {
    let resolved_self = resolve_ref(store.clone(), r)?;
    let m = ledger::read_manifest(store.clone(), &resolved_self).map_err(error)?;
    let parent_ref = match (m.parent, parent_override) {
        (Some(parent_id), Some(override_ref)) => {
            if parent_id != override_ref.map_id {
                return Err(error(
                    "Parent override must be a revision of the same parent map",
                ));
            }
            Some(resolve_ref(store.clone(), override_ref)?)
        }
        (None, Some(_)) => {
            return Err(error("Cannot override parent on a map with no parent"));
        }
        (Some(parent_id), None) => {
            Some(ledger::live_head(store.clone(), parent_id).map_err(error)?)
        }
        (None, None) => None,
    };
    let ancestor = match &parent_ref {
        Some(parent) => Some(Arc::new(open_parent_lazy(store.clone(), parent, m.frame)?)),
        None => None,
    };
    let geology = ledger::open_lazy_geology(store, &m, None);
    let prior = m.prior.into_iter().map(PriorEntry::Stored).collect();
    Ok(Draft {
        viewer: false,
        published: None,
        surface_key: m.surface,
        frame: m.frame,
        space: m.space,
        world: m.world,
        base: Some(resolved_self),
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

pub(super) fn load_surface_with(
    store: Arc<dyn ByteStore>,
    key: &str,
) -> io::Result<atlas_generation_v2::surface::Surface> {
    ledger::load_surface(store, key.to_owned(), None).map_err(error)
}

pub(super) fn remove_revision_with(store: &dyn ByteStore, r: &MapRef) -> io::Result<()> {
    ledger::remove_manifest(store, r).map_err(error)
}
