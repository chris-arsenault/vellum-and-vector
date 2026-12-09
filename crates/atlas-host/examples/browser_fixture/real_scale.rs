//! Supplied real-scale glen under the island, with an inn and an underground cave passage (ADR 0016).
use crate::{
    attach_footprints, build_hexes, default_real_scale, make_feature, records, sample_grid,
    scalar_band, surface_space, underground_space, FeatureSpec, HexLayerSpec, MapSpec, RasterSpec,
};
use atlas_map::{
    regions::rectangle, spatial::SpatialKernel, Bounds, Category, Geometry, Id, MapRef,
    MapRelation, Position,
};
use atlas_publication::{raster::RasterGrid, HexSize, Profile};
use serde_json::json;
use std::io;

pub const CHILD: &str = "4b0f6b52-6c1e-4f0b-9d5e-1f7f2f9b3a10";
pub const FRAME: Bounds = Bounds(40.0, 40.0, 70.0, 62.5);

fn turned(cx: f64, cy: f64, w: f64, h: f64, degrees: f64) -> Geometry {
    let (s, c) = degrees.to_radians().sin_cos();
    let ring = [(-w, -h), (w, -h), (w, h), (-w, h), (-w, -h)]
        .into_iter()
        .map(|(x, y)| Position::xy(cx + (x * c - y * s) / 2.0, cy + (x * s + y * c) / 2.0))
        .collect();
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}

fn line(points: &[(f64, f64)]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().map(|&(x, y)| Position::xy(x, y)).collect(),
    }
}

pub fn glen_spec(
    surface_id: Id,
    reference: MapRef,
    parent: MapRef,
    spatial: &dyn SpatialKernel,
) -> io::Result<MapSpec> {
    let cave_space = Id::v5(surface_id, b"underground");
    let mut features = vec![
        make_feature(FeatureSpec {
            id: "glen-stream",
            space_id: surface_id,
            layer: "rivers",
            kind: "stream",
            name: "Glen burn",
            geometry: line(&[(40.0, 50.0), (50.0, 51.0), (58.0, 50.0), (70.0, 49.0)]),
            attributes: json!({"widths": [0.8, 1.2, 4.0, 1.0]}),
            relations: vec![],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-trail",
            space_id: surface_id,
            layer: "roads",
            kind: "trail",
            name: "Drovers' trail",
            geometry: line(&[(55.0, 40.0), (55.5, 47.0), (56.0, 56.0), (57.0, 62.5)]),
            attributes: json!({"widths": [1.6, 1.6, 0.6, 1.6], "roadClass": "trail"}),
            relations: vec![],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-house",
            space_id: surface_id,
            layer: "structures",
            kind: "building",
            name: "Shepherd's cottage",
            geometry: turned(63.0, 56.0, 6.0, 4.0, 30.0),
            attributes: json!({"rotation": 30, "use": "house", "buildingFunction": "residential"}),
            relations: vec![],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-field",
            space_id: surface_id,
            layer: "plots",
            kind: "field",
            name: "Barley strip",
            geometry: rectangle(Bounds(42.0, 53.0, 50.0, 60.0)),
            attributes: json!({}),
            relations: vec![],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-tree",
            space_id: surface_id,
            layer: "objects",
            kind: "tree",
            name: "Old rowan",
            geometry: turned(47.0, 44.0, 2.0, 2.0, 0.0),
            attributes: json!({"rotation": 0}),
            relations: vec![],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-bridge",
            space_id: surface_id,
            layer: "structures",
            kind: "bridge",
            name: "Plank bridge",
            geometry: turned(55.68, 50.29, 1.8, 3.0, -3.2),
            attributes: json!({"rotation": -3.2}),
            relations: vec![
                MapRelation {
                    target_id: Id::from_name("glen-stream"),
                    kind: "spans".into(),
                    target_map_id: None,
                    target_name: "Glen burn".into(),
                },
                MapRelation {
                    target_id: Id::from_name("glen-trail"),
                    kind: "carries".into(),
                    target_map_id: None,
                    target_name: "Drovers' trail".into(),
                },
            ],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-inn",
            space_id: surface_id,
            layer: "structures",
            kind: "building",
            name: "The Rowan Inn",
            geometry: rectangle(Bounds(64.0, 42.0, 69.0, 47.0)),
            attributes: json!({
                "use": "inn",
                "buildingFunction": "economic",
                "storeys": 2,
                "occupants": 6,
                "business": "Ailsa Rowan",
                "address": "1 Drovers' Trail",
                "addressNumber": 1,
                "street": "Drovers' trail",
                "ward": "Glenfoot",
                "settlement": "Glenhead",
                "rotation": 0
            }),
            relations: vec![MapRelation {
                target_id: Id::from_name("glen-trail"),
                kind: "fronts".into(),
                target_map_id: None,
                target_name: "Drovers' trail".into(),
            }],
            causes: vec![],
        }),
        make_feature(FeatureSpec {
            id: "glen-passage",
            space_id: cave_space,
            layer: "caves",
            kind: "dissolvedPassage",
            name: "Rowan passage",
            geometry: line(&[(58.0, 45.0), (66.0, 44.5), (69.5, 43.0)]),
            attributes: json!({"widths": [1.2, 1.8, 1.2]}),
            relations: vec![],
            causes: vec![],
        }),
    ];
    for (i, (x, y, angle)) in [(60.0, 45.0, 20.0), (61.5, 46.2, 75.0), (62.4, 44.6, 140.0)]
        .into_iter()
        .enumerate()
    {
        features.push(make_feature(FeatureSpec {
            id: &format!("glen-log-{i}"),
            space_id: surface_id,
            layer: "objects",
            kind: "log",
            name: "Fallen log",
            geometry: turned(x, y, 2.4, 0.5, angle),
            attributes: json!({"rotation": angle}),
            relations: vec![],
            causes: vec![],
        }));
    }
    attach_footprints(&mut features, spatial)?;
    let surface_hexes = build_hexes(
        HexLayerSpec {
            owner: reference.map_id,
            space_id: surface_id,
            layer: "hexes",
            bounds: FRAME,
            size: HexSize::OneAndHalfMetres,
        },
        &features,
        spatial,
    )?;
    let cave_hexes = build_hexes(
        HexLayerSpec {
            owner: cave_space,
            space_id: cave_space,
            layer: "caveHexes",
            bounds: FRAME,
            size: HexSize::OneAndHalfMetres,
        },
        &features,
        spatial,
    )?;
    features.extend(surface_hexes);
    features.extend(cave_hexes);

    let tgrid = RasterGrid {
        width: 64,
        height: 48,
        bounds: FRAME,
    };
    let heights: Vec<f32> = (0..64 * 48)
        .map(|i| 300.0 + (i / 64) as f32 * 0.2)
        .collect();
    let grid = RasterGrid {
        width: 12,
        height: 10,
        bounds: FRAME,
    };
    let cell_xy = |i: usize| {
        let (col, row) = (i % 12, i / 12);
        let x = FRAME.0 + (col as f64 + 0.5) / 12.0 * (FRAME.2 - FRAME.0);
        let y = FRAME.3 - (row as f64 + 0.5) / 10.0 * (FRAME.3 - FRAME.1);
        (x, y)
    };
    let rock_depth: Vec<Option<f64>> = vec![Some(20.0 * 1024.0); 120];
    let rock_kind: Vec<Option<f64>> = (0..120)
        .map(|i| Some(if cell_xy(i).0 < 55.0 { 3.0 } else { 10.0 }))
        .collect();
    let aurora: Vec<Option<f64>> = (0..120)
        .map(|i| {
            let (x, y) = cell_xy(i);
            Some(if x >= 60.0 && y <= 49.0 { 0.6 } else { 0.0 })
        })
        .collect();
    let fire: Vec<Option<f64>> = (0..120)
        .map(|i| {
            let (x, y) = cell_xy(i);
            Some(
                if (52.0..=58.0).contains(&x) && (51.0..=56.0).contains(&y) {
                    0.5
                } else {
                    0.0
                },
            )
        })
        .collect();

    Ok(MapSpec {
        reference,
        parent: Some(parent),
        name: "Supplied glen".into(),
        profile: Profile::Local,
        bounds: FRAME,
        spaces: vec![
            surface_space(surface_id, Bounds(0.0, 0.0, 100.0, 100.0)),
            underground_space(cave_space, surface_id, FRAME),
        ],
        real_scale: Some(default_real_scale(FRAME, HexSize::OneAndHalfMetres)),
        features,
        samples: sample_grid(surface_id, FRAME, 6, 5, "Limestone", "20 m"),
        history: records::history(),
        entities: records::entities(),
        terrain: Some((tgrid, heights)),
        rasters: vec![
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
                    Some((20480.0, 20480.0)),
                ),
                values: rock_depth,
            },
            RasterSpec {
                id: "raster:RockLayerKind0".into(),
                name: "Rock · layer 1 (top) · kind".into(),
                group: vec!["Rock and ground".into(), "Rock".into()],
                grid,
                band: {
                    let mut band = scalar_band(
                        "Rock · layer 1 (top) · kind",
                        "category",
                        "Classes",
                        1.0,
                        Some((3.0, 10.0)),
                    );
                    band.categories = vec![
                        Category {
                            value: 3,
                            label: "Limestone".into(),
                            color: None,
                            surface: None,
                            present: true,
                            soluble: Some(true),
                        },
                        Category {
                            value: 10,
                            label: "Granite".into(),
                            color: None,
                            surface: None,
                            present: true,
                            soluble: Some(false),
                        },
                    ];
                    band
                },
                values: rock_kind,
            },
            RasterSpec {
                id: "raster:magic:aurora:coverage".into(),
                name: "Aurora · Coverage".into(),
                group: vec!["Magical influences".into()],
                grid,
                band: scalar_band("Aurora · Coverage", "ratio", "%", 100.0, Some((0.0, 0.6))),
                values: aurora,
            },
            RasterSpec {
                id: "raster:magic:fire:coverage:vein".into(),
                name: "Fire · Coverage · vein".into(),
                group: vec!["Magical influences".into()],
                grid,
                band: scalar_band(
                    "Fire · Coverage · vein",
                    "ratio",
                    "%",
                    100.0,
                    Some((0.0, 0.5)),
                ),
                values: fire,
            },
        ],
        illustration: None,
    })
}
