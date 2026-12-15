//! An authored map starts as open ocean, takes landmasses and places by the ordinary edit
//! commands, and has its terrain conformed to its coasts and sculpted with undo (ADR 0019).
use atlas_gis::{
    authoring::NoNames, map_files::MapFiles, map_protocol::EditingCall, map_store::MapStore,
    sql::Database,
};
use atlas_host::{
    authored_maps::{edit, new_map, AuthoredCall, AuthoredProfile, AuthoredResult, NewMapRequest},
    authored_terrain::TerrainHistory,
};
use atlas_map::{LayerSource, MapRef, RealScaleKind};
use atlas_publication::{authored::Terrain, raster::RasterGrid};
use serde_json::json;
use std::{path::PathBuf, rc::Rc};

fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("atlas-authored-{name}-{}", uuid::Uuid::new_v4()))
}
fn blank() -> (MapStore, MapRef, MapFiles) {
    blank_profile(AuthoredProfile::World)
}
fn blank_profile(profile: AuthoredProfile) -> (MapStore, MapRef, MapFiles) {
    let mut store =
        MapStore::open_database(Rc::new(Database::open(temporary("maps")).unwrap())).unwrap();
    let files = MapFiles::new(temporary("assets"));
    let request = NewMapRequest {
        name: "Test world".into(),
        profile,
        width: Some(1000.0),
        height: Some(500.0),
    };
    let reference = new_map(&mut store, &files, &request).unwrap();
    (store, reference, files)
}
fn call(store: &MapStore, files: &MapFiles, history: &TerrainHistory, value: serde_json::Value) {
    let call: EditingCall = serde_json::from_value(value).unwrap();
    edit(call, store.edits(), files, &NoNames, history).unwrap();
}
fn terrain(store: &MapStore, files: &MapFiles, reference: &MapRef) -> Terrain {
    let map = store.access().open(reference).unwrap();
    let layer = map.layers.iter().find(|l| l.id == "terrain").unwrap();
    let LayerSource::Raster(source) = &layer.source else {
        panic!("terrain is a raster")
    };
    let location = store
        .access()
        .asset(reference, &source.asset_id)
        .unwrap()
        .location;
    let grid = RasterGrid {
        width: source.width,
        height: source.height,
        bounds: layer.bounds,
    };
    Terrain::decode(grid, &files.read(&location).unwrap()).unwrap()
}
fn height_at(terrain: &Terrain, x: f64, y: f64) -> f32 {
    let (col, row) = terrain.cell_at(x, y).unwrap();
    terrain.heights()[row as usize * terrain.grid.width as usize + col as usize]
}
fn island(reference: &MapRef) -> serde_json::Value {
    json!({"method":"edit","args":[reference,{"command":"create","layerId":"vector:landmasses",
        "kind":"landmass","name":"Isle",
        "geometry":{"type":"Polygon","coordinates":[[[300,150],[700,150],[700,350],[300,350],[300,150]]]},
        "attributes":{},"creatorLayer":null}]})
}

// Exercise native draft primitives on the SQLite fixtures. The actual LAN
// action lifecycle is covered through the Python host against PostGIS.
#[path = "../../atlas-generation-v2/tests/support/plans.rs"]
mod plans;
struct DraftFixture(atlas_host::geology::Workspace);
impl Default for DraftFixture {
    fn default() -> Self {
        use atlas_generation_v2::{geography::batch::Plan, processes::ProcessId};
        Self(atlas_host::geology::Workspace::new(
            atlas_host::planning::Planner {
                geology: plans::fixture,
                geography: |inputs| {
                    // These fixtures advance at most once. Test the primitive with a fixed source stream.
                    let key = ProcessId::MagicSources;
                    let operation = if inputs.through == 0 {
                        json!({"kind":"withdraw","owner":key})
                    } else {
                        json!({"kind":"run","owner":key,"origin":{"owner":key,"producer":key,
                    "instructions":inputs.instructions[&key],"inputs":[],"seed":1,"strategy":"world-source-composition",
                    "change":"Whole","cause":null,"base":null},"controls":{},"workedGround":false,
                    "loadGeology":false,"reads":ProcessId::GEOLOGY})
                    };
                    serde_json::from_value::<Plan>(json!({"operations":[operation]}))
                        .map_err(|e| e.to_string())
                },
                controls: |_, value| Ok(value),
                child: |_| Ok(Default::default()),
            },
        ))
    }
}

impl DraftFixture {
    fn execute(
        &mut self,
        action: serde_json::Value,
        store: &mut MapStore,
        files: &MapFiles,
        root: &std::path::Path,
    ) -> std::io::Result<serde_json::Value> {
        let mut run = |value| {
            self.0.execute(
                serde_json::from_value(value)?,
                store,
                files,
                std::sync::Arc::new(atlas_host::store_fs::FsByteStore::new(root)),
            )
        };
        let name = &action["publishAs"];
        let kind = action["action"].as_str().unwrap();
        if kind == "accept" {
            return run(
                json!({"action":"publish","candidate":action["candidate"],"name":action["name"]}),
            );
        }
        let pending = run(action.clone())?;
        if kind == "defaults" {
            return Ok(pending);
        }
        let candidate = &pending["candidate"];
        let mut published = action["map"].clone();
        if kind == "start" {
            run(json!({"action":"compute","candidate":candidate,"through":pending["through"]}))?;
        }
        if name.is_string() {
            published = run(json!({"action":"publish","candidate":candidate,"name":name}))?;
            if kind == "start" {
                return Ok(published);
            }
        }
        run(json!({"action":"preview","candidate":candidate,"published":published}))
    }
}

#[test]
fn the_geology_stage_adopts_the_actual_gis_coast_and_reopens_its_private_checkpoint() {
    let (mut store, source, files) = blank_profile(AuthoredProfile::Region);
    call(&store, &files, &TerrainHistory::default(), island(&source));
    let root = temporary("private-geology");
    let mut stage = DraftFixture::default();
    let mut execute = |action| {
        stage
            .execute(
                serde_json::from_value(action).unwrap(),
                &mut store,
                &files,
                &root,
            )
            .unwrap()
    };
    let mut controls = execute(json!({"action":"defaults"}));
    controls["roughness"] = json!(0.36);
    let first_map = execute(
        json!({"action":"start","adopt":source,"controls":controls,"publishAs":"Island from setup"}),
    );
    let initial = execute(json!({"action":"start","map":first_map}));
    assert_eq!(initial["controls"]["roughness"], controls["roughness"]);
    let original = adopted_island(&initial);
    let rolled = execute(
        json!({"action":"vary","candidate":initial["candidate"],"change":{"kind":"reroll","owner":"landmass-topology"}}),
    );
    assert_eq!(original, land(&rolled));
    let published =
        execute(json!({"action":"accept","candidate":rolled["candidate"],"name":"Adopted island"}));
    check_republication(&published, &first_map, source.map_id);
    let saved = temporary("saved-geology");
    let r = serde_json::from_value(published.clone()).unwrap();
    assert_eq!(store.access().open(&r).unwrap().profile, "region");
    atlas_host::geology::copy_saved(&root, &saved, &r).unwrap();
    let mut reopened = DraftFixture::default();
    let restored = reopened
        .execute(
            serde_json::from_value(json!({"action":"start","map":published,"viewer":true}))
                .unwrap(),
            &mut store,
            &files,
            &saved,
        )
        .unwrap();
    assert_eq!(land(&restored), original);
    check_restored_seafloor(&rolled, &restored);
    assert_eq!(restored["controls"]["roughness"], controls["roughness"]);
    assert!(
        restored["width"].as_u64().max(restored["height"].as_u64())
            > initial["width"].as_u64().max(initial["height"].as_u64())
    );
    assert_eq!(restored["prior"], rolled["prior"]);
    let old=reopened.execute(serde_json::from_value(json!({"action":"earlier","candidate":restored["candidate"],"checkpoint":restored["prior"][0]})).unwrap(),&mut store,&files,&saved).unwrap();
    assert_eq!(old["lineage"], initial["lineage"]);
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_dir_all(saved).unwrap();
}

fn check_restored_seafloor(before: &serde_json::Value, after: &serde_json::Value) {
    let ids = |preview: &serde_json::Value| {
        preview["features"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["kind"] == "ShelfSediment" || f["kind"] == "OceanBasalt")
            .map(|f| f["id"].as_str().unwrap().to_owned())
            .collect::<std::collections::BTreeSet<_>>()
    };
    let marine = ids(before);
    assert!(!marine.is_empty());
    assert_eq!(marine, ids(after));
}

#[test]
fn blank_map_declarations_publish_together_reopen_and_undo_as_one_edit() {
    let (mut store, source, files) = blank_profile(AuthoredProfile::World);
    let root = temporary("geographic-instructions");
    let mut workspace = DraftFixture::default();
    let mut run = |w: &mut DraftFixture, action: serde_json::Value| {
        w.execute(
            serde_json::from_value(action).unwrap(),
            &mut store,
            &files,
            &root,
        )
    };
    let map = run(
        &mut workspace,
        json!({"action":"start","adopt":source,"publishAs":"Open water"}),
    )
    .unwrap();
    let before = run(
        &mut workspace,
        json!({"action":"start","map":map,"viewer":true}),
    )
    .unwrap();
    let island = atlas_map::Id::from_name("new island");
    let range = atlas_map::Id::from_name("island range");
    let declare = json!({"kind":"declare","instructions":[
        {"id":range,"name":"High spine","outcome":"range","reach":14,"height":1600,"placement":{"kind":"inside","feature":island},"required":true},
        {"id":island,"name":"Island","outcome":"island","reach":90,"placement":{"kind":"at","point":[500,250]},"required":true}
    ]});
    let applied=run(&mut workspace,json!({"action":"vary","candidate":before["candidate"],"publishAs":"Open water","change":declare})).unwrap();
    assert_eq!(applied["instructions"].as_array().unwrap().len(), 2);
    let mut reopened = DraftFixture::default();
    let saved = run(
        &mut reopened,
        json!({"action":"start","map":applied["published"],"viewer":true}),
    )
    .unwrap();
    assert_eq!(saved["instructions"], applied["instructions"]);
    assert!(saved["features"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["id"] == range.to_string()));
    let conflict = json!({"id":atlas_map::Id::from_name("overlap"),"name":"second island","outcome":"island","reach":90,"placement":{"kind":"at","point":[500,250]},"required":true});
    let err=run(&mut reopened,json!({"action":"vary","candidate":saved["candidate"],"publishAs":"Open water","change":{"kind":"declare","instructions":[conflict]}})).unwrap_err();
    assert!(err.to_string().contains("second island"));
    let restored=run(&mut reopened,json!({"action":"earlier","candidate":saved["candidate"],"checkpoint":saved["prior"][0],"publishAs":"Open water"})).unwrap();
    assert!(restored["instructions"].as_array().unwrap().is_empty());
    assert!(restored["features"]
        .as_array()
        .unwrap()
        .iter()
        .all(|f| f["id"] != island.to_string()));
    let published: MapRef = serde_json::from_value(applied["published"].clone()).unwrap();
    let space_id = store.access().open(&published).unwrap().primary_space_id;
    let query = atlas_gis::map_store::FeatureQuery {
        space_id,
        feature_ids: Some(vec![range]),
        ..Default::default()
    };
    let rows = store.access().features(&published, &query).unwrap();
    assert_eq!(rows.items[0].name.as_deref(), Some("High spine"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_blank_map_is_open_ocean_with_every_level_layer_and_a_terrain_raster() {
    let (store, reference, files) = blank();
    let map = store.access().open(&reference).unwrap();
    assert_eq!(map.real_scale.unwrap().kind, RealScaleKind::Authored);
    let LayerSource::Raster(source) = &map
        .layers
        .iter()
        .find(|l| l.id == "terrain")
        .unwrap()
        .source
    else {
        panic!("terrain is a raster")
    };
    assert_eq!(source.bands.len(), 16);
    let land = map
        .layers
        .iter()
        .find(|l| l.id == "vector:landmasses")
        .unwrap();
    assert!(land
        .catalog
        .feature_types
        .iter()
        .any(|kind| kind.kind == "landmass"));
    assert!(map.layers.iter().any(|l| l.id == "vector:geology"));
    let ocean = terrain(&store, &files, &reference);
    assert!(ocean.heights().iter().all(|h| *h < 0.0));
}
#[test]
fn a_drawn_landmass_raises_land_and_a_peak_can_be_placed_anywhere() {
    let (store, reference, files) = blank();
    let history = TerrainHistory::default();
    call(&store, &files, &history, island(&reference));
    let drawn = terrain(&store, &files, &reference);
    assert!(height_at(&drawn, 500.0, 250.0) > 0.0);
    assert!(height_at(&drawn, 50.0, 50.0) < 0.0);
    call(
        &store,
        &files,
        &history,
        json!({"method":"edit","args":[&reference,{"command":"create","layerId":"vector:geology",
            "kind":"summit","name":"Mount Test","geometry":{"type":"Point","coordinates":[500,250]},
            "attributes":{},"creatorLayer":null}]}),
    );
}
#[test]
fn a_city_map_takes_streets_and_buildings() {
    let mut store =
        MapStore::open_database(Rc::new(Database::open(temporary("maps")).unwrap())).unwrap();
    let files = MapFiles::new(temporary("assets"));
    let request = NewMapRequest {
        name: "Test city".into(),
        profile: AuthoredProfile::City,
        width: None,
        height: None,
    };
    let reference = new_map(&mut store, &files, &request).unwrap();
    let history = TerrainHistory::default();
    call(
        &store,
        &files,
        &history,
        json!({"method":"edit","args":[&reference,{"command":"drawStreet","roadClass":"street",
            "geometry":{"type":"LineString","coordinates":[[500,500],[900,500]]},
            "name":"Mill Lane","creatorLayer":null}]}),
    );
    call(
        &store,
        &files,
        &history,
        json!({"method":"edit","args":[&reference,{"command":"placeBuilding","buildingUse":"house",
            "at":[700,520],"name":"Number One","creatorLayer":null}]}),
    );
    let map = store.access().open(&reference).unwrap();
    assert!(map.layers.iter().any(|l| l.id == "vector:plots"));
}
#[test]
fn terrain_strokes_follow_the_coast_and_undo() {
    let (store, reference, files) = blank();
    let history = TerrainHistory::default();
    call(&store, &files, &history, island(&reference));
    let stroke = json!({"method":"terrain","args":[&reference,{"type":"stroke","value":{
        "points":[[500.0,250.0]],"radius":60.0,"strength":1.0,"mode":"raise",
        "target":0.0,"stepHeight":400.0}}]});
    let before = height_at(&terrain(&store, &files, &reference), 500.0, 250.0);
    let AuthoredResult::Terrain(done) = AuthoredCall::parse_value(stroke)
        .unwrap()
        .execute(&mut store.clone(), &files, &history)
        .unwrap()
    else {
        panic!("a terrain outcome")
    };
    assert!(done.can_undo);
    let raised = height_at(&terrain(&store, &files, &reference), 500.0, 250.0);
    assert!(raised > before + 100.0);
    let undo =
        AuthoredCall::parse_value(json!({"method":"undoTerrain","args":[&reference]})).unwrap();
    undo.execute(&mut store.clone(), &files, &history).unwrap();
    assert_eq!(
        height_at(&terrain(&store, &files, &reference), 500.0, 250.0),
        before
    );
    let redo =
        AuthoredCall::parse_value(json!({"method":"redoTerrain","args":[&reference]})).unwrap();
    redo.execute(&mut store.clone(), &files, &history).unwrap();
    assert_eq!(
        height_at(&terrain(&store, &files, &reference), 500.0, 250.0),
        raised
    );
    // Raising ocean outside the coast is held below sea level.
    let sea = json!({"method":"terrain","args":[&reference,{"type":"stroke","value":{
        "points":[[100.0,100.0]],"radius":60.0,"strength":1.0,"mode":"raise",
        "target":0.0,"stepHeight":9000.0}}]});
    AuthoredCall::parse_value(sea)
        .unwrap()
        .execute(&mut store.clone(), &files, &history)
        .unwrap();
    assert!(height_at(&terrain(&store, &files, &reference), 100.0, 100.0) < 0.0);
}

fn land(v: &serde_json::Value) -> Vec<serde_json::Value> {
    v["features"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["owner"] == "landmass-topology")
        .cloned()
        .collect::<Vec<_>>()
}
fn adopted_island(initial: &serde_json::Value) -> Vec<serde_json::Value> {
    let original = land(initial);
    assert_eq!(original.len(), 1);
    assert_eq!(original[0]["pinned"], true);
    original
}
fn check_republication(
    published: &serde_json::Value,
    first_map: &serde_json::Value,
    source: atlas_map::Id,
) {
    assert_ne!(published["mapId"], json!(source));
    assert_eq!(published["mapId"], first_map["mapId"]);
    assert_ne!(published["revision"], first_map["revision"]);
}

#[test]
fn generation_pauses_after_each_stage_and_a_change_returns_later_stages_to_pending() {
    let (mut store, source, files) = blank_profile(AuthoredProfile::World);
    call(&store, &files, &TerrainHistory::default(), island(&source));
    let root = temporary("staged-generation");
    let mut workspace = DraftFixture::default();
    let mut run = |action: serde_json::Value| {
        workspace
            .execute(
                serde_json::from_value(action).unwrap(),
                &mut store,
                &files,
                &root,
            )
            .unwrap()
    };
    let run_flags = |preview: &serde_json::Value| -> Vec<bool> {
        preview["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["run"].as_bool().unwrap())
            .collect()
    };
    let map = run(json!({"action":"start","adopt":source,"publishAs":"Staged"}));
    let first = run(json!({"action":"start","map":map,"viewer":true}));
    let flags = run_flags(&first);
    assert!(flags.len() > 2 && flags[0] && flags[1..].iter().all(|r| !r));
    assert!(first["processes"].as_array().unwrap().is_empty());

    let next = run(
        json!({"action":"vary","candidate":first["candidate"],"publishAs":"Staged","change":{"kind":"advance"}}),
    );
    let flags = run_flags(&next);
    assert!(flags[1] && flags[2..].iter().all(|r| !r));
    let second = next["stages"][1]["name"].clone();
    let processes = next["processes"].as_array().unwrap();
    assert!(!processes.is_empty() && processes.iter().all(|p| p["stage"] == second));

    let rolled = run(
        json!({"action":"vary","candidate":next["candidate"],"publishAs":"Staged",
        "change":{"kind":"rerollStage","stage":first["stages"][0]["name"]}}),
    );
    assert!(run_flags(&rolled)[1..].iter().all(|r| !r));
    assert!(rolled["processes"].as_array().unwrap().is_empty());
}
