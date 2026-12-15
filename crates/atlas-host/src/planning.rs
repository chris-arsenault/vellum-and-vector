//! Ask the owning Python host for the next batch while keeping packed data native.
use atlas_generation_v2::geology::{Inputs, Plan};
use serde::Deserialize;
use std::io::{self, Write};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Reply {
    Plan(Plan),
    Error(String),
}

pub fn geology(inputs: Inputs) -> Result<Plan, String> {
    let line =
        serde_json::to_string(&serde_json::json!({"geology":inputs})).map_err(|e| e.to_string())?;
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
