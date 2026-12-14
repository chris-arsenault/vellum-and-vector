//! Host storage bridge over `atlas-generation-v2::store::ledger` and [`FsByteStore`].
//!
//! Replaces the old loose-file CBOR `.geology` directory cleanly ([ADR 0026]):
//! - Each published revision writes one compact `RevisionManifest`, content-addressed product
//!   packs (reusing unchanged products across revisions), and one macro-tiled `AdaptiveSurface`.
//! - Opening a revision reads only its manifest; products, parent slices, surface tiles, and
//!   `prior` undo revisions load lazily on demand.
use super::{error, Draft, PriorEntry};
use crate::store_fs::FsByteStore;
use atlas_generation_v2::{
    geology::Geology,
    store::{
        ledger::{self, PriorRef, RevisionManifest},
        ByteStore,
    },
};
use atlas_map::{Bounds, Id, MapRef};
use std::{io, path::Path, sync::Arc};

fn fs_store(root: &Path) -> Arc<dyn ByteStore> {
    Arc::new(FsByteStore::new(root))
}

pub(super) fn sampling(
    root: &Path,
    r: &MapRef,
) -> io::Result<(
    atlas_generation_v2::scale::Scale,
    Option<atlas_generation_v2::geology::LocalScale>,
)> {
    sampling_with(fs_store(root), r)
}

pub(super) fn sampling_with(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
) -> io::Result<(
    atlas_generation_v2::scale::Scale,
    Option<atlas_generation_v2::geology::LocalScale>,
)> {
    let manifest = ledger::read_manifest(store, r).map_err(error)?;
    Ok((manifest.settings.scale, manifest.settings.local))
}

pub fn available(root: &Path, r: &MapRef) -> bool {
    available_with(fs_store(root).as_ref(), r)
}

pub fn available_with(store: &dyn ByteStore, r: &MapRef) -> bool {
    ledger::available(store, r).unwrap_or(false)
}

pub(super) fn write(root: &Path, r: &MapRef, d: &Draft) -> io::Result<()> {
    write_with(fs_store(root).as_ref(), r, d)
}

pub(super) fn write_with(store: &dyn ByteStore, r: &MapRef, d: &Draft) -> io::Result<()> {
    let mut prior = Vec::with_capacity(d.prior.len());
    for entry in &d.prior {
        match entry {
            PriorEntry::Stored(p) => prior.push(p.clone()),
            PriorEntry::InMemory(snap) => {
                let (prior_geo, prior_settings) = snap.as_ref();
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
        prior,
        surface,
    };
    ledger::write_manifest(store, r, &manifest).map_err(error)
}

fn read_ancestor(
    store: Arc<dyn ByteStore>,
    parent: &MapRef,
    child_frame: Bounds,
) -> io::Result<Geology> {
    let m = ledger::read_manifest(store.clone(), parent).map_err(error)?;
    let parent_terrain = if let Some(gp) = &m.parent {
        let mut gp_geo = read_ancestor(store.clone(), gp, m.frame)?;
        gp_geo
            .ensure_loaded(atlas_generation_v2::processes::ProcessId::Elevation)
            .map_err(error)?;
        Some(gp_geo.terrain().map_err(error)?.clone())
    } else {
        None
    };
    let slice = ledger::refinement_slice_bounds(child_frame);
    let mut geo = ledger::open_lazy_geology(store, &m, Some(slice), parent_terrain);
    // Refinement strategies read parent geology/processes through `&Geology`; fault in the
    // sliced parent products for this child window so `&Geology` lookups succeed without
    // reading distant parent chunks outside `slice`.
    geo.ensure_all_loaded().map_err(error)?;
    Ok(geo)
}

pub(super) fn read(root: &Path, r: &MapRef) -> io::Result<Draft> {
    read_with_parent(root, r, None)
}

pub(super) fn read_with_parent(
    root: &Path,
    r: &MapRef,
    parent_override: Option<&MapRef>,
) -> io::Result<Draft> {
    read_with_store_and_parent(fs_store(root), r, parent_override)
}

pub(super) fn read_with(store: Arc<dyn ByteStore>, r: &MapRef) -> io::Result<Draft> {
    read_with_store_and_parent(store, r, None)
}

fn read_with_store_and_parent(
    store: Arc<dyn ByteStore>,
    r: &MapRef,
    parent_override: Option<&MapRef>,
) -> io::Result<Draft> {
    let m = ledger::read_manifest(store.clone(), r).map_err(error)?;
    let parent_ref = match (&m.parent, parent_override) {
        (Some(existing), Some(override_ref)) => {
            if existing.map_id != override_ref.map_id {
                return Err(error(
                    "Parent override must be a revision of the same parent map",
                ));
            }
            Some(override_ref.clone())
        }
        (None, Some(_)) => {
            return Err(error("Cannot override parent on a map with no parent"));
        }
        (existing, None) => existing.clone(),
    };
    let ancestor = match &parent_ref {
        Some(parent) => Some(Arc::new(read_ancestor(store.clone(), parent, m.frame)?)),
        None => None,
    };
    let parent_terrain = ancestor
        .as_ref()
        .map(|a| a.terrain().cloned())
        .transpose()
        .map_err(error)?;
    let geology = ledger::open_lazy_geology(store, &m, None, parent_terrain);
    let prior = m.prior.into_iter().map(PriorEntry::Stored).collect();
    Ok(Draft {
        viewer: false,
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
        prior,
        surface: None,
    })
}

pub(super) fn load_surface(
    root: &Path,
    key: &str,
) -> io::Result<atlas_generation_v2::surface::Surface> {
    load_surface_with(fs_store(root), key)
}

pub(super) fn load_surface_with(
    store: Arc<dyn ByteStore>,
    key: &str,
) -> io::Result<atlas_generation_v2::surface::Surface> {
    ledger::load_surface(store, key.to_owned(), None).map_err(error)
}

pub(super) fn remove_revision(root: &Path, r: &MapRef) -> io::Result<()> {
    remove_revision_with(fs_store(root).as_ref(), r)
}

pub(super) fn remove_revision_with(store: &dyn ByteStore, r: &MapRef) -> io::Result<()> {
    ledger::remove_manifest(store, r).map_err(error)
}

pub fn copy_saved(source: &Path, target: &Path, r: &MapRef) -> io::Result<()> {
    ledger::copy_revision(fs_store(source), fs_store(target).as_ref(), r).map_err(error)
}

pub fn delete_map(root: &Path, id: Id) -> io::Result<()> {
    delete_map_with(fs_store(root).as_ref(), id)
}

pub fn delete_map_with(store: &dyn ByteStore, id: Id) -> io::Result<()> {
    ledger::delete_map(store, id).map_err(error)
}
