//! Publication guard and persisted terrain history.
use super::{uuid, PostgresMaps};
use atlas_map::{Id, MapRef};
use std::io;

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
}
