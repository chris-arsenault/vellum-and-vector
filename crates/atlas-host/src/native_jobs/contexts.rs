use super::Jobs;
use crate::{
    context_files::{self, Cleanup, CleanupFiles},
    context_inventory::{self, Call, Inventory, Target},
};
use atlas_gis::postgres_maps::PostgresMaps;
use serde_json::Value;
use std::{fs, io};

impl Jobs {
    pub fn contexts(&self, call: Call) -> io::Result<Value> {
        let maps = PostgresMaps::connect(&self.settings.database_url)?;
        if matches!(call, Call::Maps) {
            return serde_json::to_value(maps.map_index()?).map_err(Into::into);
        }
        if let Call::Delete(target) = call {
            self.delete_context(target, &maps)?;
        }
        serde_json::to_value(self.inventory(&maps)?).map_err(Into::into)
    }
    fn inventory(&self, maps: &PostgresMaps) -> io::Result<Inventory> {
        let entries = maps.inventory()?;
        let orphans =
            context_files::orphan_assets(&self.settings.assets, &maps.asset_locations()?)?;
        Ok(Inventory {
            maps: entries,
            orphans,
            cleanup: context_files::pending(&self.settings.resources.join(".cleanup"))?,
            problems: Vec::new(),
        })
    }
    fn delete_context(&self, target: Target, maps: &PostgresMaps) -> io::Result<()> {
        let root = self.settings.resources.join(".cleanup");
        let (files, cleanup) = if let Target::Cleanup { id } = target {
            let files = CleanupFiles::new(&root, &id)?;
            let cleanup = files
                .read::<Cleanup>("request.json")?
                .ok_or_else(|| io::Error::other("Cleanup request is missing"))?;
            (files, cleanup)
        } else {
            let selected = match &target {
                Target::Map { id, descendants } => {
                    context_inventory::selected_maps(&maps.inventory()?, *id, *descendants)
                }
                _ => Default::default(),
            };
            let files = CleanupFiles::new(&root, &uuid::Uuid::new_v4().to_string())?;
            let cleanup = Cleanup {
                target,
                maps: selected,
            };
            files.write("request.json", &cleanup)?;
            (files, cleanup)
        };
        for &id in &cleanup.maps {
            maps.delete_map(id)?;
            crate::geology::delete_map(&self.settings.resources.join(".geology"), id)?;
        }
        for orphan in context_files::orphan_assets(&self.settings.assets, &maps.asset_locations()?)?
        {
            context_files::remove_asset(&orphan, &self.settings.assets)?;
        }
        fs::remove_dir_all(files.directory)
    }
}
