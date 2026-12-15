//! Typed callbacks to the owning Python host. Packed data stays native.
use atlas_generation_v2::{geography::batch, geology, processes::ProcessId};

use serde_json::Value;

#[derive(Clone, Copy)]
pub struct Planner {
    pub geology: geology::Planner,
    pub geography: batch::Planner,
    pub child: fn(&batch::Settings) -> Result<batch::Settings, String>,
    pub controls: fn(ProcessId, Value) -> Result<Value, String>,
}
