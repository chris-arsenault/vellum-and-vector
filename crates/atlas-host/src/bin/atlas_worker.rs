//! Hosted Atlas generation stage worker Lambda (`provided.al2023`, invoked by Step Functions).
//!
//! Phase 1 establishes native Lambda packaging and the step-execution envelope; Phase 3 wires
//! ADR 0026 `S3ByteStore`, PostGIS publication, and stage-group resumption onto this worker.
#![cfg(not(target_arch = "wasm32"))]

use atlas_map::Id;
use lambda_runtime::{run, service_fn, Error, LambdaEvent};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StageStepEvent {
    job_id: Id,
    #[serde(default)]
    stage_through: usize,
    #[serde(default)]
    target_through: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StageStepResult {
    job_id: Id,
    stage_through: usize,
    target_through: usize,
    done: bool,
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .without_time()
        .init();

    run(service_fn(handle_event)).await
}

async fn handle_event(event: LambdaEvent<StageStepEvent>) -> Result<StageStepResult, Error> {
    let payload = event.payload;
    tracing::info!(
        job_id = %payload.job_id,
        stage_through = payload.stage_through,
        target_through = payload.target_through,
        "Received generation worker step event"
    );
    Ok(StageStepResult {
        job_id: payload.job_id,
        stage_through: payload.stage_through,
        target_through: payload.target_through,
        done: payload.stage_through >= payload.target_through,
    })
}
