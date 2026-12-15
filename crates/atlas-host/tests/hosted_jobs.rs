#![cfg(feature = "integration-tests")]
//! Real worker steps share durable job rows across fresh connections.
//! Python gateway and ownership coverage lives in python/tools/hosts.py.
use atlas_generation_v2::store::MemoryStore;
use atlas_gis::{
    map_files::MapFiles,
    postgres_maps::{JobCommitGuard, NewGenerationJob, PostgresMaps},
};
use atlas_host::{
    hosted_jobs::{execute_job_step, GenerationJobSpec},
    store_s3::MemoryAssetStore,
};
use atlas_map::{Id, MapRef};
use serde_json::{json, Value};
use std::sync::Arc;
use testcontainers::{
    core::{IntoContainerPort, WaitFor},
    runners::SyncRunner,
    GenericImage, ImageExt,
};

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
    client
        .batch_execute(include_str!(
            "../../../db/migrations/003_published_columns.sql"
        ))
        .unwrap();
    (container, url)
}

fn submit(db: &PostgresMaps, request: Value) -> Id {
    let spec: GenerationJobSpec = serde_json::from_value(request.clone()).unwrap();
    let job_id = Id::from_bytes(*uuid::Uuid::new_v4().as_bytes());
    db.create_job(&NewGenerationJob {
        job_id,
        subject: "alice-sub".into(),
        map_id: None,
        parent_map_id: spec.parent_ref().map(|r| r.map_id),
        parent_revision: spec.parent_ref().map(|r| r.revision),
        kind: spec.kind().into(),
        target_through: spec.target_through.unwrap_or(0) as i32,
        request,
    })
    .unwrap();
    job_id
}

#[test]
fn hosted_jobs_resume_across_stages_refine_from_parent_and_respect_cancellation() {
    let (_container, url) = start_postgis();
    let db = PostgresMaps::connect(&url).unwrap();
    let assets = MemoryAssetStore::with_presign_base("https://s3.example/assets");
    let packs = MemoryStore::new();
    let step = |id| run_worker_step(url.clone(), assets.clone(), packs.clone(), id);
    let world = |seed| {
        submit(
            &db,
            json!({"name":"Aethelgard","seed":seed,"quality":"draft","adaptive":1,"targetThrough":1}),
        )
    };
    let id = world(7);
    let first = step(id);
    assert_eq!(first.status, "running");
    assert_eq!(first.stage_through, 0);
    assert!(!first.done);
    let mut world_ref = MapRef {
        map_id: first.published_map_id.unwrap(),
        revision: first.published_revision.unwrap(),
    };
    let opened = db.open(&world_ref).unwrap();
    assert_eq!(opened.name, "Aethelgard");
    let space_id = opened.primary_space_id;
    let next = step(id);
    assert_eq!(next.stage_through, 1);
    assert!(next.done);
    assert_eq!(next.status, "succeeded");
    assert_ne!(next.published_revision, first.published_revision);
    world_ref.revision = next.published_revision.unwrap();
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

    let child = step(submit(&db, refine_req));
    assert_eq!(child.status, "succeeded");
    let child_ref = MapRef {
        map_id: child.published_map_id.unwrap(),
        revision: child.published_revision.unwrap(),
    };
    assert_eq!(db.open(&child_ref).unwrap().parent, Some(world_ref));
    let cancel = world(99);
    let initial = step(cancel);
    db.cancel_job(cancel, "alice-sub").unwrap();
    let stopped = step(cancel);
    assert_eq!(stopped.status, "canceled");
    assert!(stopped.done);
    assert_eq!(stopped.published_revision, initial.published_revision);
    assert_canceled_commit_refused(
        url,
        cancel,
        initial.published_map_id.unwrap(),
        initial.published_revision.unwrap(),
    );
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
