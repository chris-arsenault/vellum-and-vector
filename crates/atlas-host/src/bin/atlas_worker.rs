//! Hosted Atlas generation stage worker Lambda (`provided.al2023`, invoked by Step Functions).
//!
//! Each invocation runs one stage group against ADR 0026 `S3ByteStore` (`generation/`),
//! writes published GeoTIFF/GeoJSON assets to `S3AssetStore` (`assets/`), and commits the
//! resulting GIS revision + `map.jobs` progress atomically over verified TLS PostgreSQL.

use atlas_gis::map_files::MapFiles;
use atlas_host::{
    hosted_jobs::{execute_job_step, mark_job_failed, StageStepEvent, StageStepResult},
    store_s3::{S3AssetStore, S3ByteStore},
};
use lambda_runtime::{run, service_fn, Error, LambdaEvent};
use std::{env, sync::Arc};

struct WorkerEnv {
    db: String,
    files: MapFiles,
    gen_store: Arc<S3ByteStore>,
}

// Arconis: docs/architecture/subsystems.arconis#item=cloud_worker — Hosted Lambda entry point.
#[tokio::main]
async fn main() -> Result<(), Error> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .without_time()
        .init();

    let worker = Arc::new(build_env().await?);
    run(service_fn(move |event: LambdaEvent<StageStepEvent>| {
        let env = Arc::clone(&worker);
        async move { handle_event(env, event.payload).await }
    }))
    .await
}

async fn build_env() -> Result<WorkerEnv, Error> {
    let host = required("DB_HOST")?;
    let port = env::var("DB_PORT").unwrap_or_else(|_| "5432".into());
    let name = required("DB_NAME")?;
    let user = required("DB_USERNAME")?;
    let password = required("DB_PASSWORD")?;
    let url = format!(
        "host={host} port={port} user={user} password={password} dbname={name} sslmode=require"
    );

    let bucket = required("STORAGE_BUCKET")?;
    let assets_prefix = env::var("ASSETS_PREFIX").unwrap_or_else(|_| "assets".into());
    let generation_prefix = env::var("GENERATION_PREFIX").unwrap_or_else(|_| "generation".into());
    let aws_cfg = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
    let s3 = aws_sdk_s3::Client::new(&aws_cfg);
    let runtime = tokio::runtime::Handle::current();

    let asset_store = S3AssetStore::new(s3.clone(), bucket.clone(), assets_prefix, runtime.clone());
    let gen_store = Arc::new(S3ByteStore::new(s3, bucket, generation_prefix, runtime));

    Ok(WorkerEnv {
        db: url,
        files: MapFiles::from_store(Arc::new(asset_store)),
        gen_store,
    })
}

async fn handle_event(
    env: Arc<WorkerEnv>,
    payload: StageStepEvent,
) -> Result<StageStepResult, Error> {
    // Run sync PostGIS + S3 ByteStore work on a dedicated OS thread outside the Tokio runtime
    // so `postgres::Client` never nests a Tokio runtime inside Lambda's Tokio runtime.
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("atlas-worker-step".into())
        .spawn(move || {
            let outcome = run_blocking(&env, payload);
            let _ = tx.send(outcome);
        })
        .map_err(|e| Error::from(format!("Failed to spawn worker thread: {e}")))?;

    rx.await
        .map_err(|_| Error::from("Worker thread exited unexpectedly"))?
        .map_err(|e| Error::from(e.to_string()))
}

fn run_blocking(env: &WorkerEnv, payload: StageStepEvent) -> std::io::Result<StageStepResult> {
    let mut db = atlas_gis::postgres_maps::PostgresMaps::connect_tls(
        &env.db,
        atlas_host::store_s3::rds_tls_connector()?,
    )?;
    if payload.mark_failed {
        let reason = payload
            .error
            .as_deref()
            .unwrap_or("Generation stage execution failed");
        return mark_job_failed(&db, payload.job_id, reason);
    }
    execute_job_step(&mut db, &env.files, env.gen_store.clone(), payload.job_id)
}

fn required(name: &str) -> Result<String, Error> {
    env::var(name).map_err(|_| format!("Missing required environment variable {name}").into())
}
