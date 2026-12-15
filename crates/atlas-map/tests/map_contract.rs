use atlas_map::{Id, MapDescriptor, MapErrorCode, MapRef};
use serde_json::{json, Value};

/// A fixture's identity from its name.
fn id(name: &str) -> Id {
    Id::from_name(name)
}
fn supplied_map() -> Value {
    json!({
        "reference": {"mapId":id("islands"), "revision":id("published-1")},
        "worldId":id("world"), "name":"Islands", "parent":null, "state":"complete",
        "primarySpaceId":id("surface"),
        "profile":"world",
        "regionScale":{"level":0,"nextArea":2500,"subdivision":7,"minimumWidth":0.001,"enabled":true},
        "footprint":{"type":"Polygon","coordinates":[[[-30,40],[70,40],[70,140],[-30,140],[-30,40]]]},
        "bounds":[-30,40,70,140],
        "spaces":[{"id":id("surface"), "parentSpaceId":null, "bounds":[-30,40,70,140], "metresPerUnit":1, "precision":0.000001, "periodicWidth":null,
            "frame":{"origin":[0,0,0],"rotation":0,"floor":null}}],
        "layers":[{"id":"terrain", "spaceId":id("surface"), "name":"Terrain", "bounds":[-30,40,70,140], "attribution":[],
            "catalog":{"path":["Terrain"],"common":true,"featureTypes":[],"defaultStyle":null,"presets":[],"properties":{},"examples":[],"geometries":[]},
            "source":{"kind":"raster", "data":{"assetId":"map-terrain", "mediaType":"image/tiff",
                "width":2,"height":2,"cellSpan":50,"overviews":[],"bandIndices":[1],
                "bands":[{"id":"height", "name":"Height", "unit":"metre", "display":{"unit":"m","factor":1}, "nodata":null, "categories":[], "range":[-5,30]}]}}}]
    })
}

#[test]
fn published_descriptor_validates_without_any_generation_manifest() {
    let map = serde_json::from_value::<MapDescriptor>(supplied_map()).unwrap();
    map.validate().unwrap();
    map.require_complete().unwrap();
}

#[test]
fn current_map_contract_rejects_generation_escape_hatches() {
    let mut value = supplied_map();
    value["generationResource"] = json!("private-field");
    assert!(serde_json::from_value::<MapDescriptor>(value).is_err());
}

#[test]
fn invalid_rasters_and_duplicate_layers_fail_before_presentation() {
    let mut map = serde_json::from_value::<MapDescriptor>(supplied_map()).unwrap();
    map.layers.push(map.layers[0].clone());
    assert_eq!(map.validate().unwrap_err().code, MapErrorCode::InvalidMap);
    let mut value = supplied_map();
    value["layers"][0]["source"]["data"]["width"] = json!(0);
    let map = serde_json::from_value::<MapDescriptor>(value).unwrap();
    assert_eq!(map.validate().unwrap_err().code, MapErrorCode::InvalidMap);
}

#[test]
fn incomplete_publication_cannot_be_saved_as_a_finished_map() {
    let mut value = supplied_map();
    value["state"] = json!("incomplete");
    let map: MapDescriptor = serde_json::from_value(value).unwrap();
    assert_eq!(
        map.require_complete().unwrap_err().code,
        MapErrorCode::IncompleteMap
    );
}

#[test]
fn selections_do_not_silently_resolve_a_different_parent_revision() {
    let captured = MapRef {
        map_id: id("islands"),
        revision: id("published-1"),
    };
    let changed = MapRef {
        revision: id("published-2"),
        ..captured.clone()
    };
    assert_eq!(
        captured.require_revision(&changed).unwrap_err().code,
        MapErrorCode::RevisionConflict
    );
}

#[test]
fn malformed_input_is_rejected() {
    assert!(serde_json::from_str::<MapDescriptor>("not json").is_err());
}
