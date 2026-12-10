//! Hosted Atlas HTTP API Lambda (`provided.al2023`, behind the shared Ahara ALB).
//!
//! Serves subject-scoped GIS reads, authoring, persisted terrain undo, and S3 range-read
//! assets over verified TLS PostgreSQL (`rustls` + RDS CA bundle) and private S3 (`assets/`).
#![cfg(not(target_arch = "wasm32"))]

use atlas_gis::map_files::MapFiles;
use atlas_host::{
    hosted_api::{DbConfig, HostedConfig, HostedService},
    hosted_jobs::{JobOrchestrator, SfnOrchestrator},
    store_s3::S3AssetStore,
};
use lambda_http::{run, service_fn, Body, Error, Request, Response};
use std::{env, sync::Arc};

#[tokio::main]
async fn main() -> Result<(), Error> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .without_time()
        .init();

    let service = Arc::new(build_service().await?);
    run(service_fn(move |request: Request| {
        let svc = Arc::clone(&service);
        async move { Ok::<Response<Body>, Error>(svc.handle(request).await) }
    }))
    .await
}

async fn build_service() -> Result<HostedService, Error> {
    let host = required("DB_HOST")?;
    let port = env::var("DB_PORT").unwrap_or_else(|_| "5432".into());
    let name = required("DB_NAME")?;
    let user = required("DB_USERNAME")?;
    let password = required("DB_PASSWORD")?;
    let url = format!(
        "host={host} port={port} user={user} password={password} dbname={name} sslmode=require"
    );

    let bucket = required("STORAGE_BUCKET")?;
    let prefix = env::var("ASSETS_PREFIX").unwrap_or_else(|_| "assets".into());
    let aws_cfg = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
    let s3 = aws_sdk_s3::Client::new(&aws_cfg);
    let runtime = tokio::runtime::Handle::current();
    let store = S3AssetStore::new(s3, bucket, prefix, runtime.clone());
    let files = MapFiles::from_store(Arc::new(store));

    let orchestrator: Option<Arc<dyn JobOrchestrator>> = env::var("GENERATION_STATE_MACHINE_ARN")
        .ok()
        .filter(|s| !s.is_empty())
        .map(|arn| {
            let sfn = aws_sdk_sfn::Client::new(&aws_cfg);
            Arc::new(SfnOrchestrator::new(sfn, arn, runtime)) as Arc<dyn JobOrchestrator>
        });

    let allowed_client_ids = env::var("ALLOWED_CLIENT_IDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let config = HostedConfig {
        db: DbConfig::RdsTls { url },
        site_origin: env::var("SITE_ORIGIN").unwrap_or_else(|_| "https://maps.ahara.io".into()),
        jwt_issuer: env::var("JWT_ISSUER").ok().filter(|s| !s.is_empty()),
        allowed_client_ids,
    };
    Ok(HostedService::with_orchestrator(
        config,
        files,
        orchestrator,
    ))
}

fn required(name: &str) -> Result<String, Error> {
    env::var(name).map_err(|_| format!("Missing required environment variable {name}").into())
}
