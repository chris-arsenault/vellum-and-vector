//! Temporary single-stage interface to the native generator and publication transaction.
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
use serde::Deserialize;
use std::{io, sync::Arc};

/// Request payload accepted by `POST /api/jobs` and stored in `map.jobs.request`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerationJobSpec {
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

/// Private stage inputs resolved from a claimed job and its retained checkpoint.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClaimedStage {
    job_id: Id,
    subject: String,
    attempt: i32,
    previous: Option<MapRef>,
    next_through: Option<usize>,
    request: GenerationJobSpec,
}

impl ClaimedStage {
    pub fn run(
        self,
        db: &mut PostgresMaps,
        files: &MapFiles,
        byte_store: Arc<dyn ByteStore>,
    ) -> io::Result<()> {
        let spec = self.request.into_init()?;
        let outcome = run_hosted_stage_step(
            db,
            files,
            byte_store,
            HostedStageInput {
                job_id: self.job_id,
                subject: &self.subject,
                attempt: self.attempt,
                previous: self.previous.as_ref(),
                next_through: self.next_through,
                init: spec.init,
                name: &spec.name,
                edit: spec.edit,
                requested_target: spec.target_through,
            },
        )?;
        serde_json::to_writer(io::stdout().lock(), &outcome).map_err(io::Error::other)
    }
}
