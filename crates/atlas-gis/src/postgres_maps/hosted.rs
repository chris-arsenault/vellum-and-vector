//! Hosted multi-user ownership (`map.owners`), durable serverless generation jobs (`map.jobs`),
//! and persisted terrain undo (`map.terrain_history`) backed by PostGIS (`002_hosted_workspace.sql`).
use super::{id, uuid, PostgresMaps};
use atlas_map::{Id, MapRef};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, io};

/// Persisted row from `map.jobs` tracking durable serverless generation progress.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerationJobRecord {
    pub job_id: Id,
    pub subject: String,
    pub map_id: Option<Id>,
    pub parent_map_id: Option<Id>,
    pub parent_revision: Option<Id>,
    pub kind: String,
    pub status: String,
    pub stage_through: i32,
    pub target_through: i32,
    pub published_map_id: Option<Id>,
    pub published_revision: Option<Id>,
    pub execution_arn: Option<String>,
    pub request: Value,
    pub error: Option<String>,
    pub attempt: i32,
}

impl GenerationJobRecord {
    pub fn published_ref(&self) -> Option<MapRef> {
        Some(MapRef {
            map_id: self.published_map_id?,
            revision: self.published_revision?,
        })
    }
}

/// Parameters to insert a new queued generation job into `map.jobs`.
#[derive(Clone, Debug)]
pub struct NewGenerationJob {
    pub job_id: Id,
    pub subject: String,
    pub map_id: Option<Id>,
    pub parent_map_id: Option<Id>,
    pub parent_revision: Option<Id>,
    pub kind: String,
    pub target_through: i32,
    pub request: Value,
}

/// Guard checked atomically inside [`PostgresMaps::finish_for_job`] before advancing `map.heads`.
#[derive(Clone, Debug)]
pub struct JobCommitGuard {
    pub job_id: Id,
    pub subject: String,
    pub attempt: i32,
    pub stage_through: i32,
    pub target_through: i32,
    pub done: bool,
}

/// Availability and monotonic version of a map's persisted terrain undo history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainHistoryStatus {
    pub version: u64,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// A popped undo/redo patch along with the updated history status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoppedTerrainStep {
    pub patch: Vec<u8>,
    pub status: TerrainHistoryStatus,
}

impl PostgresMaps {
    /// Record the authenticated owner of a newly created hosted map.
    pub fn register_owner(&self, map_id: Id, subject: &str) -> io::Result<()> {
        self.execute(
            "INSERT INTO map.owners (map_id, subject) VALUES ($1, $2) ON CONFLICT (map_id) DO NOTHING",
            &[&uuid(map_id), &subject],
        )?;
        Ok(())
    }

    /// Check whether `subject` owns `map_id`.
    pub fn is_owner(&self, map_id: Id, subject: &str) -> io::Result<bool> {
        let rows = self.query(
            "SELECT 1 FROM map.owners WHERE map_id = $1 AND subject = $2",
            &[&uuid(map_id), &subject],
        )?;
        Ok(!rows.is_empty())
    }

    /// Return all map IDs owned by `subject`.
    pub fn owned_map_ids(&self, subject: &str) -> io::Result<BTreeSet<Id>> {
        let rows = self.query(
            "SELECT map_id FROM map.owners WHERE subject = $1",
            &[&subject],
        )?;
        rows.into_iter()
            .map(|r| {
                let raw: uuid::Uuid = r.try_get("map_id").map_err(io::Error::other)?;
                Ok(id(raw))
            })
            .collect()
    }

    /// Remove ownership record when a map is deleted.
    pub fn delete_owner(&self, map_id: Id) -> io::Result<()> {
        self.execute("DELETE FROM map.owners WHERE map_id = $1", &[&uuid(map_id)])?;
        Ok(())
    }

    /// Append a terrain undo step, clearing any previously undone redo branch.
    pub fn push_terrain_step(
        &self,
        reference: &MapRef,
        patch: &[u8],
    ) -> io::Result<TerrainHistoryStatus> {
        self.transaction(|| {
            self.lock(reference.map_id)?;
            let mid = uuid(reference.map_id);
            let rev = uuid(reference.revision);
            self.execute(
                "DELETE FROM map.terrain_history WHERE map_id = $1 AND revision = $2 AND undone = true",
                &[&mid, &rev],
            )?;
            let next_seq: i32 = self
                .query(
                    "SELECT COALESCE(MAX(sequence), 0) + 1 AS next_seq FROM map.terrain_history WHERE map_id = $1 AND revision = $2",
                    &[&mid, &rev],
                )?
                .into_iter()
                .next()
                .ok_or_else(|| io::Error::other("Missing sequence row"))?
                .try_get("next_seq")
                .map_err(io::Error::other)?;
            self.execute(
                "INSERT INTO map.terrain_history (map_id, revision, sequence, undone, patch) VALUES ($1, $2, $3, false, $4)",
                &[&mid, &rev, &next_seq, &patch],
            )?;
            Ok(TerrainHistoryStatus {
                version: next_seq as u64,
                can_undo: true,
                can_redo: false,
            })
        })
    }

    /// Undo or redo one persisted terrain step.
    pub fn pop_terrain_step(
        &self,
        reference: &MapRef,
        redo: bool,
    ) -> io::Result<Option<PoppedTerrainStep>> {
        self.transaction(|| {
            self.lock(reference.map_id)?;
            let mid = uuid(reference.map_id);
            let rev = uuid(reference.revision);
            let sql = if redo {
                "SELECT sequence, patch FROM map.terrain_history WHERE map_id = $1 AND revision = $2 AND undone = true ORDER BY sequence ASC LIMIT 1"
            } else {
                "SELECT sequence, patch FROM map.terrain_history WHERE map_id = $1 AND revision = $2 AND undone = false ORDER BY sequence DESC LIMIT 1"
            };
            let Some(row) = self.query(sql, &[&mid, &rev])?.into_iter().next() else {
                return Ok(None);
            };
            let seq: i32 = row.try_get("sequence").map_err(io::Error::other)?;
            let patch: Vec<u8> = row.try_get("patch").map_err(io::Error::other)?;
            let next_undone = !redo;
            self.execute(
                "UPDATE map.terrain_history SET undone = $4 WHERE map_id = $1 AND revision = $2 AND sequence = $3",
                &[&mid, &rev, &seq, &next_undone],
            )?;
            let status = self.terrain_history_status(reference)?;
            Ok(Some(PoppedTerrainStep { patch, status }))
        })
    }

    /// Current persisted terrain undo/redo availability and monotonic step count.
    pub fn terrain_history_status(&self, reference: &MapRef) -> io::Result<TerrainHistoryStatus> {
        let mid = uuid(reference.map_id);
        let rev = uuid(reference.revision);
        let row = self
            .query(
                "SELECT COUNT(*) FILTER (WHERE undone = false) AS done_cnt, COUNT(*) FILTER (WHERE undone = true) AS undone_cnt, COALESCE(MAX(sequence), 0) AS max_seq FROM map.terrain_history WHERE map_id = $1 AND revision = $2",
                &[&mid, &rev],
            )?
            .into_iter()
            .next()
            .ok_or_else(|| io::Error::other("Missing terrain history status row"))?;
        let done: i64 = row.try_get("done_cnt").map_err(io::Error::other)?;
        let undone: i64 = row.try_get("undone_cnt").map_err(io::Error::other)?;
        let max_seq: i32 = row.try_get("max_seq").map_err(io::Error::other)?;
        // Version changes on every edit, undo, or redo so clients reload the updated raster.
        let version = (max_seq as u64).saturating_mul(2) + (undone as u64);
        Ok(TerrainHistoryStatus {
            version,
            can_undo: done > 0,
            can_redo: undone > 0,
        })
    }

    /// Insert a new queued serverless generation job.
    pub fn create_job(&self, job: &NewGenerationJob) -> io::Result<GenerationJobRecord> {
        let jid = uuid(job.job_id);
        let mid = job.map_id.map(uuid);
        let pmid = job.parent_map_id.map(uuid);
        let prev = job.parent_revision.map(uuid);
        let rows = self.query(
            "INSERT INTO map.jobs (job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, request) \
             VALUES ($1, $2, $3, $4, $5, $6, 'queued', 0, $7, $8) \
             RETURNING job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt",
            &[
                &jid,
                &job.subject,
                &mid,
                &pmid,
                &prev,
                &job.kind,
                &job.target_through,
                &job.request,
            ],
        )?;
        let row = rows
            .into_iter()
            .next()
            .ok_or_else(|| io::Error::other("Missing inserted job row"))?;
        row_to_job(&row)
    }

    /// Fetch a generation job by ID.
    pub fn get_job(&self, job_id: Id) -> io::Result<Option<GenerationJobRecord>> {
        let rows = self.query(
            "SELECT job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt \
             FROM map.jobs WHERE job_id = $1",
            &[&uuid(job_id)],
        )?;
        rows.into_iter().next().map(|r| row_to_job(&r)).transpose()
    }

    /// List recent generation jobs for an authenticated subject.
    pub fn list_jobs_for_subject(
        &self,
        subject: &str,
        limit: i64,
    ) -> io::Result<Vec<GenerationJobRecord>> {
        let rows = self.query(
            "SELECT job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt \
             FROM map.jobs WHERE subject = $1 ORDER BY created_at DESC LIMIT $2",
            &[&subject, &limit],
        )?;
        rows.iter().map(row_to_job).collect()
    }

    /// Record the Step Functions execution ARN for a queued job.
    pub fn set_job_execution_arn(&self, job_id: Id, execution_arn: &str) -> io::Result<()> {
        self.execute(
            "UPDATE map.jobs SET execution_arn = $2, updated_at = now() WHERE job_id = $1",
            &[&uuid(job_id), &execution_arn],
        )?;
        Ok(())
    }

    /// Claim the next worker attempt for `job_id`. Returns `None` if the job is already
    /// terminal (`canceled`, `succeeded`, or `failed`) or missing.
    pub fn claim_job_attempt(&self, job_id: Id) -> io::Result<Option<GenerationJobRecord>> {
        self.transaction(|| {
            let rows = self.query(
                "SELECT job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt \
                 FROM map.jobs WHERE job_id = $1 FOR UPDATE",
                &[&uuid(job_id)],
            )?;
            let Some(row) = rows.into_iter().next() else {
                return Ok(None);
            };
            let current = row_to_job(&row)?;
            if !matches!(current.status.as_str(), "queued" | "running") {
                return Ok(None);
            }
            let updated = self
                .query(
                    "UPDATE map.jobs SET status = 'running', attempt = attempt + 1, error = NULL, updated_at = now() \
                     WHERE job_id = $1 \
                     RETURNING job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt",
                    &[&uuid(job_id)],
                )?
                .into_iter()
                .next()
                .ok_or_else(|| io::Error::other("Missing updated job row"))?;
            Ok(Some(row_to_job(&updated)?))
        })
    }

    /// Mark a job canceled for its owning subject. Does not overwrite a `succeeded` job.
    pub fn cancel_job(&self, job_id: Id, subject: &str) -> io::Result<Option<GenerationJobRecord>> {
        self.transaction(|| {
            let rows = self.query(
                "SELECT job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt \
                 FROM map.jobs WHERE job_id = $1 FOR UPDATE",
                &[&uuid(job_id)],
            )?;
            let Some(row) = rows.into_iter().next() else {
                return Ok(None);
            };
            let current = row_to_job(&row)?;
            if current.subject != subject {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "Job access is denied for this subject",
                ));
            }
            if current.status == "succeeded" || current.status == "canceled" {
                return Ok(Some(current));
            }
            let updated = self
                .query(
                    "UPDATE map.jobs SET status = 'canceled', updated_at = now() \
                     WHERE job_id = $1 \
                     RETURNING job_id, subject, map_id, parent_map_id, parent_revision, kind, status, stage_through, target_through, published_map_id, published_revision, execution_arn, request, error, attempt",
                    &[&uuid(job_id)],
                )?
                .into_iter()
                .next()
                .ok_or_else(|| io::Error::other("Missing canceled job row"))?;
            Ok(Some(row_to_job(&updated)?))
        })
    }

    /// Mark an active worker attempt failed (without overwriting a canceled or newer attempt).
    pub fn fail_job(&self, job_id: Id, attempt: i32, message: &str) -> io::Result<()> {
        self.execute(
            "UPDATE map.jobs SET status = 'failed', error = $3, updated_at = now() \
             WHERE job_id = $1 AND attempt = $2 AND status = 'running'",
            &[&uuid(job_id), &attempt, &message],
        )?;
        Ok(())
    }

    /// Return whether `map_id` has a completed or in-progress hosted generation job.
    pub fn has_generated_job(&self, map_id: Id) -> io::Result<bool> {
        let rows = self.query(
            "SELECT 1 FROM map.jobs WHERE published_map_id = $1 AND status IN ('running', 'succeeded') LIMIT 1",
            &[&uuid(map_id)],
        )?;
        Ok(!rows.is_empty())
    }
}

fn opt_id(row: &postgres::Row, col: &str) -> io::Result<Option<Id>> {
    let raw: Option<uuid::Uuid> = row.try_get(col).map_err(io::Error::other)?;
    Ok(raw.map(id))
}

fn row_to_job(row: &postgres::Row) -> io::Result<GenerationJobRecord> {
    let jid: uuid::Uuid = row.try_get("job_id").map_err(io::Error::other)?;
    Ok(GenerationJobRecord {
        job_id: id(jid),
        subject: row.try_get("subject").map_err(io::Error::other)?,
        map_id: opt_id(row, "map_id")?,
        parent_map_id: opt_id(row, "parent_map_id")?,
        parent_revision: opt_id(row, "parent_revision")?,
        kind: row.try_get("kind").map_err(io::Error::other)?,
        status: row.try_get("status").map_err(io::Error::other)?,
        stage_through: row.try_get("stage_through").map_err(io::Error::other)?,
        target_through: row.try_get("target_through").map_err(io::Error::other)?,
        published_map_id: opt_id(row, "published_map_id")?,
        published_revision: opt_id(row, "published_revision")?,
        execution_arn: row.try_get("execution_arn").map_err(io::Error::other)?,
        request: row.try_get("request").map_err(io::Error::other)?,
        error: row.try_get("error").map_err(io::Error::other)?,
        attempt: row.try_get("attempt").map_err(io::Error::other)?,
    })
}
