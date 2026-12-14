//! Revision manifests, lazy product loading, and `ByteStore` persistence for [`Geology`].
//!
//! Each published revision stores:
//! - A tiny [`RevisionManifest`] (`Document`) referencing `parent` and `prior` by [`MapRef`]
//!   (never embedding parent `ancestor` copies or inline `prior` snapshots).
//! - Immutable, content-addressed product packs keyed by `(map_id, owner, revision_id)` so
//!   unchanged products are reused across revisions without re-encoding or re-uploading.
//! - One packed [`AdaptiveSurface`] (`<map_id>/surfaces/<revision>.avpk`) instead of loose tile files.
use super::{
    manifest_key, product_key, products, surface_key, AdaptiveSurface, ByteStore, Document,
    PersistentProduct, ProductRef,
};
use crate::{
    continents::Continents,
    elevation::Terrain,
    geology::{Geology, Product, Settings},
    landforms::Landforms,
    stage::{Origin, Revision},
    structure::Structure,
    surface::Surface,
};
use atlas_map::{Bounds, Id, MapRef, RegionGeometry};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// Metadata for a persisted product revision held inside a [`RevisionManifest`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoredProduct {
    pub id: Id,
    pub origin: Origin,
    pub pack: ProductRef,
}

/// Reference to an earlier published revision for `Action::Earlier` undo without eager loading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PriorRef {
    pub checkpoint: Id,
    pub reference: MapRef,
}

/// Top-level manifest stored at `<map_id>/manifests/<revision>.avpk`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RevisionManifest {
    pub frame: Bounds,
    pub space: Id,
    pub world: Id,
    pub parent: Option<MapRef>,
    pub footprint: Option<RegionGeometry>,
    pub settings: Settings,
    pub checkpoint: Id,
    pub products: BTreeMap<String, StoredProduct>,
    #[serde(default)]
    pub prior: Vec<PriorRef>,
    pub surface: Option<String>,
}

/// Lazy backing context attached to an opened [`Geology`] checkpoint.
#[derive(Clone)]
pub struct LazyBacking {
    pub store: Arc<dyn ByteStore>,
    pub slice_bounds: Option<Bounds>,
    pub parent_terrain: Option<Arc<Terrain>>,
}

impl std::fmt::Debug for LazyBacking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazyBacking")
            .field("slice_bounds", &self.slice_bounds)
            .field("has_parent_terrain", &self.parent_terrain.is_some())
            .finish()
    }
}

/// Check whether a revision manifest exists in `store` without reading any packs.
pub fn available(store: &dyn ByteStore, r: &MapRef) -> Result<bool, String> {
    store.exists(&manifest_key(r.map_id, r.revision))
}

/// Read only a revision's compact [`RevisionManifest`].
pub fn read_manifest(store: Arc<dyn ByteStore>, r: &MapRef) -> Result<RevisionManifest, String> {
    let key = manifest_key(r.map_id, r.revision);
    let doc = Document::<RevisionManifest>::open(store, key)?;
    Ok((*doc.get()?).clone())
}

/// Write a revision's [`RevisionManifest`] to `store`.
pub fn write_manifest(
    store: &dyn ByteStore,
    r: &MapRef,
    manifest: &RevisionManifest,
) -> Result<(), String> {
    let key = manifest_key(r.map_id, r.revision);
    Document::new(manifest.clone()).write_to(store, &key)
}

/// Remove only the revision manifest (e.g. rolling back a failed GIS publication).
pub fn remove_manifest(store: &dyn ByteStore, r: &MapRef) -> Result<(), String> {
    store.delete(&manifest_key(r.map_id, r.revision))
}

/// Delete all generation packs, surfaces, and manifests belonging to `map_id`.
pub fn delete_map(store: &dyn ByteStore, map_id: Id) -> Result<(), String> {
    store.delete_prefix(&format!("{map_id}/"))
}

/// Build an unloaded lazy [`Geology`] handle from a [`RevisionManifest`].
///
/// Zero product packs are read until [`Geology::ensure_loaded`] or [`Geology::ensure_reads_for`]
/// is called.
pub fn open_lazy_geology(
    store: Arc<dyn ByteStore>,
    manifest: &RevisionManifest,
    slice_bounds: Option<Bounds>,
    parent_terrain: Option<Arc<Terrain>>,
) -> Geology {
    Geology {
        id: manifest.checkpoint,
        products: BTreeMap::new(),
        stored: manifest.products.clone(),
        persisted: BTreeMap::new(),
        backing: Some(Arc::new(LazyBacking {
            store,
            slice_bounds,
            parent_terrain,
        })),
        derived: Default::default(),
    }
}

/// Persist all resident products in `geology` (skipping packs that already exist by content key)
/// and carry forward any still-unloaded `stored` product pointers untouched.
pub fn write_geology_products(
    store: &dyn ByteStore,
    map_id: Id,
    geology: &Geology,
) -> Result<BTreeMap<String, StoredProduct>, String> {
    let mut entries = geology.stored.clone();
    for (owner, rev) in &geology.products {
        let key = product_key(map_id, owner, rev.id);
        let unchanged = geology
            .persisted
            .get(owner)
            .is_some_and(|stored_key| stored_key == &key);
        let kind = if unchanged && store.exists(&key)? {
            product_container_kind(&rev.value) as u16
        } else {
            write_product_pack(store, &key, &rev.value)? as u16
        };
        entries.insert(
            owner.clone(),
            StoredProduct {
                id: rev.id,
                origin: rev.origin.clone(),
                pack: ProductRef {
                    revision_id: rev.id,
                    key,
                    kind,
                },
            },
        );
    }
    Ok(entries)
}

/// Persist a [`Surface`] as one macro-tiled [`AdaptiveSurface`] pack and return its key.
pub fn write_surface(
    store: &dyn ByteStore,
    r: &MapRef,
    surface: &Surface,
) -> Result<String, String> {
    let key = surface_key(r.map_id, r.revision);
    AdaptiveSurface::from_surface(surface).write_to(store, &key)?;
    Ok(key)
}

/// Open a persisted [`AdaptiveSurface`] pack, optionally loading only tiles intersecting `bounds`.
pub fn load_surface(
    store: Arc<dyn ByteStore>,
    key: String,
    bounds: Option<Bounds>,
) -> Result<Surface, String> {
    let packed = AdaptiveSurface::open(store, key)?;
    match bounds {
        Some(b) => packed.load_surface_bounds(b),
        None => packed.to_surface(),
    }
}

/// Copy a saved revision (manifest, referenced product packs, optional surface, and prior refs)
/// from `source` to `target` without decoding any pack payloads.
pub fn copy_revision(
    source: Arc<dyn ByteStore>,
    target: &dyn ByteStore,
    r: &MapRef,
) -> Result<(), String> {
    if !available(source.as_ref(), r)? || available(target, r)? {
        return Ok(());
    }
    let m_key = manifest_key(r.map_id, r.revision);
    let manifest = read_manifest(source.clone(), r)?;
    for stored in manifest.products.values() {
        if !target.exists(&stored.pack.key)? && source.exists(&stored.pack.key)? {
            let bytes = source.get(&stored.pack.key)?;
            target.put(&stored.pack.key, &bytes)?;
        }
        // Every family's set travels with the product it is stored beside.
        for family in crate::resolution::FamilyKey::ALL {
            let sidecar = family.side_key(&stored.pack.key);
            if !target.exists(&sidecar)? && source.exists(&sidecar)? {
                let bytes = source.get(&sidecar)?;
                target.put(&sidecar, &bytes)?;
            }
        }
    }
    if let Some(s_key) = &manifest.surface {
        if !target.exists(s_key)? && source.exists(s_key)? {
            let bytes = source.get(s_key)?;
            target.put(s_key, &bytes)?;
        }
    }
    for prior in &manifest.prior {
        copy_revision(source.clone(), target, &prior.reference)?;
    }
    if let Some(parent) = &manifest.parent {
        copy_revision(source.clone(), target, parent)?;
    }
    let m_bytes = source.get(&m_key)?;
    target.put(&m_key, &m_bytes)
}

pub(crate) fn product_container_kind(product: &Product) -> super::ContainerKind {
    products::container_kind(product)
}

/// Shared geology components reattached to a deserialized [`Terrain`] descriptor.
pub struct TerrainContext {
    pub continents: Arc<Continents>,
    pub structure: Arc<Structure>,
    pub forms: Arc<Landforms>,
    pub parent: Option<Arc<Terrain>>,
}

/// Persist one [`Product`] revision through its curated container ([ADR 0026]).
pub(crate) fn write_product_pack(
    store: &dyn ByteStore,
    key: &str,
    product: &Product,
) -> Result<super::ContainerKind, String> {
    products::write_product(store, key, product)
}

/// Load a single [`Product`] revision from `store`, reattaching shared geology arcs for elevation.
pub(crate) fn load_product_pack(
    store: Arc<dyn ByteStore>,
    stored: &StoredProduct,
    slice_bounds: Option<Bounds>,
    reattach: Option<TerrainContext>,
) -> Result<Revision<Product>, String> {
    products::load_product(store, stored, slice_bounds, reattach)
}

/// Expand child frame bounds by a safety margin when slicing parent spatial packs for refinement.
pub fn refinement_slice_bounds(frame: Bounds) -> Bounds {
    let w = (frame.2 - frame.0).max(1.0);
    let h = (frame.3 - frame.1).max(1.0);
    let pad = w.max(h) * 0.5;
    Bounds(frame.0 - pad, frame.1 - pad, frame.2 + pad, frame.3 + pad)
}
