//! Native generation and context-management host for the LAN server.
mod contexts;
use atlas_gis::map_files::MapFiles;
use serde_json::Value;
use std::{io, path::PathBuf, sync::Mutex};

#[derive(Clone)]
pub struct Settings {
    pub database_url: String,
    pub resources: PathBuf,
    pub assets: MapFiles,
}
pub struct Jobs {
    geology: Mutex<crate::geology::Workspace>,
    settings: Settings,
}
impl Jobs {
    pub fn geology(
        &self,
        action: crate::geology::Action,
        store: &mut dyn atlas_gis::map_store::MapAccess,
    ) -> io::Result<Value> {
        self.geology.lock().map_err(poisoned)?.execute(
            action,
            store,
            &self.settings.assets,
            &self.settings.resources.join(".geology"),
        )
    }
    pub fn new(settings: Settings) -> io::Result<Self> {
        std::fs::create_dir_all(&settings.resources)?;
        Ok(Self {
            geology: Mutex::default(),
            settings,
        })
    }
}
fn poisoned<T>(_: std::sync::PoisonError<T>) -> io::Error {
    io::Error::other("Generation workspace lock was poisoned")
}
