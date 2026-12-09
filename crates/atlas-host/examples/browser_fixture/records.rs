use crate::{
    make_feature, sample_grid, scalar_band, surface_space, FeatureSpec, MapSpec, RasterSpec,
};
use atlas_map::{
    regions::rectangle, Bounds, Category, Geometry, HistoryEntry, Id, MapEntity, MapRef,
};
use atlas_publication::{raster::RasterGrid, Profile};
use serde_json::json;
use std::collections::BTreeMap;

pub fn entities() -> Vec<MapEntity> {
    [
        (Id::from_name("river"), "River speech"),
        (Id::from_name("coast"), "Coast speech"),
    ]
    .into_iter()
    .map(|(id, name)| MapEntity {
        id,
        name: name.into(),
        kind: "language".into(),
        people: None,
        places: None,
    })
    .collect()
}

pub fn history() -> Vec<HistoryEntry> {
    let mut entries: Vec<HistoryEntry> = [70.0, 75.0]
        .iter()
        .enumerate()
        .map(|(i, west)| {
            let mut attrs = BTreeMap::new();
            attrs.insert(
                "ancestry".into(),
                json!([{"id": format!("Epoch {}", i + 1), "duration": 100, "parentEpoch": null, "variables": {}}]),
            );
            attrs.insert(
                "cause".into(),
                json!({
                    "kind": "geography",
                    "process": "atlas.magic-history",
                    "featureKind": "veil:wild",
                    "observations": [{
                        "id": Id::from_name("wild"),
                        "name": "Wandering ground",
                        "geometry": rectangle(Bounds(*west, 5.0, *west + 15.0, 15.0)),
                    }],
                }),
            );
            HistoryEntry {
                id: Id::from_name(&format!("history-wild-{i}")),
                title: "atlas.magic-history".into(),
                description: "geography".into(),
                epoch: None,
                feature_ids: vec![Id::from_name("wild")],
                attributes: attrs,
            }
        })
        .collect();
    let mut island_attrs = BTreeMap::new();
    island_attrs.insert("ancestry".into(), json!([]));
    island_attrs.insert(
        "cause".into(),
        json!({
            "kind": "geography",
            "process": "Island formed",
            "featureKind": "island",
            "observations": [{
                "id": Id::from_name("island"),
                "name": "Basalt island",
                "geometry": rectangle(Bounds(25.0, 25.0, 75.0, 75.0)),
            }],
        }),
    );
    entries.push(HistoryEntry {
        id: Id::from_name("history-island"),
        title: "Island formed".into(),
        description: "geography".into(),
        epoch: None,
        feature_ids: vec![Id::from_name("island")],
        attributes: island_attrs,
    });
    entries
}

fn island_rasters(bounds: Bounds) -> (RasterGrid, Vec<f32>, Vec<RasterSpec>) {
    let tgrid = RasterGrid {
        width: 64,
        height: 64,
        bounds,
    };
    let mut heights = Vec::with_capacity(64 * 64);
    for row in 0..64 {
        for col in 0..64 {
            let x = bounds.0 + (col as f64 + 0.5) / 64.0 * (bounds.2 - bounds.0);
            let y = bounds.3 - (row as f64 + 0.5) / 64.0 * (bounds.3 - bounds.1);
            let h = if x < 20.0 {
                -50.0
            } else {
                100.0 + (x / 20.0) * 250.0 + (y / 20.0) * 125.0
            };
            heights.push(h as f32);
        }
    }
    let grid = RasterGrid {
        width: 8,
        height: 8,
        bounds,
    };
    let temp: Vec<Option<f64>> = (0..64).map(|i| Some((i % 8) as f64 * 5.0 - 20.0)).collect();
    let biome: Vec<Option<f64>> = (0..64)
        .map(|i| Some(if i % 8 < 3 { 3.0 } else { 4.0 }))
        .collect();
    let tree: Vec<Option<f64>> = vec![Some(0.8); 64];
    let rock_depth: Vec<Option<f64>> = vec![Some(12.0 * 1024.0); 64];
    let rock_kind: Vec<Option<f64>> = vec![Some(11.0); 64];
    let surface: Vec<Option<f64>> = vec![Some(32.0); 64];
    let biome_band = {
        let mut band = scalar_band("Biomes", "category", "Classes", 1.0, Some((3.0, 4.0)));
        band.categories = vec![
            Category {
                value: 3,
                label: "Tundra".into(),
                color: Some("#8f9e85".into()),
                surface: None,
                present: true,
                soluble: None,
            },
            Category {
                value: 4,
                label: "Boreal forest".into(),
                color: Some("#3d6647".into()),
                surface: None,
                present: true,
                soluble: None,
            },
        ];
        band
    };
    let rock_kind_band = {
        let mut band = scalar_band(
            "Rock · layer 1 (top) · kind",
            "category",
            "Classes",
            1.0,
            Some((11.0, 11.0)),
        );
        band.categories = vec![Category {
            value: 11,
            label: "Basalt".into(),
            color: Some("#4a4a52".into()),
            surface: None,
            present: true,
            soluble: Some(false),
        }];
        band
    };
    let surface_band = |name: &str| {
        let mut band = scalar_band(name, "category", "Classes", 1.0, Some((31.0, 32.0)));
        band.categories = vec![
            Category {
                value: 31,
                label: "Forest".into(),
                color: Some("#4f7348".into()),
                surface: None,
                present: true,
                soluble: None,
            },
            Category {
                value: 32,
                label: "Boreal forest".into(),
                color: Some("#3d6647".into()),
                surface: None,
                present: true,
                soluble: None,
            },
        ];
        band
    };
    let rasters = vec![
        RasterSpec {
            id: "raster:BiomeCodes".into(),
            name: "Biomes".into(),
            group: vec!["Biomes and life".into()],
            grid,
            band: biome_band,
            values: biome,
        },
        RasterSpec {
            id: "raster:TreeCover".into(),
            name: "Tree cover".into(),
            group: vec!["Biomes and life".into()],
            grid,
            band: scalar_band("Tree cover", "ratio", "%", 100.0, Some((0.8, 0.8))),
            values: tree,
        },
        RasterSpec {
            id: "raster:RockLayerDepth0".into(),
            name: "Rock · layer 1 (top) · thickness".into(),
            group: vec!["Rock and ground".into(), "Rock".into()],
            grid,
            band: scalar_band(
                "Rock · layer 1 (top) · thickness",
                "native-length",
                "m",
                1.0 / 1024.0,
                Some((12288.0, 12288.0)),
            ),
            values: rock_depth,
        },
        RasterSpec {
            id: "raster:RockLayerKind0".into(),
            name: "Rock · layer 1 (top) · kind".into(),
            group: vec!["Rock and ground".into(), "Rock".into()],
            grid,
            band: rock_kind_band,
            values: rock_kind,
        },
        RasterSpec {
            id: "raster:Temperature".into(),
            name: "Temperature".into(),
            group: vec!["Climate".into()],
            grid,
            band: scalar_band(
                "Temperature",
                "celsius",
                "celsius",
                1.0,
                Some((-20.0, 20.0)),
            ),
            values: temp,
        },
        RasterSpec {
            id: "raster:finalSurface".into(),
            name: "Land cover".into(),
            group: vec!["Terrain".into()],
            grid,
            band: surface_band("Land cover"),
            values: surface.clone(),
        },
        RasterSpec {
            id: "raster:naturalSurface".into(),
            name: "Natural land cover".into(),
            group: vec!["Terrain".into()],
            grid,
            band: surface_band("Natural land cover"),
            values: surface,
        },
    ];
    (tgrid, heights, rasters)
}

pub fn island_spec(space_id: Id, reference: MapRef) -> MapSpec {
    let bounds = Bounds(0.0, 0.0, 100.0, 100.0);
    let (river, coast) = (Id::from_name("river"), Id::from_name("coast"));
    let island = make_feature(FeatureSpec {
        id: "island",
        space_id,
        layer: "geology",
        kind: "island",
        name: "Basalt island",
        geometry: rectangle(Bounds(25.0, 25.0, 75.0, 75.0)),
        attributes: json!({}),
        relations: vec![],
        causes: vec!["Lava built the island".into()],
    });
    let town = make_feature(FeatureSpec {
        id: "town",
        space_id,
        layer: "settlements",
        kind: "settlement",
        name: "River town",
        geometry: Geometry::Point {
            coordinates: atlas_map::Position::xy(85.0, 85.0),
        },
        attributes: json!({
            "population": 200,
            "communityPopulation": 1000,
            "ruralPopulation": 800,
            "history": [
                {"era": "First era", "townsfolk": 100, "people": 500},
                {"era": "Second era", "townsfolk": 200, "people": 1000}
            ],
            "groups": [{
                "people": Id::from_name("residents"),
                "culture": null,
                "languages": [river, coast],
                "namingLanguage": river,
                "languageShares": {
                    river.to_string(): {"knowledge": 1, "use": 0.75},
                    coast.to_string(): {"knowledge": 0.4, "use": 0.25}
                },
                "religions": [],
                "practices": [],
                "count": 1000
            }]
        }),
        relations: vec![],
        causes: vec!["People gathered beside the river".into()],
    });
    let neighbour = make_feature(FeatureSpec {
        id: "neighbour",
        space_id,
        layer: "settlements",
        kind: "settlement",
        name: "Coastal town",
        geometry: Geometry::Point {
            coordinates: atlas_map::Position::xy(95.0, 85.0),
        },
        attributes: json!({"population": 50}),
        relations: vec![],
        causes: vec!["People gathered beside the river".into()],
    });
    let road = make_feature(FeatureSpec {
        id: "road",
        space_id,
        layer: "roads",
        kind: "road",
        name: "Coastal road",
        geometry: Geometry::LineString {
            coordinates: vec![
                atlas_map::Position::xy(85.0, 85.0),
                atlas_map::Position::xy(95.0, 85.0),
            ],
        },
        attributes: json!({
            "fromPlace": Id::from_name("town"),
            "toPlace": Id::from_name("neighbour"),
            "travellers": 120,
            "roadClass": "road"
        }),
        relations: vec![],
        causes: vec![],
    });
    let wild = make_feature(FeatureSpec {
        id: "wild",
        space_id,
        layer: "magic",
        kind: "veil:wild",
        name: "Wandering ground",
        geometry: rectangle(Bounds(80.0, 5.0, 95.0, 15.0)),
        attributes: json!({}),
        relations: vec![],
        causes: vec![],
    });
    let (tgrid, heights, rasters) = island_rasters(bounds);
    MapSpec {
        reference,
        parent: None,
        name: "Published island".into(),
        profile: Profile::World,
        bounds,
        spaces: vec![surface_space(space_id, bounds)],
        real_scale: None,
        features: vec![island, town, neighbour, road, wild],
        samples: sample_grid(space_id, bounds, 5, 5, "Basalt", "12 m"),
        history: history(),
        entities: entities(),
        terrain: Some((tgrid, heights)),
        rasters,
        illustration: Some(json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "geometry": rectangle(Bounds(0.0, 0.0, 20.0, 100.0)),
                "properties": { "featureId": null, "kind": "ocean" }
            }]
        })),
    }
}

pub fn coastal_spec(space_id: Id, reference: MapRef, parent: MapRef) -> MapSpec {
    let bounds = Bounds(30.0, 30.0, 70.0, 70.0);
    let island = make_feature(FeatureSpec {
        id: "island",
        space_id,
        layer: "geology",
        kind: "island",
        name: "Basalt island",
        geometry: rectangle(Bounds(30.0, 30.0, 70.0, 70.0)),
        attributes: json!({}),
        relations: vec![],
        causes: vec!["Lava built the island".into()],
    });
    let (tgrid, heights, rasters) = island_rasters(bounds);
    MapSpec {
        reference,
        parent: Some(parent),
        name: "Coastal reach".into(),
        profile: Profile::Region,
        bounds,
        spaces: vec![surface_space(space_id, bounds)],
        real_scale: None,
        features: vec![island],
        samples: sample_grid(space_id, bounds, 3, 3, "Basalt", "12 m"),
        history: history(),
        entities: entities(),
        terrain: Some((tgrid, heights)),
        rasters,
        illustration: None,
    }
}
