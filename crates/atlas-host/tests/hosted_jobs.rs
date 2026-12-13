#![cfg(all(not(target_arch = "wasm32"), feature = "integration-tests"))]
//! End-to-end Phase 3 integration test of durable serverless generation jobs:
//! - Runs against a real PostGIS 16 container initialized with `db/migrations/001+002`.
//! - Subject Alice submits an async world job (`POST /api/jobs`), fresh worker invocations
//!   advance stage group 0 -> stage group 1 via ADR 0026 `ByteStore` without losing progress.
//! - Each completed stage group publishes a real usable GIS map readable via `HostedService`.
//! - Refinement job continues from the retained parent packs in `ByteStore`.
//! - Cancellation persists in PostGIS, invokes `stop_execution`, prevents further stages,
//!   and refuses mid-flight head updates (`finish_for_job` returns `false`).
//! - Subject Bob receives `403` on Alice's job status, cancel, and child refinement attempts.

use atlas_generation_v2::store::MemoryStore;
use atlas_gis::{
    map_files::MapFiles,
    postgres_maps::{JobCommitGuard, PostgresMaps},
};
use atlas_host::{
    hosted_api::{DbConfig, HostedConfig, HostedService},
    hosted_jobs::{execute_job_step, RecordingOrchestrator},
    store_s3::MemoryAssetStore,
};
use atlas_map::{Id, MapRef};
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

fn json_request(method: &str, path: &str, subject: &str, body: Option<&Value>) -> Request {
    let mut builder = lambda_http::http::Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", bearer(subject));
    let payload = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::Text(v.to_string())
        }
        None => Body::Empty,
    };
    builder.body(payload).unwrap()
}

fn cbor_request(path: &str, subject: &str, payload: &Value) -> Request {
    let mut bytes = Vec::new();
    ciborium::into_writer(payload, &mut bytes).unwrap();
    lambda_http::http::Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/cbor")
        .header("authorization", bearer(subject))
        .body(Body::Binary(bytes))
        .unwrap()
}

fn decode_json(body: &Body) -> Value {
    match body {
        Body::Text(s) => serde_json::from_str(s).unwrap(),
        Body::Binary(b) => serde_json::from_slice(b).unwrap(),
        Body::Empty => Value::Null,
    }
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
    (container, url)
}

#[test]
fn hosted_jobs_resume_across_stages_refine_from_parent_and_respect_cancellation() {
    let (_container, url) = start_postgis();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(run_hosted_jobs_test(url));
}

struct JobsEnv {
    url: String,
    assets: Arc<MemoryAssetStore>,
    gen_store: Arc<MemoryStore>,
    orchestrator: Arc<RecordingOrchestrator>,
    service: Arc<HostedService>,
}

async fn run_hosted_jobs_test(url: String) {
    let assets = MemoryAssetStore::with_presign_base("https://s3.example/assets");
    let gen_store = MemoryStore::new();
    let orchestrator = RecordingOrchestrator::new();
    let config = HostedConfig {
        db: DbConfig::Plain { url: url.clone() },
        site_origin: "https://maps.ahara.io".into(),
        jwt_issuer: Some("https://cognito-idp.us-east-1.amazonaws.com/us-east-1_test".into()),
        allowed_client_ids: vec!["vellum-app-client".into()],
        key_auth: None,
    };
    let service = Arc::new(HostedService::with_orchestrator(
        config,
        MapFiles::from_store(assets.clone()),
        Some(orchestrator.clone()),
    ));
    let env = JobsEnv {
        url,
        assets,
        gen_store,
        orchestrator,
        service,
    };

    let (world_ref, space_id) = verify_world_stage_resumption(&env).await;
    verify_refinement_from_parent(&env, &world_ref, space_id).await;
    verify_cancellation_and_commit_guard(&env).await;
}

async fn verify_world_stage_resumption(env: &JobsEnv) -> (MapRef, Id) {
    let job_id = submit_world_job(env, "Aethelgard", 7, 1).await;
    assert_bob_job_denied(env, job_id).await;
    let (world_map_id, rev0, space_id) = run_and_check_stage0(env, job_id).await;
    let rev1 = run_and_check_stage1(env, job_id, rev0).await;
    (
        MapRef {
            map_id: world_map_id,
            revision: rev1,
        },
        space_id,
    )
}

async fn submit_world_job(env: &JobsEnv, name: &str, seed: i32, target_through: usize) -> Id {
    let resp = env
        .service
        .handle(json_request(
            "POST",
            "/api/jobs",
            "alice-sub",
            Some(&json!({
                "name": name,
                "seed": seed,
                "quality": "draft",
                "adaptive": 1,
                "targetThrough": target_through
            })),
        ))
        .await;
    assert_eq!(resp.status(), 202);
    let created = decode_json(resp.body());
    assert_eq!(created["status"], "queued");
    created["jobId"].as_str().unwrap().parse().unwrap()
}

async fn run_and_check_stage0(env: &JobsEnv, job_id: Id) -> (Id, Id, Id) {
    let step0 = run_worker_step(
        env.url.clone(),
        env.assets.clone(),
        env.gen_store.clone(),
        job_id,
    );
    assert_eq!(step0.status, "running");
    assert_eq!(step0.stage_through, 0);
    assert!(!step0.done);
    let world_map_id = step0.published_map_id.expect("stage 0 published map");
    let rev0 = step0
        .published_revision
        .expect("stage 0 published revision");

    let open0 = env
        .service
        .handle(cbor_request(
            "/api/maps/read",
            "alice-sub",
            &json!({ "method": "open", "args": [{ "mapId": world_map_id, "revision": rev0 }] }),
        ))
        .await;
    assert_eq!(open0.status(), 200);
    let desc0 = decode_cbor(open0.body());
    assert_eq!(desc0["name"], "Aethelgard");
    let space_id: Id = desc0["primarySpaceId"].as_str().unwrap().parse().unwrap();
    (world_map_id, rev0, space_id)
}

async fn run_and_check_stage1(env: &JobsEnv, job_id: Id, rev0: Id) -> Id {
    let step1 = run_worker_step(
        env.url.clone(),
        env.assets.clone(),
        env.gen_store.clone(),
        job_id,
    );
    assert_eq!(step1.status, "succeeded");
    assert_eq!(step1.stage_through, 1);
    assert!(step1.done);
    let rev1 = step1
        .published_revision
        .expect("stage 1 published revision");
    assert_ne!(rev0, rev1);

    let status_resp = env
        .service
        .handle(json_request(
            "GET",
            &format!("/api/jobs/{job_id}"),
            "alice-sub",
            None,
        ))
        .await;
    assert_eq!(status_resp.status(), 200);
    assert_eq!(decode_json(status_resp.body())["status"], "succeeded");
    rev1
}

async fn assert_bob_job_denied(env: &JobsEnv, job_id: Id) {
    assert_eq!(
        env.service
            .handle(json_request(
                "GET",
                &format!("/api/jobs/{job_id}"),
                "bob-sub",
                None
            ))
            .await
            .status(),
        403
    );
    assert_eq!(
        env.service
            .handle(json_request(
                "POST",
                &format!("/api/jobs/{job_id}/cancel"),
                "bob-sub",
                None
            ))
            .await
            .status(),
        403
    );
}

async fn verify_refinement_from_parent(env: &JobsEnv, world_ref: &MapRef, space_id: Id) {
    let refine_req = json!({
        "name": "Western Reach",
        "quality": "draft",
        "adaptive": 1,
        "targetThrough": 0,
        "selection": {
            "parent": { "mapId": world_ref.map_id, "revision": world_ref.revision },
            "spaceId": space_id,
            "geometry": {
                "type": "Polygon",
                "coordinates": [[[1000000.0, 500000.0], [2200000.0, 500000.0], [2200000.0, 1500000.0], [1000000.0, 1500000.0], [1000000.0, 500000.0]]]
            },
            "featureIds": [],
            "regionPath": []
        }
    });
    assert_eq!(
        env.service
            .handle(json_request(
                "POST",
                "/api/jobs",
                "bob-sub",
                Some(&refine_req)
            ))
            .await
            .status(),
        403
    );
    let refine_resp = env
        .service
        .handle(json_request(
            "POST",
            "/api/jobs",
            "alice-sub",
            Some(&refine_req),
        ))
        .await;
    assert_eq!(refine_resp.status(), 202);
    let refine_job_id: Id = decode_json(refine_resp.body())["jobId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let refine_step = run_worker_step(
        env.url.clone(),
        env.assets.clone(),
        env.gen_store.clone(),
        refine_job_id,
    );
    assert_eq!(refine_step.status, "succeeded");
    let child_id = refine_step.published_map_id.expect("refined child map");
    let child_rev = refine_step.published_revision.expect("refined child rev");
    let child_open = env
        .service
        .handle(cbor_request(
            "/api/maps/read",
            "alice-sub",
            &json!({ "method": "open", "args": [{ "mapId": child_id, "revision": child_rev }] }),
        ))
        .await;
    assert_eq!(child_open.status(), 200);
    assert_eq!(
        decode_cbor(child_open.body())["parent"]["mapId"],
        world_ref.map_id.to_string()
    );
}

async fn verify_cancellation_and_commit_guard(env: &JobsEnv) {
    let cancel_job_id = submit_world_job(env, "Canceled Realm", 99, 2).await;
    let c_step0 = run_worker_step(
        env.url.clone(),
        env.assets.clone(),
        env.gen_store.clone(),
        cancel_job_id,
    );
    let c_map = c_step0.published_map_id.unwrap();
    let c_rev0 = c_step0.published_revision.unwrap();

    let cancel_resp = env
        .service
        .handle(json_request(
            "POST",
            &format!("/api/jobs/{cancel_job_id}/cancel"),
            "alice-sub",
            None,
        ))
        .await;
    assert_eq!(cancel_resp.status(), 200);
    assert_eq!(decode_json(cancel_resp.body())["status"], "canceled");
    assert_eq!(env.orchestrator.stopped.lock().unwrap().len(), 1);

    let c_step1 = run_worker_step(
        env.url.clone(),
        env.assets.clone(),
        env.gen_store.clone(),
        cancel_job_id,
    );
    assert_eq!(c_step1.status, "canceled");
    assert!(c_step1.done);
    assert_eq!(c_step1.published_revision, Some(c_rev0));

    assert_canceled_commit_refused(env.url.clone(), cancel_job_id, c_map, c_rev0);
}

fn assert_canceled_commit_refused(url: String, cancel_job_id: Id, c_map: Id, c_rev0: Id) {
    let (committed, head_rev) = std::thread::spawn(move || {
        let mut db = PostgresMaps::connect(&url).unwrap();
        let fake_ref = MapRef {
            map_id: c_map,
            revision: Id::from_bytes(*uuid::Uuid::new_v4().as_bytes()),
        };
        let committed = db
            .finish_for_job(
                &fake_ref,
                &JobCommitGuard {
                    job_id: cancel_job_id,
                    subject: "alice-sub".into(),
                    attempt: 1,
                    stage_through: 1,
                    target_through: 2,
                    done: false,
                },
            )
            .unwrap();
        let head = db.find_head(c_map).unwrap().unwrap();
        (committed, head.revision)
    })
    .join()
    .unwrap();
    assert!(!committed, "canceled job must refuse head commit");
    assert_eq!(head_rev, c_rev0, "map head must remain at stage 0");
}

fn run_worker_step(
    url: String,
    assets: Arc<MemoryAssetStore>,
    gen_store: Arc<MemoryStore>,
    job_id: Id,
) -> atlas_host::hosted_jobs::StageStepResult {
    std::thread::spawn(move || {
        let mut db = PostgresMaps::connect(&url).unwrap();
        let files = MapFiles::from_store(assets);
        execute_job_step(&mut db, &files, gen_store, job_id).unwrap()
    })
    .join()
    .unwrap()
}
