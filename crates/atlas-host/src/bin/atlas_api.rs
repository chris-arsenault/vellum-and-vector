//! Hosted Atlas HTTP API Lambda (`provided.al2023`, behind the shared Ahara ALB).
//!
//! Phase 1 establishes native Lambda packaging and health reporting; Phase 2 mounts the
//! async PostGIS, S3 range-read asset, and authoring endpoints on this entry point.
#![cfg(not(target_arch = "wasm32"))]

use lambda_http::{run, service_fn, Body, Error, Request, Response};

#[tokio::main]
async fn main() -> Result<(), Error> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .without_time()
        .init();

    run(service_fn(handle_request)).await
}

async fn handle_request(request: Request) -> Result<Response<Body>, Error> {
    match (request.method().as_str(), request.uri().path()) {
        ("GET" | "HEAD", "/health") => Ok(Response::builder()
            .status(200)
            .header("Content-Type", "text/plain; charset=utf-8")
            .body(Body::Text("ok".to_string()))?),
        _ => Ok(Response::builder()
            .status(404)
            .header("Content-Type", "application/json")
            .body(Body::Text(r#"{"message":"Not found"}"#.to_string()))?),
    }
}
