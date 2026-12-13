//! Hosted Atlas HTTP API Lambda (`provided.al2023`, behind the shared Ahara ALB).
//!
//! Serves subject-scoped GIS reads, authoring, persisted terrain undo, and S3 range-read
//! assets over verified TLS PostgreSQL (`rustls` + RDS CA bundle) and private S3 (`assets/`).
#![cfg(not(target_arch = "wasm32"))]

use atlas_gis::map_files::MapFiles;
use atlas_host::{
    hosted_api::{DbConfig, HostedConfig, HostedService, KeyAuth},
    hosted_jobs::{JobOrchestrator, SfnOrchestrator},
    hosted_mcp::{ByIssuer, JwksVerifier, JwtVerifier, OAuthMetadataConfig},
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

    let allowed_client_ids: Vec<String> = env::var("ALLOWED_CLIENT_IDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    let jwt_issuer = env::var("JWT_ISSUER").ok().filter(|s| !s.is_empty());
    let api_base_url = env::var("API_BASE_URL").ok().filter(|s| !s.is_empty());
    // Ahara API keys reach the API as JWTs from this issuer, bound to the API base URL.
    let key_auth = match (
        env::var("KEY_ISSUER").ok().filter(|s| !s.is_empty()),
        api_base_url.clone(),
    ) {
        (Some(issuer), Some(audience)) => Some(KeyAuth { issuer, audience }),
        _ => None,
    };
    let oauth_meta = match (
        api_base_url,
        env::var("COGNITO_DOMAIN").ok().filter(|s| !s.is_empty()),
        jwt_issuer.clone(),
    ) {
        (Some(api_base_url), Some(cognito_domain), Some(issuer)) => Some(OAuthMetadataConfig {
            api_base_url,
            cognito_domain,
            jwt_issuer: issuer,
        }),
        _ => None,
    };
    // Chat agents sign in by CIMD, so an MCP token's client_id is the agent's
    // metadata URL. The ALB requires aud = this API and the
    // vellum-and-vector app in ahara_apps; this only reads the subject.
    // API key tokens are checked against the key issuer's JWKS and must name this API.
    let mcp_verifier: Option<Arc<dyn JwtVerifier>> = jwt_issuer.clone().map(|iss| {
        let pool = Arc::new(JwksVerifier::new(iss.clone(), Vec::new())) as Arc<dyn JwtVerifier>;
        let mut verifiers = vec![(iss, pool)];
        if let Some(key) = &key_auth {
            let keys = JwksVerifier::new(key.issuer.clone(), vec![key.audience.clone()]);
            verifiers.push((key.issuer.clone(), Arc::new(keys) as Arc<dyn JwtVerifier>));
        }
        Arc::new(ByIssuer::new(verifiers)) as Arc<dyn JwtVerifier>
    });

    let config = HostedConfig {
        db: DbConfig::RdsTls { url },
        site_origin: env::var("SITE_ORIGIN").unwrap_or_else(|_| "https://maps.ahara.io".into()),
        jwt_issuer,
        allowed_client_ids,
        key_auth,
    };
    Ok(HostedService::with_components(
        config,
        files,
        orchestrator,
        oauth_meta,
        mcp_verifier,
    ))
}

fn required(name: &str) -> Result<String, Error> {
    env::var(name).map_err(|_| format!("Missing required environment variable {name}").into())
}
