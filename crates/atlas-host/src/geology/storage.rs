//! Host storage bridge over `atlas-generation-v2::store::ledger` and the host-provided byte store.
//!
//! Replaces the old loose-file CBOR `.geology` directory cleanly ([ADR 0026]):
//! - Each published revision writes one compact `RevisionManifest`, content-addressed product
//!   packs (reusing unchanged products across revisions), and one macro-tiled `AdaptiveSurface`.
//! - Opening a revision reads only its manifest; products, parent slices, surface tiles, and
//!   `prior` undo revisions load lazily on demand.
use super::{error, parent_reads_of, Draft, PriorEntry};
use atlas_generation_v2::{
    geology::Geology,
    processes::ProcessId,
    store::{
        ledger::{self, PriorRef, RevisionManifest},
        ByteStore,
    },
};
use atlas_map::{Bounds, Id, MapRef};
use std::{collections::BTreeMap, io, sync::Arc};

pub(super) fn sampling_with(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
) -> io::Result<(
    atlas_generation_v2::scale::Scale,
    Option<atlas_generation_v2::geology::LocalScale>,
)> {
    let resolved = if ledger::available(store.as_ref(), r).map_err(error)? {
        r.clone()
    } else {
        ledger::live_parent(store.clone(), r).map_err(error)?
    };
    let manifest = ledger::read_manifest(store, &resolved).map_err(error)?;
    Ok((manifest.settings.scale, manifest.settings.local))
}

pub(super) fn write_with(store: &dyn ByteStore, r: &MapRef, d: &Draft) -> io::Result<()> {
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
                        parent: d.parent.clone(),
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
        parent: d.parent.clone(),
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
    let resolved = if ledger::available(store.as_ref(), r).map_err(error)? {
        r.clone()
    } else {
        ledger::live_parent(store.clone(), r).map_err(error)?
    };
    ledger::read_manifest(store, &resolved).map_err(error)
}

/// Deferred loader that faults in ONLY `parent_ref`'s geology + earthworks within `window` if and
/// only if `Elevation` on the child actually faults in and requires a runtime parent `Terrain`.
pub(super) fn terrain_loader_for(
    store: Arc<dyn ByteStore>,
    parent_ref: MapRef,
    window: Bounds,
) -> ledger::ParentTerrainLoader {
    Arc::new(move || {
        let resolved = if ledger::available(store.as_ref(), &parent_ref)? {
            parent_ref.clone()
        } else {
            ledger::live_parent(store.clone(), &parent_ref)?
        };
        let m = ledger::read_manifest(store.clone(), &resolved)?;
        let slice = ledger::refinement_slice_bounds(window);
        let up_loader = m
            .parent
            .as_ref()
            .map(|gp| terrain_loader_for(store.clone(), gp.clone(), window));
        let mut geo =
            ledger::open_lazy_geology_with_loader(store.clone(), &m, Some(slice), None, up_loader);
        geo.ensure_geology_loaded()?;
        for facts in ProcessId::after_geology() {
            if facts.earthworks && geo.has_product(facts.entry.key) {
                geo.ensure_loaded(facts.entry.key)?;
            }
        }
        let kernel = super::NativeGeos::new(super::precision(window)).map_err(|e| e.to_string())?;
        geo.effective_terrain(&kernel).map(Some)
    })
}

/// Open an immediate (`depth = 1`) parent manifest as an unloaded lazy [`Geology`] handle sliced
/// to `child_frame`. Reads zero product packs and zero grandparent manifests on open.
pub(super) fn open_parent_lazy(
    store: Arc<dyn ByteStore>,
    parent: &MapRef,
    child_frame: Bounds,
) -> io::Result<Geology> {
    let resolved = if ledger::available(store.as_ref(), parent).map_err(error)? {
        parent.clone()
    } else {
        ledger::live_parent(store.clone(), parent).map_err(error)?
    };
    let m = ledger::read_manifest(store.clone(), &resolved).map_err(error)?;
    let slice = ledger::refinement_slice_bounds(child_frame);
    let up_loader = m
        .parent
        .as_ref()
        .map(|gp| terrain_loader_for(store.clone(), gp.clone(), child_frame));
    Ok(ledger::open_lazy_geology_with_loader(
        store,
        &m,
        Some(slice),
        None,
        up_loader,
    ))
}

pub(super) fn reload_ancestor(
    store: Arc<dyn ByteStore>,
    parent: &MapRef,
    child_frame: Bounds,
) -> io::Result<(MapRef, Arc<Geology>)> {
    let live = ledger::live_parent(store.clone(), parent).map_err(error)?;
    let geo = open_parent_lazy(store, &live, child_frame)?;
    Ok((live, Arc::new(geo)))
}

fn infer_legacy_parent_inputs(m: &RevisionManifest, parent: &Geology) -> BTreeMap<String, Id> {
    let child_product_ids: std::collections::BTreeSet<Id> =
        m.products.values().map(|p| p.id).collect();
    let mut out = BTreeMap::new();
    for (owner_str, stored) in &m.products {
        let Some(owner) = ProcessId::of(owner_str) else {
            continue;
        };
        let deps = parent_reads_of(owner, m.settings.local);
        if deps.len() == 1 {
            let dep = deps[0];
            if let Some(pid) = parent.revision_id(dep) {
                if stored.id == pid || stored.origin.inputs.contains(&pid) {
                    out.insert(dep.owner().to_owned(), pid);
                    continue;
                }
            }
            if let Some(&external_id) = stored
                .origin
                .inputs
                .iter()
                .find(|id| !child_product_ids.contains(id))
            {
                out.insert(dep.owner().to_owned(), external_id);
            }
        } else {
            for dep in deps {
                if let Some(pid) = parent.revision_id(dep) {
                    if stored.id == pid || stored.origin.inputs.contains(&pid) {
                        out.insert(dep.owner().to_owned(), pid);
                    }
                }
            }
        }
    }
    out
}

pub(super) fn read_with(store: Arc<dyn ByteStore>, r: &MapRef) -> io::Result<Draft> {
    read_with_store_and_parent(store, r, None)
}

pub(super) fn read_with_store_and_parent(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
    parent_override: Option<&MapRef>,
) -> io::Result<Draft> {
    let resolved_self = if ledger::available(store.as_ref(), r).map_err(error)? {
        r.clone()
    } else {
        ledger::live_parent(store.clone(), r).map_err(error)?
    };
    let m = ledger::read_manifest(store.clone(), &resolved_self).map_err(error)?;
    let parent_ref = match (&m.parent, parent_override) {
        (Some(existing), Some(override_ref)) => {
            if existing.map_id != override_ref.map_id {
                return Err(error(
                    "Parent override must be a revision of the same parent map",
                ));
            }
            let target = if ledger::available(store.as_ref(), override_ref).map_err(error)? {
                override_ref.clone()
            } else {
                ledger::live_parent(store.clone(), override_ref).map_err(error)?
            };
            Some(target)
        }
        (None, Some(_)) => {
            return Err(error("Cannot override parent on a map with no parent"));
        }
        (Some(existing), None) => {
            Some(ledger::live_parent(store.clone(), existing).map_err(error)?)
        }
        (None, None) => None,
    };
    let ancestor = match &parent_ref {
        Some(parent) => Some(Arc::new(open_parent_lazy(store.clone(), parent, m.frame)?)),
        None => None,
    };
    let parent_inputs = if !m.parent_inputs.is_empty() {
        m.parent_inputs.clone()
    } else if let Some(anc) = &ancestor {
        infer_legacy_parent_inputs(&m, anc.as_ref())
    } else {
        BTreeMap::new()
    };
    let parent_loader = parent_ref
        .as_ref()
        .map(|p| terrain_loader_for(store.clone(), p.clone(), m.frame));
    let geology = ledger::open_lazy_geology_with_loader(store, &m, None, None, parent_loader);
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
        parent_inputs,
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
