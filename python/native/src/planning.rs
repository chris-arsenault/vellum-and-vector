use atlas_generation_v2::geography::batch;
use atlas_host::planning::Planner;
use pyo3::prelude::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

fn ask<T: DeserializeOwned>(name: &str, inputs: impl Serialize) -> Result<T, String> {
    let payload = serde_json::to_string(&inputs).map_err(|e| e.to_string())?;
    let result = Python::attach(|py| -> PyResult<String> {
        py.import("atlas.generation.planning")?
            .call_method1("dispatch", (name, payload))?
            .extract()
    })
    .map_err(|e| e.to_string())?;
    serde_json::from_str(&result).map_err(|e| e.to_string())
}
#[derive(Deserialize)]
struct Child {
    processes: batch::Settings,
}
#[derive(Deserialize)]
struct Controls {
    controls: Value,
}

pub const HOST: Planner = Planner {
    geology: |inputs| ask("geology", inputs),
    geography: |inputs| ask("geography", inputs),
    child: |processes| {
        Ok(ask::<Child>("child", serde_json::json!({"processes":processes}))?.processes)
    },
    controls: |owner, controls| {
        Ok(ask::<Controls>(
            "controls",
            serde_json::json!({"owner":owner,"controls":controls}),
        )?
        .controls)
    },
};
