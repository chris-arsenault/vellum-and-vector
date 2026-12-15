//! Typed callbacks to the owning Python host. Packed data stays native.
use atlas_generation_v2::{geography::batch, geology, processes::ProcessId};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Write};

#[derive(Clone, Copy)]
pub struct Planner {
    pub geology: geology::Planner,
    pub geography: batch::Planner,
    pub child: fn(&batch::Settings) -> Result<batch::Settings, String>,
    pub controls: fn(ProcessId, Value) -> Result<Value, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Reply<T> {
    Plan(T),
    Error(String),
}

fn ask<T: DeserializeOwned>(name: &str, inputs: impl Serialize) -> Result<T, String> {
    let line = serde_json::to_string(&std::collections::BTreeMap::from([(name, inputs)]))
        .map_err(|e| e.to_string())?;
    {
        let mut output = io::stdout().lock();
        writeln!(output, "{line}")
            .and_then(|()| output.flush())
            .map_err(|e| e.to_string())?;
    }
    let mut response = String::new();
    io::stdin()
        .read_line(&mut response)
        .map_err(|e| e.to_string())?;
    match serde_json::from_str(&response).map_err(|e| e.to_string())? {
        Reply::Plan(plan) => Ok(plan),
        Reply::Error(message) => Err(message),
    }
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
