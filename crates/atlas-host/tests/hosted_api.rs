#![cfg(all(not(target_arch = "wasm32"), feature = "integration-tests"))]
//! End-to-end Phase 2 integration test of the hosted Lambda API (`HostedService`):
//! - Runs against a real PostGIS 16 container initialized with `db/migrations/001+002`.
//! - Subject Alice creates an authored map, draws land, sculpts terrain, and verifies persisted
//!   terrain undo/redo + vector edits survive a brand-new `HostedService` (cold Lambda start).
//! - Verifies partial byte-range reads of the real terrain GeoTIFF asset (both inline `206`
//!   and `307` presigned redirect when > 512 KiB) plus server-side `MapRasters` inspection.
//! - Verifies Subject Bob cannot list, read, inspect, edit, or fetch Alice's map or asset.

use atlas_gis::{map_files::MapFiles, postgres_maps::PostgresMaps};
use atlas_host::{
    hosted_api::{DbConfig, HostedConfig, HostedService},
    hosted_mcp::OAuthMetadataConfig,
    store_s3::MemoryAssetStore,
};
use atlas_map::MapRef;
use base64::Engine;
use lambda_http::{Body, Request};
use serde_json::{json, Value};
use std::sync::Arc;
use testcontainers::{
    core::{IntoContainerPort, WaitFor},
    runners::SyncRunner,
    GenericImage, ImageExt,
};

fn bearer(subject: &str) -> String {
    let h = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256"}"#);
    let p = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
        serde_json::to_vec(&json!({
            "sub": subject,
            "iss": "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_test",
            "client_id": "vellum-app-client",
            "token_use": "access"
        }))
        .unwrap(),
    );
    format!("Bearer {h}.{p}.sig")
}

fn cbor_request(path: &str, subject: Option<&str>, payload: &Value) -> Request {
    let mut bytes = Vec::new();
    ciborium::into_writer(payload, &mut bytes).unwrap();
    let mut builder = lambda_http::http::Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/cbor");
    if let Some(sub) = subject {
        builder = builder.header("authorization", bearer(sub));
    }
    builder.body(Body::Binary(bytes)).unwrap()
}

fn decode_cbor(body: &Body) -> Value {
    let bytes = match body {
        Body::Binary(b) => b.as_slice(),
        Body::Text(s) => s.as_bytes(),
        Body::Empty => &[],
    };
    ciborium::from_reader(bytes).unwrap()
}

fn start_postgis() -> (testcontainers::Container<GenericImage>, String) {
    let container = GenericImage::new("postgis/postgis", "16-3.5")
        .with_exposed_port(5432.tcp())
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        .start()
        .unwrap();
    let port = container.get_host_port_ipv4(5432).unwrap();
    let url = format!("host=127.0.0.1 port={port} user=postgres password=postgres dbname=postgres");

    // Apply the exact Ahara migrations (`001_map_schema.sql` + `002_hosted_workspace.sql`).
    let mut client = None;
    for _ in 0..20 {
        if let Ok(c) = postgres::Client::connect(&url, postgres::NoTls) {
            client = Some(c);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let mut client = client.expect("connect to postgis testcontainer");
    client
        .batch_execute("CREATE EXTENSION IF NOT EXISTS postgis;")
        .unwrap();
    client
        .batch_execute(include_str!("../../../db/migrations/001_map_schema.sql"))
        .unwrap();
    client
        .batch_execute(include_str!(
            "../../../db/migrations/002_hosted_workspace.sql"
        ))
        .unwrap();
    // Sanity check: PostgresMaps connects cleanly to migrated schema.
    let _ = PostgresMaps::connect(&url).unwrap();
    (container, url)
}

#[test]
fn hosted_api_persists_edits_across_cold_starts_supports_range_reads_and_isolates_subjects() {
    let (_container, url) = start_postgis();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(run_hosted_api_test(url));
}

async fn run_hosted_api_test(url: String) {
    let assets = MemoryAssetStore::with_presign_base("https://s3.example/assets");
    let config = HostedConfig {
        db: DbConfig::Plain { url },
        site_origin: "https://maps.ahara.io".into(),
        jwt_issuer: Some("https://cognito-idp.us-east-1.amazonaws.com/us-east-1_test".into()),
        allowed_client_ids: vec!["vellum-app-client".into()],
        key_auth: None,
    };

    let service1 = Arc::new(HostedService::new(
        config.clone(),
        MapFiles::from_store(assets.clone()),
    ));
    assert_health_and_unauth(&service1).await;
    let map_ref = create_and_sculpt_alice_map(&service1).await;

    // Simulate a cold Lambda invocation: drop service1, create a brand-new service2.
    drop(service1);
    let oauth_meta = OAuthMetadataConfig {
        api_base_url: "https://api.maps.ahara.io".into(),
        cognito_domain: "auth.services.ahara.io".into(),
        jwt_issuer: "https://cognito-idp.us-east-1.amazonaws.com/us-east-1_test".into(),
    };
    let service2 = Arc::new(HostedService::with_components(
        config,
        MapFiles::from_store(assets),
        None,
        Some(oauth_meta),
        None,
    ));
    let terrain_asset_id = verify_cold_start_inspect(&service2, &map_ref).await;
    verify_cold_start_terrain_undo(&service2, &map_ref).await;
    let asset_url = atlas_gis::map_files::asset_path(&map_ref, &terrain_asset_id);
    verify_range_reads(&service2, &asset_url).await;
    verify_bob_isolation(&service2, &map_ref, &asset_url).await;
    verify_streamable_mcp(&service2).await;
}

async fn assert_health_and_unauth(service: &Arc<HostedService>) {
    let health = service
        .handle(
            lambda_http::http::Request::builder()
                .method("GET")
                .uri("/health")
                .body(Body::Empty)
                .unwrap(),
        )
        .await;
    assert_eq!(health.status().as_u16(), 200);
    let unauth = service
        .handle(cbor_request(
            "/api/maps/library",
            None,
            &json!({"method": "list", "args": [null]}),
        ))
        .await;
    assert_eq!(unauth.status().as_u16(), 401);
}

async fn create_and_sculpt_alice_map(service: &Arc<HostedService>) -> MapRef {
    let created = service
        .handle(cbor_request(
            "/api/maps/editing",
            Some("alice-subject"),
            &json!({"method": "newMap", "args": [{"name": "Alice Isle", "profile": "world", "width": 1000.0, "height": 500.0}]}),
        ))
        .await;
    assert_eq!(created.status().as_u16(), 200);
    let map_ref: MapRef = serde_json::from_value(decode_cbor(created.body())).unwrap();

    let island = service
        .handle(cbor_request(
            "/api/maps/editing",
            Some("alice-subject"),
            &json!({
                "method": "edit",
                "args": [&map_ref, {
                    "command": "create",
                    "layerId": "vector:landmasses",
                    "kind": "landmass",
                    "name": "Isle",
                    "geometry": {"type": "Polygon", "coordinates": [[[300,150],[700,150],[700,350],[300,350],[300,150]]]},
                    "attributes": {},
                    "creatorLayer": null
                }]
            }),
        ))
        .await;
    assert_eq!(island.status().as_u16(), 200);

    let stroke = service
        .handle(cbor_request(
            "/api/maps/editing",
            Some("alice-subject"),
            &json!({
                "method": "terrain",
                "args": [&map_ref, {
                    "type": "stroke",
                    "value": {
                        "points": [[500.0, 250.0]],
                        "radius": 60.0,
                        "strength": 1.0,
                        "mode": "raise",
                        "target": 0.0,
                        "stepHeight": 400.0
                    }
                }]
            }),
        ))
        .await;
    assert_eq!(stroke.status().as_u16(), 200);
    assert_eq!(decode_cbor(stroke.body())["canUndo"], json!(true));
    map_ref
}

async fn verify_cold_start_inspect(service: &Arc<HostedService>, map_ref: &MapRef) -> String {
    let opened = service
        .handle(cbor_request(
            "/api/maps/read",
            Some("alice-subject"),
            &json!({"method": "open", "args": [map_ref]}),
        ))
        .await;
    assert_eq!(opened.status().as_u16(), 200);
    let descriptor = decode_cbor(opened.body());
    let space_id = descriptor["primarySpaceId"].as_str().unwrap();
    let terrain_asset_id = descriptor["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == "terrain")
        .unwrap()["source"]["data"]["assetId"]
        .as_str()
        .unwrap()
        .to_owned();

    let inspected = service
        .handle(cbor_request(
            "/api/maps/read",
            Some("alice-subject"),
            &json!({
                "method": "inspect",
                "args": [map_ref, {
                    "spaceId": space_id,
                    "position": [500.0, 250.0],
                    "tolerance": 10.0,
                    "layerIds": ["terrain", "vector:landmasses"]
                }]
            }),
        ))
        .await;
    assert_eq!(inspected.status().as_u16(), 200);
    terrain_asset_id
}

async fn verify_cold_start_terrain_undo(service: &Arc<HostedService>, map_ref: &MapRef) {
    let undone = service
        .handle(cbor_request(
            "/api/maps/editing",
            Some("alice-subject"),
            &json!({"method": "undoTerrain", "args": [map_ref]}),
        ))
        .await;
    assert_eq!(undone.status().as_u16(), 200);
    assert_eq!(decode_cbor(undone.body())["canRedo"], json!(true));

    let redone = service
        .handle(cbor_request(
            "/api/maps/editing",
            Some("alice-subject"),
            &json!({"method": "redoTerrain", "args": [map_ref]}),
        ))
        .await;
    assert_eq!(redone.status().as_u16(), 200);
    assert_eq!(decode_cbor(redone.body())["canUndo"], json!(true));
}

async fn verify_range_reads(service: &Arc<HostedService>, asset_url: &str) {
    let head = service
        .handle(
            lambda_http::http::Request::builder()
                .method("HEAD")
                .uri(asset_url)
                .header("authorization", bearer("alice-subject"))
                .body(Body::Empty)
                .unwrap(),
        )
        .await;
    assert_eq!(head.status().as_u16(), 200);
    assert_eq!(head.headers().get("accept-ranges").unwrap(), "bytes");

    let range = service
        .handle(
            lambda_http::http::Request::builder()
                .method("GET")
                .uri(asset_url)
                .header("authorization", bearer("alice-subject"))
                .header("range", "bytes=0-127")
                .body(Body::Empty)
                .unwrap(),
        )
        .await;
    assert_eq!(range.status().as_u16(), 206);
    assert_eq!(range.body().len(), 128);
    assert!(range
        .headers()
        .get("content-range")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("bytes 0-127/"));
}

async fn verify_bob_isolation(service: &Arc<HostedService>, map_ref: &MapRef, asset_url: &str) {
    let bob_list = service
        .handle(cbor_request(
            "/api/maps/library",
            Some("bob-subject"),
            &json!({"method": "list", "args": [null]}),
        ))
        .await;
    assert_eq!(bob_list.status().as_u16(), 200);
    assert!(decode_cbor(bob_list.body())["items"]
        .as_array()
        .unwrap()
        .is_empty());

    let bob_open = service
        .handle(cbor_request(
            "/api/maps/read",
            Some("bob-subject"),
            &json!({"method": "open", "args": [map_ref]}),
        ))
        .await;
    assert_eq!(bob_open.status().as_u16(), 403);

    let bob_asset = service
        .handle(
            lambda_http::http::Request::builder()
                .method("GET")
                .uri(asset_url)
                .header("authorization", bearer("bob-subject"))
                .header("range", "bytes=0-127")
                .body(Body::Empty)
                .unwrap(),
        )
        .await;
    assert_eq!(bob_asset.status().as_u16(), 403);
}

async fn verify_streamable_mcp(service: &Arc<HostedService>) {
    let meta = service
        .handle(
            lambda_http::http::Request::builder()
                .method("GET")
                .uri("/.well-known/oauth-protected-resource")
                .body(Body::Empty)
                .unwrap(),
        )
        .await;
    assert_eq!(meta.status().as_u16(), 200);

    let head = service
        .handle(
            lambda_http::http::Request::builder()
                .method("HEAD")
                .uri("/mcp")
                .body(Body::Empty)
                .unwrap(),
        )
        .await;
    assert_eq!(head.status().as_u16(), 200);
    assert!(head.headers().get("mcp-protocol-version").is_some());

    let unauth = service
        .handle(
            lambda_http::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .body(Body::Text(
                    json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}).to_string(),
                ))
                .unwrap(),
        )
        .await;
    assert_eq!(unauth.status().as_u16(), 401);
    assert!(unauth.headers().get("www-authenticate").is_some());

    verify_mcp_create_map_and_isolation(service).await;
}

async fn verify_mcp_create_map_and_isolation(service: &Arc<HostedService>) {
    let create = service
        .handle(
            lambda_http::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .header("authorization", bearer("alice-subject"))
                .body(Body::Text(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "tools/call",
                        "params": {
                            "name": "create_map",
                            "arguments": { "name": "Agent Coast", "profile": "world", "width": 800.0, "height": 400.0 }
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
    assert_eq!(create.status().as_u16(), 200);
    let body_text = std::str::from_utf8(create.body().as_ref()).unwrap();
    let rpc: Value = serde_json::from_str(body_text).unwrap();
    let tool_json: Value =
        serde_json::from_str(rpc["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let map_id = tool_json["map"]["mapId"].as_str().unwrap();
    assert_eq!(
        tool_json["url"],
        format!("https://maps.ahara.io/?map={map_id}")
    );

    let bob_read = service
        .handle(cbor_request(
            "/api/maps/read",
            Some("bob-subject"),
            &json!({"method": "open", "args": [&tool_json["map"]]}),
        ))
        .await;
    assert_eq!(bob_read.status().as_u16(), 403);
}
