#![cfg(feature = "integration-tests")]
//! PostGIS publication, row storage, queries, saves and the reader permission boundary.
mod upgrade;

use atlas_gis::{
    map_store::{FeatureQuery, SaveRequest},
    postgres_maps::PostgresMaps,
};
use atlas_map::{Id, MapDescriptor, MapRef, PublicationBatch, Publisher};
use serde_json::{json, Value};
use std::io;
use testcontainers::{
    core::{IntoContainerPort, WaitFor},
    runners::SyncRunner,
    GenericImage, ImageExt,
};

/// A fixture's identity from its name.
fn id(name: &str) -> Id {
    Id::from_name(name)
}
fn map(revision: &str) -> MapDescriptor {
    serde_json::from_value(json!({
        "reference":{"mapId":id("island"),"revision":id(revision)},"worldId":id("world"),"name":"Island","parent":null,"state":"incomplete",
        "profile":"world","primarySpaceId":id("surface"),"footprint":shape(),"bounds":[0,0,10,10],
        "regionScale":{"level":0,"nextArea":25,"subdivision":7,"minimumWidth":0.01,"enabled":true},
        "spaces":[{"id":id("surface"),"parentSpaceId":null,"bounds":[0,0,10,10],"metresPerUnit":1,"precision":0.000001,"periodicWidth":null,"frame":{"origin":[0,0,0],"rotation":0,"floor":null}}],
        "layers":[{"id":"places","name":"Places","spaceId":id("surface"),"bounds":[0,0,10,10],"attribution":[],
            "catalog":{"path":["Places"],"common":true,"featureTypes":[{"id":"place","kind":"place","label":"Places","path":["Places"],"magicDepiction":null,"count":0,"geometries":[],"footprints":false}],"defaultStyle":null,"presets":[],"properties":{},"examples":[],"geometries":[]},
            "source":{"kind":"vector","data":{"assetId":"places","mediaType":"application/geo+json"}}}]
    })).unwrap()
}
fn shape() -> Value {
    json!({"type":"Polygon","coordinates":[[[0,0],[10,0],[10,10],[0,10],[0,0]]]})
}
fn feature(name: &str, geometry: Value) -> Value {
    json!({"id":id(name),"name":name,"spaceId":id("surface"),"layerId":"places","typeId":"place","kind":"place","entityId":null,"geometry":geometry,"footprint":null,"attributes":{},"relations":[],"causes":[],"catalog":{"values":{"name":name},"origin":"Generated geography","mapOnly":false}})
}
fn assets() -> PublicationBatch {
    serde_json::from_value(json!({"assets":[{"id":"places","location":"places.geojson","mediaType":"application/geo+json","byteLength":100,"illustration":false}]})).unwrap()
}
fn complete(
    store: &mut PostgresMaps,
    revision: &str,
    expected: Option<&MapRef>,
) -> io::Result<MapRef> {
    let map = map(revision);
    store.begin(&map, expected, expected.is_none())?;
    store.append(&map.reference, assets())?;
    store.finish(&map.reference)?;
    Ok(map.reference)
}
#[test]
fn postgis_publication_queries_saves_and_reader_boundary() -> Result<(), Box<dyn std::error::Error>>
{
    let container = GenericImage::new("postgis/postgis", "16-3.5")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_HOST_AUTH_METHOD", "trust")
        .start()?;
    let url = format!(
        "host={} port={} user=postgres dbname=postgres",
        container.get_host()?,
        container.get_host_port_ipv4(5432)?
    );
    let mut admin = postgres::Client::connect(&url, postgres::NoTls)?;
    upgrade::check(&mut admin, &url)?;
    let mut store = PostgresMaps::connect(&url)?;
    store.initialize()?;
    let original = complete(&mut store, "original", None)?;
    assert_eq!(store.list_saved(None)?.items[0].reference, original);
    assert_eq!(store.find_saved(id("island"))?.unwrap().summary.version, 0);
    rows(&mut admin, &original)?;
    replacement(&mut store, &original)?;
    scoped_queries(&mut store)?;
    sample_batches(&mut store)?;
    saves(&store)?;
    automatic_child(&mut store)?;
    interrupted(&mut store)?;
    admin.batch_execute("CREATE ROLE atlas_reader LOGIN")?;
    store.grant_reader("atlas_reader")?;
    let reader_url = url.replace("user=postgres", "user=atlas_reader");
    let reader = PostgresMaps::connect(&reader_url)?;
    assert!(reader.find_head(id("island"))?.is_some());
    assert!(reader
        .map_index()?
        .iter()
        .any(|map| map.head && map.complete));
    let mut restricted = postgres::Client::connect(&reader_url, postgres::NoTls)?;
    assert!(restricted.execute("DELETE FROM map.heads", &[]).is_err());
    let child = store.find_head(id("child"))?.unwrap();
    store.delete_map(id("island"))?;
    store.open(&child)?.require_complete()?;
    assert!(store.inventory()?.iter().any(|m| !m.complete));
    assert!(store
        .inventory()?
        .iter()
        .all(|m| m.reference.map_id != id("island")));
    store.delete_map(child.map_id)?;
    assert!(store.open(&child).is_err());
    Ok(())
}
/// A published map is rows: its layer and feature type are queryable without a document.
fn rows(admin: &mut postgres::Client, r: &MapRef) -> Result<(), Box<dyn std::error::Error>> {
    let uuid = |value: Id| uuid::Uuid::from_bytes(value.to_bytes());
    let layer = admin.query_one(
        "SELECT l.name,t.label FROM map.layers l JOIN map.feature_types t USING(map_id,revision)
         WHERE l.map_id=$1 AND l.revision=$2 AND t.layer=l.ordinal",
        &[&uuid(r.map_id), &uuid(r.revision)],
    )?;
    assert_eq!(layer.get::<_, String>(0), "Places");
    assert_eq!(layer.get::<_, String>(1), "Places");
    Ok(())
}
fn replacement(store: &mut PostgresMaps, original: &MapRef) -> io::Result<()> {
    let left = map("left");
    let right = map("right");
    store.begin(&left, Some(original), false)?;
    store.begin(&right, Some(original), false)?;
    store.append(&left.reference, assets())?;
    store.append(&right.reference, assets())?;
    assert_eq!(store.find_head(id("island"))?.as_ref(), Some(original));
    store.finish(&left.reference)?;
    // A new revision keeps its map's creation time and covers the footprint's 100 m².
    let rows = store.map_index()?;
    let row = |r: &MapRef| rows.iter().find(|m| m.reference == *r).unwrap();
    assert!(row(original).created.is_some());
    assert_eq!(row(&left.reference).created, row(original).created);
    assert!(row(&left.reference).updated >= row(original).updated);
    assert!((row(&left.reference).area_km2.unwrap() - 1.0e-4).abs() < 1.0e-9);
    assert!(store.finish(&right.reference).is_err());
    store.discard(&right.reference)?;
    assert!(store.open(original)?.require_complete().is_ok());
    assert!(store.append(original, assets()).is_err());
    Ok(())
}
fn scoped_queries(store: &mut PostgresMaps) -> io::Result<()> {
    let map = map("spatial");
    let previous = store.find_head(id("island"))?.unwrap();
    store.begin(&map, Some(&previous), false)?;
    let mut hollow = shape();
    hollow["coordinates"].as_array_mut().unwrap().push(json!([
        [4, 4],
        [4, 6],
        [6, 6],
        [6, 4],
        [4, 4]
    ]));
    let mut features: Vec<_> = (0..257)
        .map(|i| feature(&format!("{i:03}"), hollow.clone()))
        .collect();
    let mut elevated = shape();
    for point in elevated["coordinates"][0].as_array_mut().unwrap() {
        point.as_array_mut().unwrap().push(json!(12));
    }
    features.push(feature("last", elevated));
    store.append(&map.reference, serde_json::from_value(json!({"features":features,
        "entities":[{"id":id("realm"),"name":"Coastal union","kind":"polity","people":1200,"places":3}],
        "history":[{"id":id("uplift"),"title":"Uplift","description":"Raised ground","epoch":2,"featureIds":[id("last")],"attributes":{}}],
        "columns":[{"key":"name","label":"Name","numeric":false}]
    }))?)?;
    // The registry's columns are the map's column rows for the values its features hold.
    let registry = store.access().registry(
        &map.reference,
        &atlas_gis::map_store::RegistryRequest {
            scope: atlas_gis::map_store::Scope::Map,
            bounds: None,
            query: Default::default(),
            sort: atlas_gis::map_store::Sort {
                key: "name".into(),
                descending: false,
            },
            page: 0,
            limit: 10,
        },
    )?;
    assert_eq!(registry.total, 258);
    assert_eq!(registry.columns.len(), 1);
    assert_eq!(registry.columns[0].label, "Name");
    let query = FeatureQuery {
        space_id: id("surface"),
        geometry: Some(serde_json::from_value(
            json!({"type":"Point","coordinates":[5,5]}),
        )?),
        ..Default::default()
    };
    let result = store.features(&map.reference, &query)?;
    assert_eq!(result.items.len(), 1);
    assert_eq!(result.items[0].id, id("last"));
    let mut query = FeatureQuery {
        space_id: id("surface"),
        ..Default::default()
    };
    let page = store.features(&map.reference, &query)?;
    assert_eq!(page.items.len(), 256);
    query.type_ids = Some(vec!["place".into()]);
    query.cursor = page.next;
    assert_eq!(store.features(&map.reference, &query)?.items.len(), 2);
    query.type_ids = Some(vec!["missing".into()]);
    assert!(store.features(&map.reference, &query)?.items.is_empty());
    query.type_ids = None;
    assert_eq!(
        store
            .history(&map.reference, None, Some(&[id("last")]))?
            .items
            .len(),
        1
    );
    assert!(store
        .history(&map.reference, None, Some(&[id("absent")]))?
        .items
        .is_empty());
    assert_eq!(
        store.entities(&map.reference, &[id("realm")])?[0].name,
        "Coastal union"
    );
    let bowtie = json!({"type":"Polygon","coordinates":[[[0,0],[10,10],[10,0],[0,10],[0,0]]]});
    assert!(store
        .append(
            &map.reference,
            serde_json::from_value(
                json!({"features":[feature("valid",shape()),feature("invalid",bowtie)]})
            )?
        )
        .is_err());
    query.cursor = None;
    query.feature_ids = Some(vec![id("valid")]);
    assert!(store.features(&map.reference, &query)?.items.is_empty());
    store.append(&map.reference, assets())?;
    store.finish(&map.reference)
}
fn saves(store: &PostgresMaps) -> io::Result<()> {
    let reference = store.find_head(id("island"))?.unwrap();
    let request = || SaveRequest {
        reference: reference.clone(),
        expected_version: Some(0),
        navigation: Default::default(),
        settings: Default::default(),
    };
    let saved = store.save(request(), "today".into())?;
    assert_eq!(
        store.find_saved(id("island"))?.unwrap().summary.version,
        saved.summary.version
    );
    assert_eq!(store.list_saved(None)?.items.len(), 1);
    assert!(store.save(request(), "tomorrow".into()).is_err());
    Ok(())
}
fn sample_batches(store: &mut PostgresMaps) -> io::Result<()> {
    let mut map = map("samples");
    map.reference.map_id = id("sample-map");
    store.begin(&map, None, true)?;
    let sample = |name: &str, footprint: Value| {
        json!({
            "id":name,"spaceId":id("surface"),"footprint":footprint,
            "window":{"bounds":[0,0,10,10],"closedEast":true,"closedNorth":true},
            "cellSpan":10,"center":[5,5],"measure":100,"active":true,
            "sections":[{"id":"rock","title":"Rock","records":[{"kind":"granite"}]}]
        })
    };
    store.append(
        &map.reference,
        serde_json::from_value(json!({
            "samples":[sample("a",shape()),sample("b",shape())]
        }))?,
    )?;
    let found = store.samples_at(
        &map.reference,
        id("surface"),
        atlas_map::Position::xy(5.0, 5.0),
    )?;
    assert_eq!(
        found.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    // Typed sample columns read back the window, centre and the open section records.
    assert!(found[0].window.closed_east && found[0].cell_span == 10.0);
    assert_eq!(found[0].center, atlas_map::Position::xy(5.0, 5.0));
    assert_eq!(found[0].sections[0].records[0]["kind"], "granite");
    let invalid = json!({"type":"Polygon","coordinates":[[[0,0],[10,10],[10,0],[0,10],[0,0]]]});
    assert!(store
        .append(
            &map.reference,
            serde_json::from_value(json!({
                "samples":[sample("c",shape()),sample("bad",invalid)]
            }))?
        )
        .is_err());
    assert_eq!(
        store
            .samples_at(
                &map.reference,
                id("surface"),
                atlas_map::Position::xy(5.0, 5.0)
            )?
            .len(),
        2
    );
    store.discard(&map.reference)
}
fn automatic_child(store: &mut PostgresMaps) -> io::Result<()> {
    let parent = store.find_head(id("island"))?.unwrap();
    let mut child = map("child-revision");
    child.reference.map_id = id("child");
    child.parent = Some(parent.clone());
    store.begin(&child, None, true)?;
    assert!(store.find_saved(id("child"))?.is_none());
    store.append(&child.reference, assets())?;
    store.finish(&child.reference)?;
    assert_eq!(store.list_saved(None)?.items.len(), 2);
    assert_eq!(
        store.find_saved(id("child"))?.unwrap().summary.reference,
        child.reference
    );
    assert!(store.related(&parent)?.children.contains(&child.reference));
    // A replaced head stays discoverable without reusing the old revision's view state.
    let next = complete(store, "after-save", Some(&parent))?;
    let opened = store.find_saved(id("island"))?.unwrap();
    assert_eq!(opened.summary.reference, next);
    assert_eq!(opened.summary.version, 1);
    Ok(())
}
fn interrupted(store: &mut PostgresMaps) -> io::Result<()> {
    let mut initial = map("interrupted");
    initial.reference.map_id = id("new-island");
    store.begin(&initial, None, true)?;
    assert!(store.finish(&initial.reference).is_err());
    store.discard(&initial.reference)?;
    assert_eq!(store.find_head(id("new-island"))?, Some(initial.reference));
    Ok(())
}
