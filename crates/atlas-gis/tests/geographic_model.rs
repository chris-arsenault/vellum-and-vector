use atlas_gis::{
    map_store::{FeatureQuery, MapStore},
    sql::Database,
};
use atlas_map::{
    AuthoringLevel, Bounds, Commitment, CourseReference, DimensionResolution, FeatureAuthority,
    GeographicProfile, Geometry, Id, LayerCatalog, LayerSource, MapDescriptor, MapFeature,
    MapFeatureCatalog, MapFeatureType, MapLayer, MapRelation, NamedRole, PopulationAccounting,
    Position, PublicationBatch, PublishedAsset, Publisher, ResolutionDimension, ResolutionState,
    SpatialRoleKind, VectorSource,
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
                footprints: false,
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
fn gis_round_trips_geographic_profile_named_roles_and_captures_off_map_influence() {
    let mut store = MapStore::open_database(Rc::new(Database::open(":memory:").unwrap())).unwrap();
    let map = test_map();
    let subject_id = id("mount-caldera-subject");
    let river_id = id("great-river");
    let volcano_id = id("mount-caldera-record");

    let profile = GeographicProfile::new(
        Commitment::Distribution {
            accounting: PopulationAccounting::WholePopulation,
        },
        ResolutionState {
            existence: DimensionResolution::Determined,
            location: DimensionResolution::Determined,
            extent: DimensionResolution::Approximate,
            structure: DimensionResolution::Open,
            composition: DimensionResolution::Open,
            relationships: DimensionResolution::Determined,
        },
        FeatureAuthority::generated()
            .with_dimension(ResolutionDimension::Existence, AuthoringLevel::Required)
            .with_dimension(ResolutionDimension::Location, AuthoringLevel::Pinned),
    );

    let edifice_poly = Geometry::Polygon {
        coordinates: vec![vec![
            Position::xy(-12_000., -2_000.),
            Position::xy(-12_000., 2_000.),
            Position::xy(-8_000., 2_000.),
            Position::xy(-8_000., -2_000.),
            Position::xy(-12_000., -2_000.),
        ]],
    };
    let roles = vec![
        NamedRole::new(
            "center",
            SpatialRoleKind::Locus {
                position: Position::xy(-10_000., 0.),
                uncertainty_m: Some(1_500.),
            },
        ),
        NamedRole::new(
            "summit",
            SpatialRoleKind::Site {
                position: Position::xy(-10_000., 0.),
            },
        ),
        NamedRole::new(
            "edifice",
            SpatialRoleKind::Body {
                geometry: edifice_poly.clone(),
                characteristic_m: 4_000.,
            },
        ),
        NamedRole::new(
            "belt",
            SpatialRoleKind::Region {
                geometry: edifice_poly,
            },
        ),
        NamedRole::new(
            "fissure-axis",
            SpatialRoleKind::Course {
                geometry: Geometry::LineString {
                    coordinates: vec![Position::xy(-11_000., 0.), Position::xy(-9_000., 0.)],
                },
                interval: Some(CourseReference {
                    course_id: river_id,
                    start_m: 1_200.,
                    end_m: 3_400.,
                    total_m: 50_000.,
                }),
            },
        ),
        NamedRole::new(
            "fissures",
            SpatialRoleKind::Network {
                geometry: Geometry::MultiLineString {
                    coordinates: vec![vec![Position::xy(-11_000., 0.), Position::xy(-9_000., 0.)]],
                },
            },
        ),
        // Geothermal reach extends 25 km east into x in [0, 20_000]!
        NamedRole::new(
            "geothermal",
            SpatialRoleKind::Influence {
                origin: Geometry::Point {
                    coordinates: Position::xy(-10_000., 0.),
                },
                reach_m: 25_000.,
                strength: 0.9,
            },
        ),
        NamedRole::new(
            "vent-spacing",
            SpatialRoleKind::Spacing {
                characteristic_m: 3_000.,
                clustering: 0.65,
            },
        ),
        NamedRole::new(
            "heat-band",
            SpatialRoleKind::FieldRef {
                product: "magic-fire".into(),
                channel: "warmth".into(),
                bounds: Bounds(-20_000., -10_000., 0., 10_000.),
            },
        ),
    ];

    let volcano = MapFeature {
        id: volcano_id,
        space_id: id("surface"),
        entity_id: None,
        place_id: Some(subject_id),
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
        footprint: None,
        profile: Some(profile.clone()),
        roles: roles.clone(),
        attributes: BTreeMap::new(),
        relations: vec![MapRelation {
            target_id: river_id,
            target_map_id: None,
            target_name: "Great River".into(),
            kind: "manifestationOf".into(),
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

    // Child window lies wholly east of Mount Caldera (x in [5_000, 25_000]), so the volcano's
    // primary point geometry at x=-10_000 is OFF-MAP, while its 25 km geothermal Influence reaches
    // x=+15_000 inside the child frame!
    let child_window = Bounds(5_000., -5_000., 25_000., 5_000.);

    let without_roles = store
        .features(
            &map.reference,
            &FeatureQuery {
                space_id: id("surface"),
                bounds: Some(child_window),
                include_roles: false,
                ..Default::default()
            },
        )
        .unwrap();
    assert!(
        without_roles.items.is_empty(),
        "geometry-only query should not match off-map center"
    );

    let with_roles = store
        .features(
            &map.reference,
            &FeatureQuery {
                space_id: id("surface"),
                bounds: Some(child_window),
                include_roles: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        with_roles.items.len(),
        1,
        "include_roles spatial query must capture off-map volcano whose Influence enters child frame"
    );
    let loaded = &with_roles.items[0];
    assert_eq!(
        loaded.entity_id, None,
        "entity_id stays reserved for MapEntity references"
    );
    assert_eq!(loaded.place_id, Some(subject_id));
    assert_eq!(loaded.geographic_id(), subject_id);
    assert_eq!(loaded.profile.as_ref(), Some(&profile));
    assert_eq!(loaded.roles, roles);
    assert!(loaded.role("geothermal").is_some());
    assert_eq!(loaded.relations.len(), 1);
    assert_eq!(loaded.relations[0].kind, "manifestationOf");

    // Verify map_store::copy_from preserves profiles, named roles, and role spatial index!
    let src_path =
        std::env::temp_dir().join(format!("vellum-geo-src-{}.sqlite", std::process::id()));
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
                bounds: Some(child_window),
                include_roles: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(copied_hits.items.len(), 1);
    assert_eq!(copied_hits.items[0].profile.as_ref(), Some(&profile));
    assert_eq!(copied_hits.items[0].roles, roles);
}
