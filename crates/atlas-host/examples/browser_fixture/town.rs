//! Supplied real-scale village under the island: named streets, addressed plots and houses (ADR 0016).
use crate::{
    attach_footprints, build_hexes, default_real_scale, make_feature, records, surface_space,
    FeatureSpec, HexLayerSpec, MapSpec,
};
use atlas_map::{
    regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Id, MapFeature, MapRef,
    MapRelation, Position,
};
use atlas_publication::{HexSize, Profile};
use serde_json::json;
use std::io;

pub const VILLAGE: &str = "6d2c1e7a-3b84-4f5e-9a61-0c2b7e4d5f88";
const FRAME: Bounds = Bounds(5.0, 15.0, 95.0, 82.5);
const SETTLEMENT: &str = "Elder Cross";
const HIGH_STREET: &str = "village-high-street";

fn fronts_high_street() -> Vec<MapRelation> {
    vec![MapRelation {
        target_id: Id::from_name(HIGH_STREET),
        kind: "fronts".into(),
        target_map_id: None,
        target_name: "High Street".into(),
    }]
}

fn street(
    space_id: Id,
    id: &str,
    name: &str,
    class: &str,
    points: &[(f64, f64)],
    width: f64,
) -> MapFeature {
    make_feature(FeatureSpec {
        id,
        space_id,
        layer: "roads",
        kind: "street",
        name,
        geometry: Geometry::LineString {
            coordinates: points.iter().map(|&(x, y)| Position::xy(x, y)).collect(),
        },
        attributes: json!({
            "widths": vec![width; points.len()],
            "roadClass": class,
            "settlement": SETTLEMENT,
            "developedBy": "regional"
        }),
        relations: vec![],
        causes: vec![],
    })
}

fn house(
    space_id: Id,
    id: &str,
    x: f64,
    north: bool,
    number: u32,
    keeper: &str,
) -> [MapFeature; 2] {
    let ([plot_s, plot_n], [house_s, house_n]) = if north {
        ([48.5, 68.5], [50.5, 57.5])
    } else {
        ([21.5, 41.5], [32.5, 39.5])
    };
    let address = format!("{number} High Street");
    let yard = make_feature(FeatureSpec {
        id: &format!("{id}-yard"),
        space_id,
        layer: "plots",
        kind: "yard",
        name: &address,
        geometry: rectangle(Bounds(x - 6.0, plot_s, x + 6.0, plot_n)),
        attributes: json!({
            "address": address,
            "addressNumber": number,
            "street": "High Street",
            "settlement": SETTLEMENT,
            "developedBy": "regional",
            "nameStatus": "label"
        }),
        relations: fronts_high_street(),
        causes: vec![],
    });
    let building = make_feature(FeatureSpec {
        id,
        space_id,
        layer: "structures",
        kind: "building",
        name: keeper,
        geometry: rectangle(Bounds(x - 4.2, house_s, x + 4.2, house_n)),
        attributes: json!({
            "address": format!("{number} High Street"),
            "addressNumber": number,
            "street": "High Street",
            "settlement": SETTLEMENT,
            "developedBy": "regional",
            "use": "house",
            "buildingFunction": "residential",
            "occupants": 5,
            "storeys": 1,
            "household": keeper,
            "rotation": 0
        }),
        relations: fronts_high_street(),
        causes: vec![],
    });
    [yard, building]
}

pub fn village_spec(
    surface_id: Id,
    reference: MapRef,
    parent: MapRef,
    spatial: &dyn SpatialKernel,
) -> io::Result<MapSpec> {
    let mut features = vec![
        make_feature(FeatureSpec {
            id: "village-elder-cross",
            space_id: surface_id,
            layer: "settlements",
            kind: "settlement",
            name: SETTLEMENT,
            geometry: Geometry::Point {
                coordinates: Position::xy(20.0, 45.0),
            },
            attributes: json!({"settlementPopulation": 300, "namingCulture": "marches"}),
            relations: vec![],
            causes: vec![],
        }),
        street(
            surface_id,
            HIGH_STREET,
            "High Street",
            "mainStreet",
            &[(20.0, 45.0), (50.0, 45.0), (90.0, 45.0)],
            6.0,
        ),
        street(
            surface_id,
            "village-mill-lane",
            "Mill Lane",
            "lane",
            &[(20.0, 45.0), (20.0, 78.0)],
            3.5,
        ),
        make_feature(FeatureSpec {
            id: "village-inn-site",
            space_id: surface_id,
            layer: "plots",
            kind: "yard",
            name: "Inn site",
            geometry: rectangle(Bounds(39.0, 21.5, 51.0, 41.5)),
            attributes: json!({"settlement": SETTLEMENT}),
            relations: vec![],
            causes: vec![],
        }),
    ];
    for (id, x, north, number, keeper) in [
        ("village-house-1", 30.0, true, 1, "Brook Household"),
        ("village-house-3", 45.0, true, 3, "Ashby Household"),
        ("village-house-2", 30.0, false, 2, "Wren Household"),
        ("village-house-4", 60.0, false, 4, "Hale Household"),
    ] {
        features.extend(house(surface_id, id, x, north, number, keeper));
    }
    attach_footprints(&mut features, spatial)?;
    let hexes = build_hexes(
        HexLayerSpec {
            owner: reference.map_id,
            space_id: surface_id,
            layer: "hexes",
            bounds: FRAME,
            size: HexSize::ThreeMetres,
        },
        &features,
        spatial,
    )?;
    features.extend(hexes);

    Ok(MapSpec {
        reference,
        parent: Some(parent),
        name: "Supplied village".into(),
        profile: Profile::Local,
        bounds: FRAME,
        spaces: vec![surface_space(surface_id, Bounds(0.0, 0.0, 100.0, 100.0))],
        real_scale: Some(default_real_scale(FRAME, HexSize::ThreeMetres)),
        features,
        samples: vec![],
        history: records::history(),
        entities: records::entities(),
        terrain: None,
        rasters: vec![],
        illustration: None,
    })
}
