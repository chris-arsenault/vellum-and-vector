use super::{
    compact_geometry, compact_id, geometry_bounds, AdaptiveSurface, Document, KeyedTable,
    MemoryStore, PersistentProduct, SpatialEdge, SpatialGraph, SpatialItem, SpatialNode,
    SpatialSet, TiledField,
};
use crate::{spatial::Sample, surface::Surface};
use atlas_map::{Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TestPlace {
    #[serde(with = "compact_id")]
    id: Id,
    label: String,
    #[serde(with = "compact_geometry")]
    geometry: Geometry,
}

impl SpatialItem for TestPlace {
    fn item_id(&self) -> Id {
        self.id
    }
    fn item_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

fn square(x: f64, y: f64, s: f64) -> Geometry {
    Geometry::Polygon {
        coordinates: vec![vec![
            Position::xy(x, y),
            Position::xy(x + s, y),
            Position::xy(x + s, y + s),
            Position::xy(x, y + s),
            Position::xy(x, y),
        ]],
    }
}

fn make_place_grid(side: usize) -> Vec<TestPlace> {
    (0..side)
        .flat_map(|iy| {
            (0..side).map(move |ix| TestPlace {
                id: Id::from_name(&format!("place-{ix}-{iy}")),
                label: format!("Region {ix}:{iy}"),
                geometry: square(ix as f64 * 100.0, iy as f64 * 100.0, 80.0),
            })
        })
        .collect()
}

#[test]
fn spatial_set_slices_lazily_looks_up_by_id_and_compresses_well() {
    let items = make_place_grid(20);
    let set = SpatialSet::from_items_with_chunk_size(items.clone(), 20, vec![]);
    assert_eq!(set.chunk_count(), 20);

    let store = MemoryStore::new();
    let key = "map/products/places/rev1.avpk";
    set.write_to(store.as_ref(), key).unwrap();

    // Measure size savings vs plain uncompressed CBOR of the same items.
    let plain_cbor = super::pack::encode_cbor(&items).unwrap();
    let pack_len = store.object_len(key).unwrap();
    assert!(
        pack_len * 2 < plain_cbor.len(),
        "Expected >2x size reduction (pack={pack_len} vs plain_cbor={})",
        plain_cbor.len()
    );

    store.reset_stats();
    let opened = SpatialSet::<TestPlace>::open(store.clone(), key.into()).unwrap();
    assert_eq!(opened.loaded_chunk_count(), 0);
    assert_eq!(store.range_reads(), 1); // Header opened in one range read.

    // Query a small corner: should load only a small fraction of chunks.
    let corner = opened.query(Bounds(0.0, 0.0, 150.0, 150.0)).unwrap();
    assert_eq!(corner.len(), 4);
    assert!(opened.loaded_chunk_count() <= 3);

    // Point lookup by ID faults in at most 1 additional chunk.
    let target_id = Id::from_name("place-19-19");
    let before = opened.loaded_chunk_count();
    let found = opened.get(target_id).unwrap().unwrap();
    assert_eq!(found.label, "Region 19:19");
    assert!(opened.loaded_chunk_count() <= before + 1);
}

#[test]
fn compact_geometry_round_trips_large_polygons_beyond_ciborium_scratch_limit() {
    // 1024-vertex polygon (~16 KiB binary geometry, > 4 KiB ciborium scratch buffer).
    let mut ring: Vec<Position> = (0..1024)
        .map(|i| {
            let a = i as f64 * std::f64::consts::TAU / 1024.0;
            Position::xy(a.cos() * 1000.0, a.sin() * 1000.0)
        })
        .collect();
    ring.push(ring[0]);
    let item = TestPlace {
        id: Id::from_name("large-poly"),
        label: "Detailed coast".into(),
        geometry: Geometry::Polygon {
            coordinates: vec![ring],
        },
    };
    let store = MemoryStore::new();
    let set = SpatialSet::from_items(vec![item.clone()]);
    set.write_to(store.as_ref(), "m/products/big/r1.avpk")
        .unwrap();
    let loaded = SpatialSet::<TestPlace>::open(store, "m/products/big/r1.avpk".into())
        .unwrap()
        .load_all()
        .unwrap();
    assert_eq!(loaded, vec![item]);
}

#[test]
fn spatial_set_cow_amend_preserves_untouched_chunks() {
    let set = SpatialSet::from_items_with_chunk_size(make_place_grid(20), 20, vec![]);
    let store = MemoryStore::new();
    let key = "map/products/places/rev1.avpk";
    set.write_to(store.as_ref(), key).unwrap();

    let fresh = SpatialSet::<TestPlace>::open(store.clone(), key.into()).unwrap();
    let amended = fresh
        .amend(Bounds(0.0, 0.0, 90.0, 90.0), |chunk| {
            for item in chunk.iter_mut() {
                item.label.push_str(" (edited)");
            }
        })
        .unwrap();
    assert!(amended.loaded_chunk_count() < amended.chunk_count());
    let key2 = "map/products/places/rev2.avpk";
    amended.write_to(store.as_ref(), key2).unwrap();
    let reopened = SpatialSet::<TestPlace>::open(store.clone(), key2.into()).unwrap();
    let edited = reopened.get(Id::from_name("place-0-0")).unwrap().unwrap();
    assert!(edited.label.ends_with("(edited)"));
    let untouched = reopened.get(Id::from_name("place-19-19")).unwrap().unwrap();
    assert_eq!(untouched.label, "Region 19:19");
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TestNode {
    #[serde(with = "compact_id")]
    id: Id,
    pos: [f64; 2],
}
impl SpatialNode for TestNode {
    fn node_id(&self) -> Id {
        self.id
    }
    fn node_point(&self) -> [f64; 2] {
        self.pos
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TestEdge {
    #[serde(with = "compact_id")]
    id: Id,
    #[serde(with = "compact_id")]
    from: Id,
    #[serde(with = "compact_id")]
    to: Id,
    #[serde(with = "compact_geometry")]
    geometry: Geometry,
}
impl SpatialEdge for TestEdge {
    fn edge_id(&self) -> Id {
        self.id
    }
    fn start_node(&self) -> Id {
        self.from
    }
    fn end_node(&self) -> Id {
        self.to
    }
    fn edge_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

#[test]
fn spatial_graph_slices_with_boundary_port_nodes() {
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    for i in 0..40 {
        nodes.push(TestNode {
            id: Id::from_name(&format!("n-{i}")),
            pos: [i as f64 * 100.0, 0.0],
        });
    }
    for i in 0..39 {
        let a = nodes[i].pos;
        let b = nodes[i + 1].pos;
        edges.push(TestEdge {
            id: Id::from_name(&format!("e-{i}")),
            from: nodes[i].id,
            to: nodes[i + 1].id,
            geometry: Geometry::LineString {
                coordinates: vec![Position::xy(a[0], a[1]), Position::xy(b[0], b[1])],
            },
        });
    }
    let graph = SpatialGraph::from_parts_with_sizes(nodes, edges, 4, 4, vec![]);
    let store = MemoryStore::new();
    let key = "map/products/drainage/rev1.avpk";
    graph.write_to(store.as_ref(), key).unwrap();

    let opened = SpatialGraph::<TestNode, TestEdge>::open(store.clone(), key.into()).unwrap();
    // Slice covering edges 4..=6; edge 6 terminates at node 7 outside the strict window.
    let sub = opened
        .slice_bounds(Bounds(450.0, -10.0, 650.0, 10.0))
        .unwrap();
    assert_eq!(sub.edge_len(), 3);
    // All endpoint nodes of sliced edges are preserved via boundary ports.
    for edge in sub.load_all().unwrap().1 {
        assert!(sub.node(edge.from).unwrap().is_some());
        assert!(sub.node(edge.to).unwrap().is_some());
    }
    assert_eq!(
        opened.incident_edges(Id::from_name("n-20")).unwrap().len(),
        2
    );
}

#[test]
fn tiled_field_samples_lazily_and_slices_windows() {
    let (cols, rows) = (65, 65);
    let vals: Vec<[f32; 2]> = (0..rows)
        .flat_map(|j| (0..cols).map(move |i| [(i * 10) as f32, (j * 20) as f32]))
        .collect();
    let spec = super::tiled_field::FieldSpec {
        bounds: Bounds(0.0, 0.0, 6400.0, 6400.0),
        cols,
        rows,
        wrap: None,
        tile_size: 16,
    };
    let field = TiledField::from_spec(spec, &vals, vec![]).unwrap();
    assert_eq!(field.tile_count(), 25);

    let store = MemoryStore::new();
    let key = "map/products/thermal/rev1.avpk";
    field.write_to(store.as_ref(), key).unwrap();

    let opened = TiledField::<2>::open(store.clone(), key.into()).unwrap();
    assert_eq!(opened.loaded_tile_count(), 0);
    let sample = opened.at([550.0, 750.0]).unwrap().unwrap();
    assert!((sample[0] - 55.0).abs() < 1e-3 && (sample[1] - 150.0).abs() < 1e-3);
    assert_eq!(opened.loaded_tile_count(), 1);

    let sliced = opened
        .slice_bounds(Bounds(5000.0, 5000.0, 6000.0, 6000.0))
        .unwrap();
    assert!(opened.loaded_tile_count() <= 5);
    let s2 = sliced.at([5500.0, 5500.0]).unwrap().unwrap();
    assert!((s2[0] - 550.0).abs() < 1e-3 && (s2[1] - 1100.0).abs() < 1e-3);
}

#[test]
fn adaptive_surface_packs_macro_blocks_slices_and_invalidates_cow() {
    let field = |[x, y]: [f64; 2]| (x * 0.01).sin() * 200.0 + (y * 0.02).cos() * 150.0;
    let mut surface = Surface::new(Bounds(0.0, 0.0, 512.0, 512.0), 1.0, 0.1).unwrap();
    surface.materialize(Bounds(0.0, 0.0, 512.0, 512.0), &field);
    // 32x32 tiles => 4x4 = 16 macro-blocks (8x8 tiles each).
    let packed = AdaptiveSurface::from_surface(&surface);
    assert_eq!(packed.block_count(), 16);

    let store = MemoryStore::new();
    let key = "map/surfaces/rev1.avpk";
    packed.write_to(store.as_ref(), key).unwrap();

    let opened = AdaptiveSurface::open(store.clone(), key.into()).unwrap();
    assert_eq!(opened.loaded_block_count(), 0);
    let sub = opened
        .load_surface_bounds(Bounds(0.0, 0.0, 64.0, 64.0))
        .unwrap();
    assert_eq!(opened.loaded_block_count(), 1);
    let expected = surface.sample([32.5, 41.2], 1.0).unwrap().unwrap();
    let actual = sub.sample([32.5, 41.2], 1.0).unwrap().unwrap();
    assert!((expected - actual).abs() < 1e-9);

    // Copy-on-write invalidation touches only intersecting macro-blocks.
    let fresh = AdaptiveSurface::open(store.clone(), key.into()).unwrap();
    let inv = fresh.invalidate(Bounds(0.0, 0.0, 20.0, 20.0)).unwrap();
    assert_eq!(inv.loaded_block_count(), 1);
    let key2 = "map/surfaces/rev2.avpk";
    inv.write_to(store.as_ref(), key2).unwrap();
    let reopened = AdaptiveSurface::open(store.clone(), key2.into())
        .unwrap()
        .to_surface()
        .unwrap();
    assert!(reopened.sample([10.0, 10.0], 1.0).unwrap().is_none());
    assert!(reopened.sample([400.0, 400.0], 1.0).unwrap().is_some());
}

#[test]
fn keyed_table_and_document_load_selectively() {
    let mut entries = Vec::new();
    for i in 0..200u32 {
        entries.push((Id::from_name(&format!("soil-{i}")), format!("catena-{i}")));
    }
    let table = KeyedTable::from_entries_with_chunk_size(entries, 20, vec![]);
    assert_eq!(table.chunk_count(), 10);

    let store = MemoryStore::new();
    let key = "map/products/soils/rev1.avpk";
    table.write_to(store.as_ref(), key).unwrap();

    let opened = KeyedTable::<Id, String>::open(store.clone(), key.into()).unwrap();
    assert_eq!(opened.loaded_chunk_count(), 0);
    let k = Id::from_name("soil-42");
    assert_eq!(opened.get(&k).unwrap().as_deref(), Some("catena-42"));
    assert_eq!(opened.loaded_chunk_count(), 1);

    let doc = Document::new(vec!["era-1".to_owned(), "era-2".to_owned()]);
    let dkey = "map/products/past/rev1.avpk";
    doc.write_to(store.as_ref(), dkey).unwrap();
    let opened_doc = Document::<Vec<String>>::open(store.clone(), dkey.into()).unwrap();
    assert!(!opened_doc.is_loaded());
    assert_eq!(opened_doc.get().unwrap().len(), 2);
}

#[test]
fn ledger_reuses_unchanged_packs_and_loads_only_declared_reads() {
    use super::ledger;
    use crate::{
        geography::{Outcome, Owned},
        geology::{Geology, Product, Settings},
        past::WorldPast,
        processes::ProcessId::{
            self, Elevation, GeologicalProvinces, LandformDefinitions, LandmassTopology,
        },
        stage::{Change, Origin, Revision},
    };
    use atlas_map::MapRef;

    let mut g = Geology::default();
    let make_origin = |owner: ProcessId| Origin {
        notices: Default::default(),
        owner: owner.owner().into(),
        producer: owner.owner().into(),
        strategy: "test".into(),
        seed: 7,
        instructions: Id::NIL,
        inputs: vec![],
        base: None,
        cause: None,
        change: Change::Whole,
    };
    let land = std::sync::Arc::new(crate::continents::Continents {
        land: vec![],
        ..Default::default()
    });
    let rock = std::sync::Arc::new(crate::structure::Structure {
        provinces: vec![],
        belts: vec![],
    });
    let forms = std::sync::Arc::new(crate::landforms::Landforms::default());
    let terrain = std::sync::Arc::new(crate::elevation::Terrain {
        earthworks: vec![],
        geography: None,
        sampling_metres: None,
        adaptive_multiplier: None,
        constructed: false,
        local: false,
        frame: Bounds(0., 0., 1000., 1000.),
        footprint: None,
        wavelength: 100.,
        belt_width: None,
        seed: 7,
        roughness: 0.5,
        continents: land.clone(),
        structure: rock.clone(),
        forms: forms.clone(),
        anchors: vec![],
        grades: vec![],
        ..crate::elevation::Terrain::default()
    });
    let mut cand = g.branch();
    cand.install(
        vec![
            Revision::create(make_origin(LandmassTopology), Product::Land(land)).unwrap(),
            Revision::create(make_origin(GeologicalProvinces), Product::Rock(rock)).unwrap(),
            Revision::create(make_origin(LandformDefinitions), Product::Forms(forms)).unwrap(),
            Revision::create(make_origin(Elevation), Product::Height(terrain)).unwrap(),
            Revision::create(
                make_origin(WorldPast::ID),
                Product::Geography(std::sync::Arc::new(Outcome::Past(WorldPast::default()))),
            )
            .unwrap(),
        ],
        |_| Ok(()),
    )
    .unwrap();
    g.accept(cand).unwrap();

    let store = MemoryStore::new();
    let map_ref = MapRef {
        map_id: Id::from_name("map-lazy"),
        revision: Id::from_name("rev-1"),
    };
    let products = ledger::write_geology_products(store.as_ref(), map_ref.map_id, &g).unwrap();
    let manifest = ledger::RevisionManifest {
        frame: Bounds(0., 0., 1000., 1000.),
        space: Id::from_name("space"),
        world: Id::from_name("world"),
        parent: None,
        footprint: None,
        settings: Settings::default(),
        checkpoint: g.id,
        products,
        parent_inputs: Default::default(),
        prior: vec![],
        surface: None,
    };
    ledger::write_manifest(store.as_ref(), &map_ref, &manifest).unwrap();
    let writes_after_rev1 = store.writes();

    // Opening lazily loads zero product packs; origin metadata works immediately.
    let m2 = ledger::read_manifest(store.clone(), &map_ref).unwrap();
    let mut lazy = ledger::open_lazy_geology(store.clone(), &m2, None);
    assert_eq!(lazy.loaded_count(), 0);
    assert_eq!(
        lazy.revision_id(WorldPast::ID),
        g.revision_id(WorldPast::ID)
    );
    assert!(lazy.origin_of(Elevation).is_some());

    // Loading reads for `magic-sources` loads only geology products, leaving `world-past` lazy.
    lazy.ensure_reads_for(ProcessId::MagicSources).unwrap();
    assert!(lazy.revision(Elevation).is_some());
    assert!(lazy.revision(WorldPast::ID).is_none());
    assert!(lazy.stored.contains_key(WorldPast::ID.owner()));

    // Re-writing carries forward unloaded `world-past` and skips existing geology packs (0 writes!).
    let _ = ledger::write_geology_products(store.as_ref(), map_ref.map_id, &lazy).unwrap();
    assert_eq!(store.writes(), writes_after_rev1);

    // Withdrawing a product and reinstalling it under the same revision id (e.g. a stage rerun
    // after algorithm changes with unchanged inputs) must overwrite the stale pack on disk.
    let rerun_rev = (**lazy.revision(Elevation).unwrap()).clone();
    let mut cand = lazy.branch();
    cand.withdraw(Elevation);
    cand.install(vec![rerun_rev], |_| Ok(())).unwrap();
    lazy.accept(cand).unwrap();
    let _ = ledger::write_geology_products(store.as_ref(), map_ref.map_id, &lazy).unwrap();
    assert_eq!(
        store.writes(),
        writes_after_rev1 + 1,
        "withdrawn and recomputed product must overwrite stale pack even when rev.id matches"
    );
}

#[test]
fn geology_and_climate_products_round_trip_and_slice_by_bounds() {
    use super::products::geology_climate;
    use crate::{
        climate::{
            grid::{Field, Grid},
            Moisture, Thermal, Wind,
        },
        continents::{Continents, LandOrigin, Landmass},
    };

    let store = MemoryStore::new();

    // Continents SpatialSet round-trip + spatial slice.
    let mut masses = Vec::new();
    for i in 0..80 {
        let x = (i % 10) as f64 * 1000.0;
        let y = (i / 10) as f64 * 1000.0;
        masses.push(std::sync::Arc::new(Landmass {
            id: Id::from_name(&format!("mass-{i}")),
            origin: LandOrigin::Continental,
            geometry: square(x, y, 500.0),
            pinned: false,
            reaches: Vec::new(),
        }));
    }
    let continents = Continents {
        land: masses,
        ..Default::default()
    };
    let land_key = "m/products/land/r1.avpk";
    geology_climate::write_continents(store.as_ref(), land_key, &continents).unwrap();
    let full = geology_climate::load_continents(store.clone(), land_key.into(), None).unwrap();
    assert_eq!(full.land.len(), 80);
    let sliced = geology_climate::load_continents(
        store.clone(),
        land_key.into(),
        Some(Bounds(0.0, 0.0, 1200.0, 1200.0)),
    )
    .unwrap();
    assert_eq!(sliced.land.len(), 4);

    // Climate TiledField round-trip + window slice for Wind, Thermal, and Moisture.
    let grid = Grid {
        bounds: Bounds(0.0, 0.0, 6400.0, 6400.0),
        cols: 65,
        rows: 65,
        wrap: None,
    };
    let w_field = Field::from_fn(&grid, |_, [x, y]| [1.0, 0.0, x * 0.01, y * 0.01, 0.2, 0.1]);
    let wind = Wind {
        field: w_field,
        streamlines: vec![],
    };
    let wind_key = "m/products/wind/r1.avpk";
    geology_climate::write_wind(store.as_ref(), wind_key, &wind).unwrap();
    let wind_slice = geology_climate::load_wind(
        store.clone(),
        wind_key.into(),
        Some(Bounds(4800.0, 4800.0, 5600.0, 5600.0)),
    )
    .unwrap();
    let s_orig = wind.sample([5200.0, 5200.0]).unwrap();
    let s_slice = wind_slice.sample([5200.0, 5200.0]).unwrap();
    assert!((s_orig.vector[0] - s_slice.vector[0]).abs() < 1e-3);

    let t_field = Field::from_fn(&grid, |_, [x, _]| [15.0 + x * 0.001, 10.0, 0.0, 0.0]);
    let thermal = Thermal {
        field: t_field,
        anchors: vec![],
    };
    let t_key = "m/products/thermal/r1.avpk";
    geology_climate::write_thermal(store.as_ref(), t_key, &thermal).unwrap();
    let t_reopened = geology_climate::load_thermal(store.clone(), t_key.into(), None).unwrap();
    assert!(
        (thermal.sample([1000.0, 1000.0]).unwrap().mean_c
            - t_reopened.sample([1000.0, 1000.0]).unwrap().mean_c)
            .abs()
            < 1e-3
    );

    let m_field = Field::from_fn(&grid, |_, [_, y]| [800.0 + y * 0.1, 1000.0, 0.3, 0.1]);
    let moisture = Moisture {
        field: m_field,
        anchors: vec![],
    };
    let m_key = "m/products/moisture/r1.avpk";
    geology_climate::write_moisture(store.as_ref(), m_key, &moisture).unwrap();
    let m_reopened = geology_climate::load_moisture(store.clone(), m_key.into(), None).unwrap();
    assert!(
        (moisture.sample([2000.0, 2000.0]).unwrap().annual_mm
            - m_reopened.sample([2000.0, 2000.0]).unwrap().annual_mm)
            .abs()
            < 1e-2
    );
}

#[test]
fn hydrology_and_ecology_products_slice_and_compress() {
    use super::products::hydrology_ecology_magic as hem;
    use crate::{
        ecology::{ResourceKind, ResourceSite, Resources},
        hydrology::{Outlet, OutletKind, Reach, WaterNetwork},
    };

    let store = MemoryStore::new();

    // Resources SpatialSet: 120 sites across a grid; slice should pull only overlapping subset.
    let mut sites = Vec::new();
    for i in 0..120 {
        let x = (i % 12) as f64 * 500.0;
        let y = (i / 12) as f64 * 500.0;
        sites.push(ResourceSite {
            id: Id::from_name(&format!("res-{i}")),
            source: Id::from_name(&format!("src-{i}")),
            kind: ResourceKind::MineralVein,
            geometry: square(x, y, 200.0),
            grade: 0.7,
            access: 0.5,
            burial_m: 10.0,
            severity: 0.0,
            pinned: false,
            commodity: None,
            species: None,
            episodic: false,
            drawn: true,
            setting: None,
        });
    }
    let resources = Resources {
        sites,
        ..Default::default()
    };
    let res_key = "m/products/resources/r1.avpk";
    hem::write_resources(store.as_ref(), res_key, &resources).unwrap();
    let sliced = hem::load_resources(
        store.clone(),
        res_key.into(),
        Some(Bounds(0.0, 0.0, 600.0, 600.0)),
    )
    .unwrap();
    assert_eq!(sliced.sites.len(), 4);

    // WaterNetwork SpatialGraph round-trip + spatial slice.
    let mut reaches = Vec::new();
    for i in 0..30 {
        let x = i as f64 * 200.0;
        reaches.push(Reach {
            id: Id::from_name(&format!("reach-{i}")),
            pinned: false,
            downstream: (i + 1 < 30).then(|| Id::from_name(&format!("reach-{}", i + 1))),
            outlet: Outlet {
                id: Id::from_name("sea"),
                kind: OutletKind::Ocean,
                position: [6000.0, 0.0],
            },
            geometry: Geometry::LineString {
                coordinates: vec![Position::xy(x, 0.0), Position::xy(x + 200.0, 0.0)],
            },
            contributing_area_m2: 1e6,
            runoff_m3_s: 5.0,
            perennial: true,
            width_m: 12.0,
            depth_m: 1.5,
            stages_m: [100.0, 95.0],
            slope: 0.01,
            metric: false,
        });
    }
    let water = WaterNetwork {
        reaches,
        ..Default::default()
    };
    let w_key = "m/products/rivers-lakes/r1.avpk";
    hem::write_water(store.as_ref(), w_key, &water).unwrap();
    let w_slice = hem::load_water(
        store.clone(),
        w_key.into(),
        Some(Bounds(500.0, -50.0, 1100.0, 50.0)),
    )
    .unwrap();
    assert!(w_slice.reaches.len() >= 3 && w_slice.reaches.len() <= 5);
}

#[test]
fn civilization_and_street_products_slice_and_every_process_maps_to_a_container() {
    use super::products::civilization_urban as cu;
    use crate::{
        civilization::{Cultures, Extent, Passage, RegionalWays, Way},
        processes::PROCESSES,
        street::{AccessNetwork, Holding, HoldingUse, Holdings, Link, StreetKind},
    };

    let store = MemoryStore::new();

    // Cultures SpatialSet slicing.
    let mut extents = Vec::new();
    for i in 0..80 {
        let x = (i % 10) as f64 * 400.0;
        let y = (i / 10) as f64 * 400.0;
        extents.push(Extent {
            id: Id::from_name(&format!("cult-{i}")),
            kind: crate::civilization::Affiliation::Culture,
            geometry: square(x, y, 250.0),
        });
    }
    let cultures = Cultures {
        extents,
        ..Default::default()
    };
    let c_key = "m/products/cultures/r1.avpk";
    cu::write_cultures(store.as_ref(), c_key, &cultures).unwrap();
    let c_slice = cu::load_cultures(
        store.clone(),
        c_key.into(),
        Some(Bounds(0.0, 0.0, 500.0, 500.0)),
    )
    .unwrap();
    assert_eq!(c_slice.extents.len(), 4);

    // RegionalWays SpatialGraph slicing.
    let mut segments = Vec::new();
    for i in 0..24 {
        let x = i as f64 * 100.0;
        segments.push(Way {
            id: Id::from_name(&format!("way-{i}")),
            from: Id::from_name(&format!("p-{i}")),
            to: Id::from_name(&format!("p-{}", i + 1)),
            geometry: Geometry::LineString {
                coordinates: vec![Position::xy(x, 0.0), Position::xy(x + 100.0, 0.0)],
            },
            mode: Passage::Road,
            use_weight: 1.0,
            crossings: vec![],
            causes: vec![],
        });
    }
    let ways = RegionalWays {
        segments,
        journeys: vec![],
        passes: vec![],
    };
    let ways_key = "m/products/ways/r1.avpk";
    cu::write_ways(store.as_ref(), ways_key, &ways).unwrap();
    let ways_slice = cu::load_ways(
        store.clone(),
        ways_key.into(),
        Some(Bounds(250.0, -20.0, 550.0, 20.0)),
    )
    .unwrap();
    assert_eq!(ways_slice.segments.len(), 4);

    // Street AccessNetwork SpatialGraph + Holdings SpatialSet round-trip.
    let link = Link {
        id: Id::from_name("st-1"),
        from: [0.0, 0.0],
        to: [100.0, 0.0],
        path: vec![[0.0, 0.0], [50.0, 4.0], [100.0, 0.0]],
        from_node: Id::from_name("sn-0"),
        to_node: Id::from_name("sn-1"),
        width_m: 8.0,
        kind: StreetKind::Street,
        source: None,
        inherited: false,
        stairs: false,
        locally_refined: false,
    };
    let access = AccessNetwork {
        links: vec![link],
        ..Default::default()
    };
    let s_key = "m/products/streets/r1.avpk";
    cu::write_streets(store.as_ref(), s_key, &access).unwrap();
    assert_eq!(
        cu::load_streets(store.clone(), s_key.into(), None)
            .unwrap()
            .links
            .len(),
        1
    );

    let holdings = Holdings {
        lots: vec![Holding {
            id: Id::from_name("lot-1"),
            area: Id::from_name("area-1"),
            district: None,
            settlement: Id::from_name("set-1"),
            geometry: square(10.0, 10.0, 30.0),
            use_kind: HoldingUse::Dwelling,
            street: Id::from_name("st-1"),
            published_way: Id::from_name("pw-1"),
            entry: [10.0, 25.0],
            bearing: [1.0, 0.0],
            inward: [0.0, 1.0],
            frontage_m: 30.0,
            depth_m: 30.0,
            corner: false,
            square_facing: false,
            standing: 0.5,
            court_access: false,
        }],
    };
    let h_key = "m/products/holdings/r1.avpk";
    cu::write_holdings(store.as_ref(), h_key, &holdings).unwrap();
    assert_eq!(
        cu::load_holdings(store.clone(), h_key.into(), None)
            .unwrap()
            .lots
            .len(),
        1
    );

    // Every registered process's owner text reaches its loader (none rejected as unknown).
    for spec in PROCESSES.iter() {
        let owner = spec.entry.key.owner();
        let missing = super::ledger::StoredProduct {
            id: Id::NIL,
            origin: crate::stage::Origin {
                notices: Default::default(),
                owner: owner.into(),
                producer: owner.into(),
                strategy: "test".into(),
                seed: 0,
                instructions: Id::NIL,
                inputs: vec![],
                base: None,
                cause: None,
                change: crate::stage::Change::Whole,
            },
            pack: super::ProductRef {
                revision_id: Id::NIL,
                key: "nonexistent".into(),
                kind: 1,
            },
        };
        let err = super::products::load_product(store.clone(), &missing, None, None).unwrap_err();
        assert!(
            !err.contains("Unknown generation product owner"),
            "Process {owner} missing from store::products::load_product: {err}"
        );
    }
}

#[test]
fn living_head_and_bounded_gc_prune_superseded_packs_and_sidecars_safely() {
    use super::{ledger, ByteStore};
    use crate::{
        geography::{Outcome, Owned},
        geology::{Geology, Product, Settings},
        past::{Episode, EpisodeKind, WorldPast},
        stage::{Change, Origin, Revision},
    };
    use atlas_map::MapRef;
    use std::sync::Arc;

    let store = MemoryStore::new();
    let map_id = Id::from_name("gc-world");
    let sibling_id = Id::from_name("gc-sibling");
    let sibling_key = format!("{sibling_id}/manifests/{}.avpk", Id::from_name("sib-r1"));
    store.put(&sibling_key, b"keep-sibling").unwrap();

    let make_past = |seed: u64| {
        let origin = Origin {
            notices: Default::default(),
            owner: WorldPast::ID.owner().into(),
            producer: WorldPast::ID.owner().into(),
            strategy: "test".into(),
            seed,
            instructions: Id::NIL,
            inputs: vec![],
            base: None,
            cause: None,
            change: Change::Whole,
        };
        let past = WorldPast {
            episodes: vec![Episode {
                kind: EpisodeKind::GlacialMaximum,
                age_years: 20_000.0 + seed as f64,
                summer_cooling_c: 5.0,
                rain: 0.8,
                sea_level_m: -110.0,
            }],
        };
        Revision::create(origin, Product::Geography(Arc::new(Outcome::Past(past)))).unwrap()
    };

    let mut prior: Vec<ledger::PriorRef> = Vec::new();
    let mut published: Vec<(MapRef, String, String, String)> = Vec::new();

    for step in 1..=6u64 {
        let mut g = Geology::default();
        let mut cand = g.branch();
        cand.install(vec![make_past(step)], |_| Ok(())).unwrap();
        g.accept(cand).unwrap();

        let r = MapRef {
            map_id,
            revision: Id::from_name(&format!("rev-{step}")),
        };
        let products = ledger::write_geology_products(store.as_ref(), map_id, &g).unwrap();
        let prod_key = products[WorldPast::ID.owner()].pack.key.clone();
        let sidecar_key = format!("{prod_key}.volcanics");
        store.put(&sidecar_key, b"sidecar").unwrap();
        let surf_key = super::surface_key(map_id, r.revision);
        store.put(&surf_key, b"surface").unwrap();

        let kept_tail = &prior[prior.len().saturating_sub(ledger::MAX_PRIOR_REVISIONS)..];
        let manifest = ledger::RevisionManifest {
            frame: Bounds(0., 0., 1000., 1000.),
            space: Id::from_name("space"),
            world: Id::from_name("world"),
            parent: None,
            footprint: None,
            settings: Settings::default(),
            checkpoint: g.id,
            products,
            parent_inputs: Default::default(),
            prior: kept_tail.to_vec(),
            surface: Some(surf_key.clone()),
        };
        ledger::write_manifest(store.as_ref(), &r, &manifest).unwrap();
        ledger::write_head(store.as_ref(), &r).unwrap();
        let _ = ledger::gc_map_packs(store.clone(), &r).unwrap();

        prior.push(ledger::PriorRef {
            checkpoint: g.id,
            reference: r.clone(),
        });
        published.push((r, prod_key, sidecar_key, surf_key));
    }

    // Living head resolves map_id directly to rev-6 and rejects unknown maps without head.avpk.
    let latest_ref = published[5].0.clone();
    assert_eq!(
        ledger::live_head(store.clone(), map_id).unwrap(),
        latest_ref
    );
    assert!(ledger::live_head(store.clone(), Id::from_name("missing-map")).is_err());

    // Steps 1 and 2 (beyond head + MAX_PRIOR_REVISIONS=3) have manifests, packs, sidecars, and surfaces pruned.
    for (old_ref, prod, sidecar, surf) in &published[..2] {
        assert!(!ledger::available(store.as_ref(), old_ref).unwrap());
        assert!(!store.exists(prod).unwrap());
        assert!(!store.exists(sidecar).unwrap());
        assert!(!store.exists(surf).unwrap());
    }
    // Steps 3..=6 (3 prior + active head) remain intact along with their sidecars and surfaces.
    for (kept_ref, prod, sidecar, surf) in &published[2..] {
        assert!(ledger::available(store.as_ref(), kept_ref).unwrap());
        assert!(store.exists(prod).unwrap());
        assert!(store.exists(sidecar).unwrap());
        assert!(store.exists(surf).unwrap());
    }
    // Sibling map objects are untouched.
    assert!(store.exists(&sibling_key).unwrap());
}

#[test]
fn inherited_unloaded_parent_products_persist_under_child_map_prefix() {
    use super::{ledger, ByteStore};
    use crate::{
        geography::{
            batch::{Inputs, Operation, Plan},
            Outcome, Owned,
        },
        geology::{Geology, Product, Settings, Stage},
        past::{Episode, EpisodeKind, WorldPast},
        stage::{Change, Origin, Revision},
    };
    use atlas_map::MapRef;
    use std::sync::Arc;

    let store = MemoryStore::new();
    let parent_id = Id::from_name("parent-map");
    let child_id = Id::from_name("child-map");

    let mut parent_geo = Geology::default();
    let mut cand = parent_geo.branch();
    let past = WorldPast {
        episodes: vec![Episode {
            kind: EpisodeKind::Pluvial,
            age_years: 12_500.0,
            summer_cooling_c: 1.5,
            rain: 1.35,
            sea_level_m: -25.0,
        }],
    };
    let rev = Revision::create(
        Origin {
            notices: Default::default(),
            owner: WorldPast::ID.owner().into(),
            producer: WorldPast::ID.owner().into(),
            strategy: "world".into(),
            seed: 9,
            instructions: Id::NIL,
            inputs: vec![],
            base: None,
            cause: None,
            change: Change::Whole,
        },
        Product::Geography(Arc::new(Outcome::Past(past))),
    )
    .unwrap();
    cand.install(vec![rev], |_| Ok(())).unwrap();
    parent_geo.accept(cand).unwrap();

    let parent_ref = MapRef {
        map_id: parent_id,
        revision: Id::from_name("p-r1"),
    };
    let parent_products =
        ledger::write_geology_products(store.as_ref(), parent_id, &parent_geo).unwrap();
    let parent_manifest = ledger::RevisionManifest {
        frame: Bounds(0., 0., 10_000., 10_000.),
        space: Id::from_name("space"),
        world: Id::from_name("world"),
        parent: None,
        footprint: None,
        settings: Settings::default(),
        checkpoint: parent_geo.id,
        products: parent_products,
        parent_inputs: Default::default(),
        prior: vec![],
        surface: None,
    };
    ledger::write_manifest(store.as_ref(), &parent_ref, &parent_manifest).unwrap();

    // Open parent lazily (0 products loaded in memory!) and inherit `world-past` into child.
    let lazy_parent = ledger::open_lazy_geology(store.clone(), &parent_manifest, None);
    assert_eq!(lazy_parent.loaded_count(), 0);
    let settings = Settings::default();
    let stage = Stage {
        frame: Bounds(0., 0., 2_000., 2_000.),
        footprint: None,
        parent: Some(&lazy_parent),
        settings: &settings,
    };
    let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
    let mut child_cand = Geology::default().branch();
    fn inherit_past_only(_: Inputs<'_>) -> Result<Plan, String> {
        Ok(Plan {
            operations: vec![Operation::Inherit {
                owner: WorldPast::ID,
            }],
        })
    }
    stage
        .generate_processes(&k, &mut child_cand, inherit_past_only)
        .unwrap();
    let mut child_geo = Geology::default();
    child_geo.accept(child_cand).unwrap();

    let child_stored =
        ledger::write_geology_products(store.as_ref(), child_id, &child_geo).unwrap();
    let child_pack_key = &child_stored[WorldPast::ID.owner()].pack.key;
    assert!(
        child_pack_key.starts_with(&format!("{child_id}/products/")),
        "inherited product must persist under child's own map prefix, got {child_pack_key}"
    );

    // Deleting the entire parent prefix leaves the child's inherited product readable.
    store.delete_prefix(&parent_id.to_string()).unwrap();
    let child_manifest = ledger::RevisionManifest {
        frame: Bounds(0., 0., 2_000., 2_000.),
        space: Id::from_name("space"),
        world: Id::from_name("world"),
        parent: Some(parent_id),
        footprint: None,
        settings,
        checkpoint: child_geo.id,
        products: child_stored,
        parent_inputs: Default::default(),
        prior: vec![],
        surface: None,
    };
    let mut reopened = ledger::open_lazy_geology(store.clone(), &child_manifest, None);
    reopened.ensure_loaded(WorldPast::ID).unwrap();
    assert_eq!(
        WorldPast::get(&reopened).unwrap().episodes[0].age_years,
        12_500.0
    );
}

#[test]
fn climate_tiled_field_slices_only_intersecting_tiles_even_with_regional_boundary() {
    use crate::{
        climate::{
            grid::{Field, Grid},
            Thermal,
        },
        store::products::geology_climate,
    };

    let store = MemoryStore::new();
    let grid = Grid {
        bounds: Bounds(0.0, 0.0, 16_000.0, 16_000.0),
        cols: 161,
        rows: 161,
        wrap: None,
    };
    let parent_grid = Grid {
        bounds: Bounds(-4_000.0, -4_000.0, 20_000.0, 20_000.0),
        cols: 25,
        rows: 25,
        wrap: None,
    };
    let parent_field = Field::from_fn(&parent_grid, |_, [x, y]| {
        [8.0 + x * 0.0004, 14.0, y * 0.0001, 0.0]
    });
    let weights: Vec<f32> = (0..grid.count())
        .map(|i| {
            let [x, y] = grid.point(i);
            let edge = x.min(16_000.0 - x).min(y).min(16_000.0 - y);
            ((edge / 3_200.0).clamp(0.0, 1.0)) as f32
        })
        .collect();
    let mut t_field = Field::from_fn(&grid, |_, [x, y]| {
        [16.0 + (x * 0.002).sin() * 4.0 + y * 0.0003, 11.0, 0.0, 0.0]
    });
    t_field.boundary = Some(Box::new((parent_field, weights)));
    let thermal = Thermal {
        field: t_field,
        anchors: vec![],
    };

    let key = "country/products/temperature/r1.avpk";
    geology_climate::write_thermal(store.as_ref(), key, &thermal).unwrap();
    let full_bytes = store.object_len(key).unwrap();
    store.reset_stats();

    let window = Bounds(1_200.0, 1_200.0, 2_200.0, 2_200.0);
    let sliced = geology_climate::load_thermal(store.clone(), key.into(), Some(window)).unwrap();
    assert!(
        sliced.field.grid.cols < 40 && sliced.field.grid.rows < 40,
        "regional climate TiledField with boundary must slice to sub-window, got {}x{}",
        sliced.field.grid.cols,
        sliced.field.grid.rows
    );
    assert!(
        store.range_bytes() < full_bytes,
        "expected window tile load ({} B) smaller than full pack ({full_bytes} B)",
        store.range_bytes()
    );
    for p in [[1_350.0, 1_450.0], [1_700.0, 1_800.0], [2_100.0, 1_950.0]] {
        let a = thermal.sample(p).unwrap().mean_c;
        let b = sliced.sample(p).unwrap().mean_c;
        assert!(
            (a - b).abs() < 1e-4,
            "sliced regional climate with boundary collar drifted at {p:?}: {a} vs {b}"
        );
    }
}
