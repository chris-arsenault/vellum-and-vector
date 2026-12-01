//! Browser application ownership: working views, retained job results and explicit saves.
use crate::{browser_job::BrowserJob, local_inputs::LocalInputs};
use atlas_gis::{
    map_files::MapFiles,
    map_protocol::{EditingCall, LibraryCall, NavigationCall, ReadCall},
    map_store::{codec, MapAccess, MapStore},
    sql::Database,
};
use atlas_map::MapRef;
use std::{cell::RefCell, collections::BTreeSet, io, path::PathBuf, rc::Rc};
use wasm_bindgen::prelude::*;

const SAVED_MAPS: &str = "/atlas/maps.sqlite";
const SAVED_INPUTS: &str = "/atlas/inputs.sqlite";
const RESOURCES: &str = "/atlas/generation-resources";
const ASSETS: &str = "/atlas/map-assets";
const GEOLOGY: &str = "/atlas/geology";
pub(crate) const JOBS: &str = "/atlas/generation-jobs";
mod contexts;
mod jobs;

#[wasm_bindgen]
pub struct BrowserWorkspace {
    geology: RefCell<crate::geology::Workspace>,
    maps: MapStore,
    directory: PathBuf,
    map_path: String,
    input_path: String,
    running: Rc<RefCell<BTreeSet<String>>>,
}
#[wasm_bindgen]
impl BrowserWorkspace {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<BrowserWorkspace, JsValue> {
        let directory = PathBuf::from(format!("/tmp/atlas-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).map_err(error)?;
        let map_path = directory.join("maps.sqlite").to_string_lossy().into_owned();
        let input_path = directory
            .join("inputs.sqlite")
            .to_string_lossy()
            .into_owned();
        let maps = MapStore::open_database(Rc::new(Database::open(&map_path).map_err(error)?))
            .map_err(error)?;
        MapFiles::new(ASSETS).ensure_directory().map_err(error)?;
        Ok(Self {
            geology: RefCell::default(),
            maps,
            directory,
            map_path,
            input_path,
            running: Default::default(),
        })
    }
    pub fn read(&self, request: &str) -> Result<Vec<u8>, JsValue> {
        let call: ReadCall = serde_json::from_str(request).map_err(error)?;
        self.ensure(call.reference()).map_err(error)?;
        // A building's outside context reads its parent map, which a reload may not have
        // copied into the working catalog yet.
        if let ReadCall::Site((reference,)) | ReadCall::Connections(reference, _) = &call {
            if let Some(parent) = self.maps.access().open(reference).map_err(error)?.parent {
                self.ensure(&parent).map_err(error)?;
            }
        }
        if let ReadCall::Source(reference, id) = call {
            let asset = self.maps.access().asset(&reference, &id).map_err(error)?;
            MapFiles::new(ASSETS).path(&asset.location).map_err(error)?;
            return codec::encode(&serde_json::json!({
                "mediaType": asset.media_type,
                "path": ["map-assets", asset.location],
            }))
            .map_err(error);
        }
        call.execute(self.maps.access(), &MapFiles::new(ASSETS))
            .map_err(error)
    }
    pub async fn navigate(&self, request: &str) -> Result<Vec<u8>, JsValue> {
        let call: NavigationCall = serde_json::from_str(request).map_err(error)?;
        self.ensure(call.reference()).map_err(error)?;
        call.execute(self.maps.access(), &MapFiles::new(ASSETS))
            .await
            .map_err(error)
    }
    /// Real-scale authoring writes the working catalog; **Save map** keeps it across reloads.
    pub fn edit(&self, request: &str) -> Result<Vec<u8>, JsValue> {
        let value: serde_json::Value = serde_json::from_str(request).map_err(error)?;
        if value["method"] == "geology" {
            let action: crate::geology::Action =
                serde_json::from_value(value["args"][0].clone()).map_err(error)?;
            let working = self.directory.join("geology");
            if let crate::geology::Action::Available { map } = &action {
                crate::geology::copy_saved(std::path::Path::new(GEOLOGY), &working, map)
                    .map_err(error)?;
            }
            if let crate::geology::Action::Estimate { adopt: Some(r), .. } = &action {
                self.ensure(r).map_err(error)?;
            }
            if let crate::geology::Action::Estimate {
                selection: Some(s), ..
            } = &action
            {
                self.ensure(&s.parent).map_err(error)?;
                crate::geology::copy_saved(std::path::Path::new(GEOLOGY), &working, &s.parent)
                    .map_err(error)?;
            }
            if let crate::geology::Action::Start {
                map,
                selection,
                adopt,
                ..
            } = &action
            {
                if let Some(r) = map
                    .as_ref()
                    .or(adopt.as_ref())
                    .or_else(|| selection.as_ref().map(|s| &s.parent))
                {
                    self.ensure(r).map_err(error)?;
                    crate::geology::copy_saved(std::path::Path::new(GEOLOGY), &working, r)
                        .map_err(error)?;
                }
            }
            let reply = self
                .geology
                .borrow_mut()
                .execute(
                    action,
                    &mut self.maps.clone(),
                    &MapFiles::new(ASSETS),
                    &working,
                )
                .map_err(error)?;
            return codec::encode(&reply).map_err(error);
        }
        if let Some(call) = crate::structure_maps::StructureCall::parse(request) {
            self.ensure(call.reference()).map_err(error)?;
            let mut maps = self.maps.clone();
            let opened = call
                .execute(&mut maps, &MapFiles::new(ASSETS))
                .map_err(error)?;
            return codec::encode(&opened).map_err(error);
        }
        if let Some(call) = crate::authored_maps::AuthoredCall::parse(request) {
            if let Some(reference) = call.reference() {
                self.ensure(reference).map_err(error)?;
            }
            let mut maps = self.maps.clone();
            let result = call
                .execute(
                    &mut maps,
                    &MapFiles::new(ASSETS),
                    crate::authored_terrain::history(),
                )
                .map_err(error)?;
            return codec::encode(&result).map_err(error);
        }
        let call: EditingCall = serde_json::from_str(request).map_err(error)?;
        self.ensure(call.reference()).map_err(error)?;
        crate::authored_maps::edit(
            call,
            self.maps.edits(),
            &MapFiles::new(ASSETS),
            &crate::town_names::AtlasNames,
            crate::authored_terrain::history(),
        )
        .map_err(error)
    }
    pub fn library(&self, request: &str) -> Result<Vec<u8>, JsValue> {
        let call: LibraryCall = serde_json::from_str(request).map_err(error)?;
        self.library_call(call).map_err(error)
    }
    /// Private inputs are opened only for generation or explicit retention, never map reads.
    pub fn job(&self, reference: Option<String>) -> Result<BrowserJob, JsValue> {
        if let Some(reference) = reference {
            let reference: MapRef = serde_json::from_str(&reference).map_err(error)?;
            self.ensure(&reference).map_err(error)?;
            self.ensure_inputs(&reference).map_err(error)?;
        }
        let directory = self.directory.join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&directory).map_err(error)?;
        BrowserJob::new(
            &self.input_path,
            &directory.join("records.sqlite").to_string_lossy(),
            &self.maps,
            RESOURCES,
            ASSETS,
            &directory.to_string_lossy(),
        )
    }
}
impl BrowserWorkspace {
    fn saved(&self) -> io::Result<MapStore> {
        MapStore::open_database(Rc::new(Database::open(SAVED_MAPS)?))
    }
    fn ensure(&self, reference: &MapRef) -> io::Result<()> {
        if !self.maps.contains(reference)? {
            let saved = self.saved()?;
            saved.open(reference)?;
            self.maps.copy_from(SAVED_MAPS, reference)?;
        }
        Ok(())
    }
    fn library_call(&self, call: LibraryCall) -> io::Result<Vec<u8>> {
        let saved = self.saved()?;
        match call {
            LibraryCall::Save((request,)) => {
                self.ensure(&request.reference)?;
                let references = self.maps.save_references(&request)?;
                for reference in &references {
                    // A GIS-only imported map can be saved without private inputs.
                    self.copy_available_inputs(reference)?;
                    crate::geology::copy_saved(
                        &self.directory.join("geology"),
                        std::path::Path::new(GEOLOGY),
                        reference,
                    )?;
                }
                if std::path::Path::new(&self.input_path).exists() {
                    let inputs = LocalInputs::open(Rc::new(Database::open(SAVED_INPUTS)?))?;
                    inputs.copy_from(&self.input_path, &references)?;
                }
                codec::encode(&saved.save_from(&self.map_path, request, now())?)
            }
            LibraryCall::Open((id,)) => {
                let document = saved.open_saved(id)?;
                self.maps
                    .copy_from(SAVED_MAPS, &document.summary.reference)?;
                codec::encode(&document)
            }
            LibraryCall::Related((reference,)) => {
                self.ensure(&reference)?;
                codec::encode(&self.maps.related_with(SAVED_MAPS, &reference)?)
            }
            other => other.execute(saved.access(), now()),
        }
    }
}
impl Drop for BrowserWorkspace {
    fn drop(&mut self) {
        // Working catalogs are temporary. Immutable resource bytes live independently.
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
fn now() -> String {
    js_sys::Date::new_0().to_iso_string().into()
}
fn error(value: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&value.to_string()).into()
}
