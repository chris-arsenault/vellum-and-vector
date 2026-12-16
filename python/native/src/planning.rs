use atlas_generation_v2::draft::Planner;
use atlas_generation_v2::geography::batch;
use pyo3::prelude::*;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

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

pub fn child(processes: &batch::Settings) -> Result<batch::Settings, String> {
    Ok(ask::<Child>("child", serde_json::json!({"processes":processes}))?.processes)
}

pub fn planner(kernel: &dyn atlas_map::spatial::SpatialKernel) -> Planner<'_> {
    Planner {
        kernel,
        geology: |inputs| ask("geology", inputs),
        geography: |inputs| ask("geography", inputs),
    }
}
