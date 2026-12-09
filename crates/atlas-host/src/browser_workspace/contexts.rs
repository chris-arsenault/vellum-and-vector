use super::{error, BrowserWorkspace, ASSETS, GEOLOGY};
use crate::{
    context_files::{self, Cleanup, CleanupFiles},
    context_inventory::{self, Call, Inventory, Target},
};
use atlas_gis::{
    map_files::MapFiles,
    map_store::{MapEntry, MapStore},
};
use std::{collections::BTreeMap, fs, io, path::Path};
use wasm_bindgen::prelude::*;

const CLEANUP: &str = "/atlas/pending-cleanup";

#[wasm_bindgen]
impl BrowserWorkspace {
    pub fn contexts(&self, request: &str) -> Result<String, JsValue> {
        let call: Call = serde_json::from_str(request).map_err(error)?;
        if matches!(call, Call::Maps) {
            return serde_json::to_string(&self.map_entries(MapStore::map_index).map_err(error)?)
                .map_err(error);
        }
        if let Call::Delete(target) = call {
            self.delete_context(target).map_err(error)?;
        }
        serde_json::to_string(&self.inventory().map_err(error)?).map_err(error)
    }
}
impl BrowserWorkspace {
    fn map_entries(
        &self,
        read: fn(&MapStore) -> io::Result<Vec<MapEntry>>,
    ) -> io::Result<Vec<MapEntry>> {
        let mut maps = BTreeMap::new();
        for entry in read(&self.maps)?.into_iter().chain(read(&self.saved()?)?) {
            maps.insert((entry.reference.map_id, entry.reference.revision), entry);
        }
        Ok(maps.into_values().collect())
    }
    fn inventory(&self) -> io::Result<Inventory> {
        let maps = self.map_entries(MapStore::inventory)?;
        let assets = self
            .maps
            .asset_locations()?
            .into_iter()
            .chain(self.saved()?.asset_locations()?)
            .collect::<Vec<_>>();
        let orphans = context_files::orphan_assets(&MapFiles::new(ASSETS), &assets)?;
        Ok(Inventory {
            maps,
            orphans,
            cleanup: context_files::pending(Path::new(CLEANUP))?,
            problems: Vec::new(),
        })
    }
    fn delete_context(&self, target: Target) -> io::Result<()> {
        let (files, cleanup) = if let Target::Cleanup { id } = target {
            let files = CleanupFiles::new(Path::new(CLEANUP), &id)?;
            let cleanup = files
                .read::<Cleanup>("request.json")?
                .ok_or_else(|| io::Error::other("Cleanup request is missing"))?;
            (files, cleanup)
        } else {
            let selected = match &target {
                Target::Map { id, descendants } => {
                    context_inventory::selected_maps(&self.inventory()?.maps, *id, *descendants)
                }
                _ => Default::default(),
            };
            let files = CleanupFiles::new(Path::new(CLEANUP), &uuid::Uuid::new_v4().to_string())?;
            let cleanup = Cleanup {
                target,
                maps: selected,
            };
            files.write("request.json", &cleanup)?;
            (files, cleanup)
        };
        for &id in &cleanup.maps {
            crate::geology::delete_map(&self.directory.join("geology"), id)?;
            crate::geology::delete_map(Path::new(GEOLOGY), id)?;
            self.saved()?.delete_map(id)?;
            self.maps.delete_map(id)?;
        }
        let inventory = self.inventory()?;
        for orphan in inventory.orphans.iter().filter(|o| o.kind == "asset") {
            context_files::remove_asset(orphan, &MapFiles::new(ASSETS))?;
        }
        fs::remove_dir_all(files.directory)
    }
}
