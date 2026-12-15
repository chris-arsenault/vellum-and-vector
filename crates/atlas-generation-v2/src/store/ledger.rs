//! Revision manifests, lazy product loading, and `ByteStore` persistence for [`Geology`].
//!
//! Each published revision stores:
//! - A tiny [`RevisionManifest`] (`Document`) referencing `parent` and `prior` by [`MapRef`]
//!   (never embedding parent `ancestor` copies or inline `prior` snapshots).
//! - Immutable, content-addressed product packs keyed by `(map_id, owner, revision_id)` so
//!   unchanged products are reused across revisions without re-encoding or re-uploading.
//! - One packed [`AdaptiveSurface`] (`<map_id>/surfaces/<revision>.avpk`) instead of loose tile files.
use super::{
    head_key, manifest_key, product_key, products, surface_key, AdaptiveSurface, ByteStore,
    Document, PersistentProduct, ProductRef,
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
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Maximum number of earlier published revisions retained per map for interactive `Earlier` undo.
pub const MAX_PRIOR_REVISIONS: usize = 3;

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
    #[serde(default, rename = "parentInputs")]
    pub parent_inputs: BTreeMap<String, Id>,
    #[serde(default)]
    pub prior: Vec<PriorRef>,
    pub surface: Option<String>,
}

/// On-demand loader for parent terrain used only if `Elevation` faults in and requires one.
pub type ParentTerrainLoader = Arc<dyn Fn() -> Result<Option<Arc<Terrain>>, String> + Send + Sync>;

/// Lazy backing context attached to an opened [`Geology`] checkpoint.
#[derive(Clone)]
pub struct LazyBacking {
    pub store: Arc<dyn ByteStore>,
    pub slice_bounds: Option<Bounds>,
    pub parent_terrain: Option<Arc<Terrain>>,
    pub parent_terrain_loader: Option<ParentTerrainLoader>,
}

impl std::fmt::Debug for LazyBacking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LazyBacking")
            .field("slice_bounds", &self.slice_bounds)
            .field(
                "has_parent_terrain",
                &(self.parent_terrain.is_some() || self.parent_terrain_loader.is_some()),
            )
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

/// Record `r` as the living published head for `r.map_id` at `<map_id>/head.avpk`.
pub fn write_head(store: &dyn ByteStore, r: &MapRef) -> Result<(), String> {
    Document::new(r.clone()).write_to(store, &head_key(r.map_id))
}

/// Read the living published head pointer for `map_id`, if one has been recorded.
pub fn read_head(store: Arc<dyn ByteStore>, map_id: Id) -> Result<Option<MapRef>, String> {
    let key = head_key(map_id);
    if !store.exists(&key)? {
        return Ok(None);
    }
    let doc = Document::<MapRef>::open(store, key)?;
    let head = (*doc.get()?).clone();
    if head.map_id != map_id {
        return Err("Map head identity mismatch".into());
    }
    Ok(Some(head))
}

/// Resolve `parent` to the living head revision of `parent.map_id` when available in `store`.
pub fn live_parent(store: Arc<dyn ByteStore>, parent: &MapRef) -> Result<MapRef, String> {
    if let Some(head) = read_head(store.clone(), parent.map_id)? {
        if available(store.as_ref(), &head)? {
            return Ok(head);
        }
    }
    Ok(parent.clone())
}

/// Garbage-collect superseded manifests, surfaces, product packs, and `.avpk.<family>` sidecars
/// under `<active_head.map_id>/`, retaining `active_head` and up to [`MAX_PRIOR_REVISIONS`]
/// most recent `prior` undo checkpoints.
pub fn gc_map_packs(store: Arc<dyn ByteStore>, active_head: &MapRef) -> Result<usize, String> {
    let head_manifest = read_manifest(store.clone(), active_head)?;
    let mut live_exact = BTreeSet::new();
    let mut live_products = BTreeSet::new();
    live_exact.insert(head_key(active_head.map_id));

    let mut mark_manifest = |m_ref: &MapRef, m: &RevisionManifest| {
        live_exact.insert(manifest_key(m_ref.map_id, m_ref.revision));
        if let Some(surface) = &m.surface {
            live_exact.insert(surface.clone());
        }
        for product in m.products.values() {
            live_exact.insert(product.pack.key.clone());
            live_products.insert(product.pack.key.clone());
        }
    };

    mark_manifest(active_head, &head_manifest);
    let tail_start = head_manifest
        .prior
        .len()
        .saturating_sub(MAX_PRIOR_REVISIONS);
    for prior_ref in &head_manifest.prior[tail_start..] {
        if prior_ref.reference.map_id == active_head.map_id
            && available(store.as_ref(), &prior_ref.reference)?
        {
            let pm = read_manifest(store.clone(), &prior_ref.reference)?;
            mark_manifest(&prior_ref.reference, &pm);
        }
    }

    let map_prefix = active_head.map_id.to_string();
    let expected_dir = format!("{map_prefix}/");
    let mut deleted = 0usize;
    for key in store.list_prefix(&map_prefix)? {
        if !key.starts_with(&expected_dir) {
            continue;
        }
        let is_live = live_exact.contains(&key)
            || key
                .rsplit_once(".avpk.")
                .is_some_and(|(base, _)| live_products.contains(&format!("{base}.avpk")));
        if !is_live {
            store.delete(&key)?;
            deleted += 1;
        }
    }
    Ok(deleted)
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
    open_lazy_geology_with_loader(store, manifest, slice_bounds, parent_terrain, None)
}

/// Build an unloaded lazy [`Geology`] handle with an optional deferred parent-terrain loader so
/// opening a manifest never eagerly faults in parent or grandparent geology packs.
pub fn open_lazy_geology_with_loader(
    store: Arc<dyn ByteStore>,
    manifest: &RevisionManifest,
    slice_bounds: Option<Bounds>,
    parent_terrain: Option<Arc<Terrain>>,
    parent_terrain_loader: Option<ParentTerrainLoader>,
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
            parent_terrain_loader,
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

pub(crate) fn product_container_kind(product: &Product) -> super::ContainerKind {
    products::container_kind(product)
}

/// Shared geology components reattached to a deserialized [`Terrain`] descriptor.
pub struct TerrainContext {
    pub continents: Arc<Continents>,
    pub structure: Arc<Structure>,
    pub forms: Arc<Landforms>,
    pub parent: Option<Arc<Terrain>>,
    pub slice_bounds: Option<Bounds>,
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
