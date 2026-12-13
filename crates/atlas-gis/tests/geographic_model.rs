use atlas_gis::{
    map_store::{FeatureQuery, MapStore},
    sql::Database,
};
use atlas_map::{
    regions::as_region, Bounds, Geometry, Id, LayerCatalog, LayerSource, MapDescriptor, MapFeature,
    MapFeatureCatalog, MapFeatureType, MapLayer, MapRelation, Position, PublicationBatch,
    PublishedAsset, Publisher, VectorSource,
};
use serde_json::json;
use std::{collections::BTreeMap, rc::Rc};

fn id(name: &str) -> Id {
    Id::from_name(name)
}

fn test_map() -> MapDescriptor {
    let mut map: MapDescriptor = serde_json::from_value(json!({
        "reference": {"mapId": id("geo-world"), "revision": id("rev-1")},
        "worldId": id("world"),
        "name": "Geo World",
        "parent": null,
        "state": "incomplete",
        "primarySpaceId": id("surface"),
        "profile": "world",
        "regionScale": {"level": 0, "nextArea": 2500, "subdivision": 25, "minimumWidth": 0.001, "enabled": true},
        "footprint": {"type": "Polygon", "coordinates": [[[-100000, -100000], [100000, -100000], [100000, 100000], [-100000, 100000], [-100000, -100000]]]},
        "bounds": [-100000, -100000, 100000, 100000],
        "spaces": [{
            "id": id("surface"),
            "parentSpaceId": null,
            "bounds": [-100000, -100000, 100000, 100000],
            "metresPerUnit": 1,
            "precision": 0.01,
            "periodicWidth": null,
            "frame": {"origin": [0, 0, 0], "rotation": 0, "floor": null}
        }],
        "layers": []
    }))
    .unwrap();
    map.layers.push(MapLayer {
        id: "vector:geology".into(),
        space_id: id("surface"),
        name: "Geology".into(),
        bounds: Bounds(-100_000., -100_000., 100_000., 100_000.),
        attribution: vec![],
        catalog: LayerCatalog {
            path: vec!["Geology".into()],
            common: true,
            feature_types: vec![MapFeatureType {
                id: "volcano".into(),
                label: "Volcano".into(),
                kind: "volcano".into(),
                path: vec!["Landforms".into()],
                count: 1,
                geometries: vec![],
                footprints: true,
                true_size: None,
                magic_depiction: None,
            }],
            default_style: None,
            presets: vec![],
            properties: BTreeMap::new(),
            examples: vec![],
            geometries: vec![],
        },
        source: LayerSource::Vector(VectorSource {
            asset_id: "geology-vec".into(),
            media_type: "application/vnd.atlas.vector".into(),
        }),
    });
    map
}

#[test]
fn lean_gis_round_trips_place_id_footprint_and_semantic_relations() {
    let mut store = MapStore::open_database(Rc::new(Database::open(":memory:").unwrap())).unwrap();
    let map = test_map();
    let place_id = id("mount-caldera-place");
    let province_id = id("volcanic-province");
    let volcano_id = id("mount-caldera-record");

    // Volcano summit sits at x=-10_000, while its edifice apron footprint extends east to x=+12_000.
    let apron = as_region(Geometry::Polygon {
        coordinates: vec![vec![
            Position::xy(-25_000., -15_000.),
            Position::xy(-25_000., 15_000.),
            Position::xy(12_000., 15_000.),
            Position::xy(12_000., -15_000.),
            Position::xy(-25_000., -15_000.),
        ]],
    })
    .unwrap();

    let volcano = MapFeature {
        id: volcano_id,
        space_id: id("surface"),
        entity_id: None,
        place_id: Some(place_id),
        layer_id: "vector:geology".into(),
        name: Some("Mount Caldera".into()),
        kind: "volcano".into(),
        type_id: "volcano".into(),
        catalog: MapFeatureCatalog {
            values: BTreeMap::new(),
            origin: "generated".into(),
            map_only: false,
        },
        geometry: Geometry::Point {
            coordinates: Position::xy(-10_000., 0.),
        },
        footprint: Some(apron.clone()),
        attributes: BTreeMap::new(),
        relations: vec![MapRelation {
            target_id: province_id,
            target_map_id: None,
            target_name: "Cinder Belt".into(),
            kind: "partOf".into(),
        }],
        causes: vec!["landforms".into()],
    };

    let asset = PublishedAsset {
        id: "geology-vec".into(),
        media_type: "application/vnd.atlas.vector".into(),
        location: "memory://geology-vec".into(),
        byte_length: 1,
        illustration: false,
    };
    store.begin(&map, None, false).unwrap();
    store
        .append(
            &map.reference,
            PublicationBatch {
                features: vec![volcano],
                assets: vec![asset.clone()],
                ..Default::default()
            },
        )
        .unwrap();
    store.finish(&map.reference).unwrap();

    let eastern_window = Bounds(5_000., -5_000., 25_000., 5_000.);

    let geometry_only = store
        .features(
            &map.reference,
            &FeatureQuery {
                space_id: id("surface"),
                bounds: Some(eastern_window),
                footprints: false,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        geometry_only.items.is_empty(),
        "geometry-only query should not match off-window summit point"
    );

    let with_footprints = store
        .features(
            &map.reference,
            &FeatureQuery {
                space_id: id("surface"),
                bounds: Some(eastern_window),
                footprints: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(with_footprints.items.len(), 1);
    let loaded = &with_footprints.items[0];
    assert_eq!(loaded.entity_id, None);
    assert_eq!(loaded.place_id, Some(place_id));
    assert_eq!(loaded.geographic_id(), place_id);
    assert_eq!(loaded.footprint.as_ref(), Some(&apron));
    assert_eq!(loaded.relations.len(), 1);
    assert_eq!(loaded.relations[0].kind, "partOf");

    let src_path =
        std::env::temp_dir().join(format!("vellum-geo-lean-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&src_path);
    let mut disk_store =
        MapStore::open_database(Rc::new(Database::open(src_path.to_str().unwrap()).unwrap()))
            .unwrap();
    disk_store.begin(&map, None, false).unwrap();
    disk_store
        .append(
            &map.reference,
            PublicationBatch {
                features: vec![loaded.clone()],
                assets: vec![asset],
                ..Default::default()
            },
        )
        .unwrap();
    disk_store.finish(&map.reference).unwrap();

    let copied = MapStore::open_database(Rc::new(Database::open(":memory:").unwrap())).unwrap();
    copied
        .copy_from(src_path.to_str().unwrap(), &map.reference)
        .unwrap();
    let _ = std::fs::remove_file(&src_path);

    let copied_hits = copied
        .features(
            &map.reference,
            &FeatureQuery {
                space_id: id("surface"),
                bounds: Some(eastern_window),
                footprints: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(copied_hits.items.len(), 1);
    assert_eq!(copied_hits.items[0].place_id, Some(place_id));
    assert_eq!(copied_hits.items[0].footprint.as_ref(), Some(&apron));
    assert_eq!(copied_hits.items[0].relations[0].kind, "partOf");
}
