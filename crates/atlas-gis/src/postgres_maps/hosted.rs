//! Hosted multi-user ownership (`map.owners`) and persisted terrain undo (`map.terrain_history`)
//! backed by PostGIS (migrations `002_hosted_workspace.sql`).
use super::{id, uuid, PostgresMaps};
use atlas_map::{Id, MapRef};
use std::{collections::BTreeSet, io};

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
}
