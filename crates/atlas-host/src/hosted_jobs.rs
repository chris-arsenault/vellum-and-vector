//! Durable serverless generation jobs (Phase 3): Step Functions orchestration,
//! stage-group resumption from published revisions + ADR 0026 [`ByteStore`],
//! and cancellation-safe PostGIS publication commits.

use crate::geology::{
    run_hosted_stage_step, Controls, Edit, HostedJobInit, HostedStageInput, SelectionFraming,
};
use atlas_generation_v2::{
    geology::LocalScale,
    scale::{Geography, Quality},
    store::ByteStore,
};
use atlas_gis::{map_files::MapFiles, postgres_maps::PostgresMaps};
use atlas_map::{Bounds, Id, MapRef, RegionSelection};
use serde::{Deserialize, Serialize};
use std::{
    io,
    sync::{Arc, Mutex},
};
use tokio::runtime::Handle;

/// Request payload accepted by `POST /api/jobs` and stored in `map.jobs.request`.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationJobSpec {
    pub name: String,
    #[serde(default)]
    pub controls: Option<Controls>,
    #[serde(default)]
    pub local: Option<LocalScale>,
    #[serde(default)]
    pub centered_width: Option<f64>,
    #[serde(default)]
    pub framing: SelectionFraming,
    #[serde(default)]
    pub quality: Option<Quality>,
    #[serde(default)]
    pub adaptive: Option<u8>,
    #[serde(default)]
    pub geography: Option<Geography>,
    #[serde(default)]
    pub seed: Option<i32>,
    #[serde(default)]
    pub adopt: Option<MapRef>,
    #[serde(default)]
    pub frame: Option<Bounds>,
    #[serde(default)]
    pub map: Option<MapRef>,
    #[serde(default)]
    pub selection: Option<RegionSelection>,
    #[serde(default)]
    pub edit: Option<serde_json::Value>,
    /// Final process stage group index to reach (`0` = base geology only; `None` = all stages).
    #[serde(default)]
    pub target_through: Option<usize>,
}

struct ParsedJobSpec {
    init: HostedJobInit,
    name: String,
    edit: Option<Edit>,
    target_through: Option<usize>,
}

impl GenerationJobSpec {
    pub fn kind(&self) -> &'static str {
        if self.selection.is_some() {
            "refine"
        } else if self.edit.is_some() {
            "vary"
        } else if self.map.is_some() {
            "advance"
        } else if self.adopt.is_some() {
            "adopt"
        } else {
            "world"
        }
    }

    /// Any existing map ID that must belong to the requesting subject before enqueueing.
    pub fn referenced_map_id(&self) -> Option<Id> {
        self.selection
            .as_ref()
            .map(|s| s.parent.map_id)
            .or_else(|| self.map.as_ref().map(|m| m.map_id))
            .or_else(|| self.adopt.as_ref().map(|a| a.map_id))
    }

    pub fn parent_ref(&self) -> Option<&MapRef> {
        self.selection.as_ref().map(|s| &s.parent)
    }

    fn into_init(self) -> io::Result<ParsedJobSpec> {
        let edit = self
            .edit
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| io::Error::other(format!("Invalid job edit payload: {e}")))?;
        let init = HostedJobInit {
            controls: self.controls,
            local: self.local,
            centered_width: self.centered_width,
            framing: self.framing,
            quality: self.quality,
            adaptive: self.adaptive,
            geography: self.geography,
            seed: self.seed,
            adopt: self.adopt,
            frame: self.frame,
            map: self.map,
            selection: self.selection,
        };
        Ok(ParsedJobSpec {
            init,
            name: self.name,
            edit,
            target_through: self.target_through,
        })
    }
}

/// Timings (milliseconds) recorded per stage-group invocation for observability.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageTimings {
    pub restore: u64,
    pub compute: u64,
    pub publish: u64,
}

/// Input event delivered by Step Functions to `atlas_worker`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageStepEvent {
    pub job_id: Id,
    /// Set by Step Functions `Catch` handler after retries exhaust so `map.jobs` records failure.
    #[serde(default)]
    pub mark_failed: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// Output returned by `atlas_worker` to Step Functions for loop/termination routing.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageStepResult {
    pub job_id: Id,
    pub status: String,
    pub stage_through: i32,
    pub target_through: i32,
    pub done: bool,
    pub published_map_id: Option<Id>,
    pub published_revision: Option<Id>,
    pub timings_ms: StageTimings,
}

/// Executes exactly one stage group of `job_id`, publishing a usable GIS revision and
/// advancing `map.jobs` atomically if the job has not been canceled or superseded.
// Arconis: docs/architecture/subsystems.arconis#item=j_aws_job — Runs a hosted stage group.
pub fn execute_job_step(
    db: &mut PostgresMaps,
    files: &MapFiles,
    byte_store: Arc<dyn ByteStore>,
    job_id: Id,
) -> io::Result<StageStepResult> {
    let Some(job) = db.claim_job_attempt(job_id)? else {
        return terminal_step_result(db, job_id);
    };

    let spec: GenerationJobSpec = serde_json::from_value(job.request.clone())
        .map_err(|e| io::Error::other(format!("Invalid persisted job request: {e}")))?;
    let previous = job.published_ref();
    let parsed = spec.into_init()?;
    // Apply an optional Vary edit only on the first step before any published revision exists.
    let step_edit = if previous.is_none() {
        parsed.edit
    } else {
        None
    };

    let outcome = run_hosted_stage_step(
        db,
        files,
        byte_store,
        HostedStageInput {
            init: parsed.init,
            name: &parsed.name,
            previous: previous.as_ref(),
            edit: step_edit,
            requested_target: parsed.target_through,
            job_id: job.job_id,
            subject: &job.subject,
            attempt: job.attempt,
        },
    )?;

    let timings = StageTimings {
        restore: outcome.restore_ms,
        compute: outcome.compute_ms,
        publish: outcome.publish_ms,
    };
    let done = !outcome.committed || outcome.stage_through >= outcome.total_stages;
    let status = if !outcome.committed {
        "canceled".to_owned()
    } else if done {
        "succeeded".to_owned()
    } else {
        "running".to_owned()
    };

    tracing::info!(
        job_id = %job.job_id,
        attempt = job.attempt,
        stage_through = outcome.stage_through,
        target_through = outcome.total_stages,
        committed = outcome.committed,
        restore_ms = timings.restore,
        compute_ms = timings.compute,
        publish_ms = timings.publish,
        published_map_id = %outcome.published.map_id,
        published_revision = %outcome.published.revision,
        "Completed hosted generation stage group"
    );

    if !outcome.committed {
        let current = db.get_job(job.job_id)?;
        return Ok(StageStepResult {
            job_id: job.job_id,
            status: current
                .as_ref()
                .map_or_else(|| "canceled".into(), |j| j.status.clone()),
            stage_through: current
                .as_ref()
                .map_or(job.stage_through, |j| j.stage_through),
            target_through: current
                .as_ref()
                .map_or(job.target_through, |j| j.target_through),
            done: true,
            published_map_id: current.as_ref().and_then(|j| j.published_map_id),
            published_revision: current.as_ref().and_then(|j| j.published_revision),
            timings_ms: timings,
        });
    }

    Ok(StageStepResult {
        job_id: job.job_id,
        status,
        stage_through: outcome.stage_through as i32,
        target_through: outcome.total_stages as i32,
        done,
        published_map_id: Some(outcome.published.map_id),
        published_revision: Some(outcome.published.revision),
        timings_ms: timings,
    })
}

/// Record a terminal Step Functions failure on `map.jobs` (without overwriting `'canceled'`).
pub fn mark_job_failed(
    db: &PostgresMaps,
    job_id: Id,
    error_message: &str,
) -> io::Result<StageStepResult> {
    if let Some(job) = db.get_job(job_id)? {
        if job.status == "running" || job.status == "queued" {
            db.fail_job(job_id, job.attempt, error_message)?;
        }
    }
    terminal_step_result(db, job_id)
}

fn terminal_step_result(db: &PostgresMaps, job_id: Id) -> io::Result<StageStepResult> {
    let job = db.get_job(job_id)?;
    Ok(StageStepResult {
        job_id,
        status: job
            .as_ref()
            .map_or_else(|| "canceled".into(), |j| j.status.clone()),
        stage_through: job.as_ref().map_or(0, |j| j.stage_through),
        target_through: job.as_ref().map_or(0, |j| j.target_through),
        done: true,
        published_map_id: job.as_ref().and_then(|j| j.published_map_id),
        published_revision: job.as_ref().and_then(|j| j.published_revision),
        timings_ms: StageTimings::default(),
    })
}

/// Orchestration boundary for starting and stopping Step Functions executions from `atlas_api`.
pub trait JobOrchestrator: Send + Sync {
    fn start_execution(&self, job_id: Id) -> io::Result<String>;
    fn stop_execution(&self, execution_arn: &str) -> io::Result<()>;
}

/// AWS Step Functions Standard orchestrator used in production Lambda.
pub struct SfnOrchestrator {
    client: aws_sdk_sfn::Client,
    state_machine_arn: String,
    runtime: Handle,
}

impl SfnOrchestrator {
    pub fn new(client: aws_sdk_sfn::Client, state_machine_arn: String, runtime: Handle) -> Self {
        Self {
            client,
            state_machine_arn,
            runtime,
        }
    }
}

impl JobOrchestrator for SfnOrchestrator {
    fn start_execution(&self, job_id: Id) -> io::Result<String> {
        let input = serde_json::json!({ "jobId": job_id }).to_string();
        let name = format!("job-{job_id}");
        self.runtime.block_on(async {
            let out = self
                .client
                .start_execution()
                .state_machine_arn(&self.state_machine_arn)
                .name(name)
                .input(input)
                .send()
                .await
                .map_err(|e| io::Error::other(format!("Step Functions start_execution: {e}")))?;
            Ok(out.execution_arn().to_owned())
        })
    }

    fn stop_execution(&self, execution_arn: &str) -> io::Result<()> {
        self.runtime.block_on(async {
            self.client
                .stop_execution()
                .execution_arn(execution_arn)
                .cause("Canceled by user")
                .send()
                .await
                .map_err(|e| io::Error::other(format!("Step Functions stop_execution: {e}")))?;
            Ok(())
        })
    }
}

/// In-memory orchestrator recording started and stopped executions for tests.
#[derive(Default)]
pub struct RecordingOrchestrator {
    pub started: Mutex<Vec<Id>>,
    pub stopped: Mutex<Vec<String>>,
}

impl RecordingOrchestrator {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
}

impl JobOrchestrator for RecordingOrchestrator {
    fn start_execution(&self, job_id: Id) -> io::Result<String> {
        self.started
            .lock()
            .map_err(|_| io::Error::other("orchestrator lock poisoned"))?
            .push(job_id);
        Ok(format!(
            "arn:aws:states:us-east-1:000000000000:execution:test:job-{job_id}"
        ))
    }

    fn stop_execution(&self, execution_arn: &str) -> io::Result<()> {
        self.stopped
            .lock()
            .map_err(|_| io::Error::other("orchestrator lock poisoned"))?
            .push(execution_arn.to_owned());
        Ok(())
    }
}
