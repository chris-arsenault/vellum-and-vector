//! Curated container persistence for Geology (`Continents`, `Structure`, `Landforms`, `Terrain`)
//! and Climate (`Wind`, `Ocean`, `Thermal`, `Moisture`).
use crate::{
    climate::{
        grid::{Field, Grid},
        wind::Streamline,
        ClimateAnchor, CurrentRoute, Moisture, Ocean, StormTrack, Thermal, Wind,
    },
    continents::{Continents, Landmass},
    elevation::Terrain,
    landforms::{Form, Landforms},
    spatial::{intersects, Point},
    store::{
        compact_id, geometry_bounds,
        ledger::TerrainContext,
        pack::{decode_cbor, encode_cbor, ContainerKind},
        tiled_field::FieldSpec,
        ByteStore, Document, PersistentProduct, SpatialEdge, SpatialGraph, SpatialItem,
        SpatialNode, SpatialSet, TiledField,
    },
    structure::{Province, Structure, TectonicBelt},
};
use atlas_map::{Bounds, Geometry, Id};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

impl SpatialItem for Landmass {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

impl SpatialItem for Form {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        self.support()
    }
}

#[derive(Clone, Serialize, Deserialize)]
enum StructureItem {
    Province(Province),
    Belt(TectonicBelt),
}

impl SpatialItem for StructureItem {
    fn item_id(&self) -> Id {
        match self {
            Self::Province(p) => p.id,
            Self::Belt(b) => b.id,
        }
    }
    fn item_bounds(&self) -> Bounds {
        match self {
            Self::Province(p) => geometry_bounds(&p.geometry),
            Self::Belt(b) => geometry_bounds(&b.geometry()),
        }
    }
}

pub fn write_continents(
    store: &dyn ByteStore,
    key: &str,
    c: &Continents,
) -> Result<ContainerKind, String> {
    let items: Vec<Landmass> = c.land.iter().map(|m| (**m).clone()).collect();
    SpatialSet::from_items(items).write_to(store, key)?;
    c.islands
        .write_beside(store, crate::resolution::FamilyKey::Islands, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_continents(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Continents, String> {
    let islands = crate::resolution::SubjectSet::<crate::continents::IslandDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Islands,
        &key,
        slice,
    )?;
    let set = SpatialSet::<Landmass>::open(store, key)?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(Continents {
        land: items.into_iter().map(Arc::new).collect(),
        islands,
    })
}

pub fn write_structure(
    store: &dyn ByteStore,
    key: &str,
    s: &Structure,
) -> Result<ContainerKind, String> {
    let mut items = Vec::with_capacity(s.provinces.len() + s.belts.len());
    items.extend(
        s.provinces
            .iter()
            .map(|p| StructureItem::Province((**p).clone())),
    );
    items.extend(s.belts.iter().map(|b| StructureItem::Belt((**b).clone())));
    SpatialSet::from_items(items).write_to(store, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_structure(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Structure, String> {
    let set = SpatialSet::<StructureItem>::open(store, key)?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    let mut provinces = Vec::new();
    let mut belts = Vec::new();
    for item in items {
        match item {
            StructureItem::Province(p) => provinces.push(Arc::new(p)),
            StructureItem::Belt(b) => belts.push(Arc::new(b)),
        }
    }
    Ok(Structure { provinces, belts })
}

pub fn write_landforms(
    store: &dyn ByteStore,
    key: &str,
    l: &Landforms,
) -> Result<ContainerKind, String> {
    let items: Vec<Form> = l.forms.iter().map(|f| (**f).clone()).collect();
    SpatialSet::from_items(items).write_to(store, key)?;
    l.volcanics
        .write_beside(store, crate::resolution::FamilyKey::Volcanics, key)?;
    l.orogens
        .write_beside(store, crate::resolution::FamilyKey::Orogens, key)?;
    l.escarpments
        .write_beside(store, crate::resolution::FamilyKey::Escarpments, key)?;
    l.impacts
        .write_beside(store, crate::resolution::FamilyKey::Impacts, key)?;
    Ok(ContainerKind::SpatialSet)
}

pub fn load_landforms(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Landforms, String> {
    let volcanics = crate::resolution::SubjectSet::<crate::landforms::VolcanicDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Volcanics,
        &key,
        slice,
    )?;
    let orogens = crate::resolution::SubjectSet::<crate::landforms::OrogenDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Orogens,
        &key,
        slice,
    )?;
    let escarpments =
        crate::resolution::SubjectSet::<crate::landforms::EscarpmentDomain>::load_beside(
            store.clone(),
            crate::resolution::FamilyKey::Escarpments,
            &key,
            slice,
        )?;
    let impacts = crate::resolution::SubjectSet::<crate::landforms::ImpactDomain>::load_beside(
        store.clone(),
        crate::resolution::FamilyKey::Impacts,
        &key,
        slice,
    )?;
    let set = SpatialSet::<Form>::open(store, key)?;
    let items = match slice {
        Some(b) => set.query(b)?,
        None => set.load_all()?,
    };
    Ok(Landforms {
        forms: items.into_iter().map(Arc::new).collect(),
        volcanics,
        orogens,
        escarpments,
        impacts,
    })
}

pub const PARENT_SURFACE_SIDECAR: &str = "parent-surface";

pub fn parent_surface_key(elevation_key: &str) -> String {
    format!("{elevation_key}.{PARENT_SURFACE_SIDECAR}")
}

pub fn write_terrain(
    store: &dyn ByteStore,
    key: &str,
    terrain: &Terrain,
) -> Result<ContainerKind, String> {
    if let Some(surface) = terrain
        .captured_parent
        .as_ref()
        .and_then(|cp| cp.surface.as_deref())
    {
        crate::store::AdaptiveSurface::from_surface(surface)
            .write_to(store, &parent_surface_key(key))?;
    }
    let stripped = Terrain {
        continents: Arc::new(Continents::default()),
        structure: Arc::new(Structure {
            provinces: vec![],
            belts: vec![],
        }),
        forms: Arc::new(Landforms::default()),
        parent: None,
        ..terrain.clone()
    };
    Document::new(stripped).write_to(store, key)?;
    Ok(ContainerKind::Document)
}

pub fn load_terrain(
    store: Arc<dyn ByteStore>,
    key: String,
    ctx: TerrainContext,
) -> Result<Terrain, String> {
    let sidecar = parent_surface_key(&key);
    let doc = Document::<Terrain>::open(store.clone(), key)?;
    let mut t = (*doc.get()?).clone();
    t.continents = ctx.continents;
    t.structure = ctx.structure;
    t.forms = ctx.forms;
    if let Some(cp) = t.captured_parent.as_mut() {
        if store.exists(&sidecar)? {
            let packed = crate::store::AdaptiveSurface::open(store, sidecar)?;
            let surf = match ctx.slice_bounds {
                Some(b) => packed.load_surface_bounds(b)?,
                None => packed.to_surface()?,
            };
            cp.surface = Some(Arc::new(surf));
        }
        t.parent = None;
    } else {
        t.parent = ctx.parent;
    }
    Ok(t)
}

// --- Climate fields (`TiledField<N>`) and marine routes (`SpatialGraph`) ---

fn points_bounds(pts: &[Point]) -> Bounds {
    let mut b = Bounds(
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    );
    for &[x, y] in pts {
        b.0 = b.0.min(x);
        b.1 = b.1.min(y);
        b.2 = b.2.max(x);
        b.3 = b.3.max(y);
    }
    if b.0.is_finite() {
        b
    } else {
        Bounds(0., 0., 0., 0.)
    }
}

fn field_to_tiled<const N: usize>(
    field: &Field<N>,
    meta: Vec<u8>,
) -> Result<TiledField<N>, String> {
    TiledField::from_spec(
        FieldSpec {
            bounds: field.grid.bounds,
            cols: field.grid.cols,
            rows: field.grid.rows,
            wrap: field.grid.wrap,
            tile_size: 32,
        },
        &field.values,
        meta,
    )
}

fn tiled_to_field<const N: usize>(
    tiled: &TiledField<N>,
    slice: Option<Bounds>,
    boundary: Option<Box<(Field<N>, Vec<f32>)>>,
) -> Result<Field<N>, String> {
    let wraps_across_seam =
        |b: Bounds| tiled.wrap().is_some() && (b.0 < tiled.bounds().0 || b.2 > tiled.bounds().2);
    let (active, keep_boundary) = match slice {
        Some(b) if intersects(tiled.bounds(), b) && !wraps_across_seam(b) => {
            let (sub, x0, y0) = tiled.slice_window_with_offset(b)?;
            let sub_boundary = boundary.map(|boxed| {
                let (parent_field, full_weights) = *boxed;
                let full_cols = tiled.cols();
                let sub_cols = sub.cols();
                let sub_rows = sub.rows();
                let mut sub_weights = Vec::with_capacity(sub_cols * sub_rows);
                for r in 0..sub_rows {
                    let start = (y0 + r) * full_cols + x0;
                    sub_weights.extend_from_slice(&full_weights[start..start + sub_cols]);
                }
                let sub_parent = parent_field.cropped_flat(sub.bounds());
                Box::new((sub_parent, sub_weights))
            });
            (sub, sub_boundary)
        }
        _ => (tiled.clone(), boundary),
    };
    let values = active.to_dense()?;
    Ok(Field {
        grid: Grid {
            bounds: active.bounds(),
            cols: active.cols(),
            rows: active.rows(),
            wrap: active.wrap(),
        },
        values,
        boundary: keep_boundary,
    })
}

#[derive(Serialize, Deserialize)]
struct WindMeta {
    streamlines: Vec<Streamline>,
    boundary: Option<Box<(Field<6>, Vec<f32>)>>,
}

pub fn write_wind(store: &dyn ByteStore, key: &str, w: &Wind) -> Result<ContainerKind, String> {
    let meta = encode_cbor(&WindMeta {
        streamlines: w.streamlines.clone(),
        boundary: w.field.boundary.clone(),
    })?;
    field_to_tiled(&w.field, meta)?.write_to(store, key)?;
    Ok(ContainerKind::TiledField)
}

pub fn load_wind(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Wind, String> {
    let tiled = TiledField::<6>::open(store, key)?;
    let meta: WindMeta = decode_cbor(tiled.raw_meta())?;
    let field = tiled_to_field(&tiled, slice, meta.boundary)?;
    let streamlines = match slice {
        Some(b) => meta
            .streamlines
            .into_iter()
            .filter(|s| intersects(points_bounds(&s.points), b))
            .collect(),
        None => meta.streamlines,
    };
    Ok(Wind { field, streamlines })
}

#[derive(Serialize, Deserialize)]
struct AnchorMeta4 {
    anchors: Vec<ClimateAnchor>,
    boundary: Option<Box<(Field<4>, Vec<f32>)>>,
}

pub fn write_thermal(
    store: &dyn ByteStore,
    key: &str,
    t: &Thermal,
) -> Result<ContainerKind, String> {
    let meta = encode_cbor(&AnchorMeta4 {
        anchors: t.anchors.clone(),
        boundary: t.field.boundary.clone(),
    })?;
    field_to_tiled(&t.field, meta)?.write_to(store, key)?;
    Ok(ContainerKind::TiledField)
}

pub fn load_thermal(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Thermal, String> {
    let tiled = TiledField::<4>::open(store, key)?;
    let meta: AnchorMeta4 = decode_cbor(tiled.raw_meta())?;
    let field = tiled_to_field(&tiled, slice, meta.boundary)?;
    Ok(Thermal {
        field,
        anchors: meta.anchors,
    })
}

pub fn write_moisture(
    store: &dyn ByteStore,
    key: &str,
    m: &Moisture,
) -> Result<ContainerKind, String> {
    let meta = encode_cbor(&AnchorMeta4 {
        anchors: m.anchors.clone(),
        boundary: m.field.boundary.clone(),
    })?;
    field_to_tiled(&m.field, meta)?.write_to(store, key)?;
    Ok(ContainerKind::TiledField)
}

pub fn load_moisture(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Moisture, String> {
    let tiled = TiledField::<4>::open(store, key)?;
    let meta: AnchorMeta4 = decode_cbor(tiled.raw_meta())?;
    let field = tiled_to_field(&tiled, slice, meta.boundary)?;
    Ok(Moisture {
        field,
        anchors: meta.anchors,
    })
}

#[derive(Clone, Serialize, Deserialize)]
struct CurrentNode {
    #[serde(with = "compact_id")]
    id: Id,
    point: Point,
}
impl SpatialNode for CurrentNode {
    fn node_id(&self) -> Id {
        self.id
    }
    fn node_point(&self) -> [f64; 2] {
        self.point
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct CurrentEdge {
    #[serde(with = "compact_id")]
    start: Id,
    #[serde(with = "compact_id")]
    end: Id,
    route: CurrentRoute,
}
impl SpatialEdge for CurrentEdge {
    fn edge_id(&self) -> Id {
        self.route.id
    }
    fn start_node(&self) -> Id {
        self.start
    }
    fn end_node(&self) -> Id {
        self.end
    }
    fn edge_bounds(&self) -> Bounds {
        points_bounds(&self.route.points)
    }
}

#[derive(Serialize, Deserialize)]
struct OceanMeta {
    storms: Vec<StormTrack>,
    water: Option<Geometry>,
    field: Field<8>,
}

pub fn write_ocean(store: &dyn ByteStore, key: &str, o: &Ocean) -> Result<ContainerKind, String> {
    let mut nodes = Vec::with_capacity(o.routes.len() * 2);
    let mut edges = Vec::with_capacity(o.routes.len());
    for route in &o.routes {
        let p0 = route.points.first().copied().unwrap_or([0., 0.]);
        let p1 = route.points.last().copied().unwrap_or(p0);
        let start = Id::v5(route.id, b"start");
        let end = Id::v5(route.id, b"end");
        nodes.push(CurrentNode {
            id: start,
            point: p0,
        });
        nodes.push(CurrentNode { id: end, point: p1 });
        edges.push(CurrentEdge {
            start,
            end,
            route: route.clone(),
        });
    }
    let meta = OceanMeta {
        storms: o.storms.clone(),
        water: o.water.clone(),
        field: o.field.clone(),
    };
    SpatialGraph::from_parts_with_meta(nodes, edges, &meta)?.write_to(store, key)?;
    Ok(ContainerKind::SpatialGraph)
}

pub fn load_ocean(
    store: Arc<dyn ByteStore>,
    key: String,
    slice: Option<Bounds>,
) -> Result<Ocean, String> {
    let graph = SpatialGraph::<CurrentNode, CurrentEdge>::open(store, key)?;
    let meta: OceanMeta = graph.meta()?;
    let edges = match slice {
        Some(b) => graph.query_edges(b)?,
        None => graph.load_all()?.1,
    };
    let routes = edges.into_iter().map(|e| e.route).collect();
    let storms = match slice {
        Some(b) => meta
            .storms
            .into_iter()
            .filter(|s| intersects(points_bounds(&s.points), b))
            .collect(),
        None => meta.storms,
    };
    Ok(Ocean {
        routes,
        storms,
        field: meta.field,
        water: meta.water,
    })
}
