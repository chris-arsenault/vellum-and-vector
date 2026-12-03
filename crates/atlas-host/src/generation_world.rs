//! New private worlds use the same domain vocabulary on native and WASM hosts.
use crate::{
    generation_document::Document,
    numerical_resource::{FieldScope, Scope},
};
use atlas_generation::{
    atlas::configuration::{defaults, Settings},
    identity::semantic_id,
    publication::layers,
};
use atlas_map::{regions::rectangle, Bounds};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::io;

/// A fresh random identity for a new world, map or job.
pub fn random_id() -> atlas_map::Id {
    atlas_map::Id::from_bytes(*uuid::Uuid::new_v4().as_bytes())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateWorld {
    pub id: atlas_map::Id,
    pub name: String,
    pub seed: i32,
    pub width: f64,
    pub height: f64,
    pub settings: Option<Settings>,
    pub boundary_mode: Option<String>,
}
impl CreateWorld {
    pub fn create(self) -> io::Result<Document> {
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width <= 0.0
            || self.height <= 0.0
        {
            return Err(io::Error::other(
                "World dimensions must be positive finite metres",
            ));
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err(io::Error::other("World needs a name"));
        }
        let root = semantic_id(self.id, "area", "root");
        let boundary = self.boundary_mode.as_deref().unwrap_or("none");
        if !["none", "cylinder", "ocean"].contains(&boundary) {
            return Err(io::Error::other("Unknown world boundary"));
        }
        let footprint = rectangle(Bounds(0.0, 0.0, self.width, self.height));
        let reference = semantic_id(self.id, "reference", "world");
        let layers = layers::historical_layers();
        let mut settings = self.settings.map_or_else(defaults::settings, Ok)?;
        settings.normalize()?;
        // The world's records are named from its seed, never from the identity it is
        // stored under: the same seed makes the same world again.
        let lineage = atlas_generation::identity::Lineage::of_world(self.seed).world;
        let world = json!({
            "id":self.id, "lineage":lineage, "name":name, "seed":self.seed, "version":1, "owner":"creator",
            "reference":{"id":reference, "domain":footprint, "topology":"planar", "boundaryMode":boundary,
                "units":"metre", "axes":"east,north,up", "verticalDatum":"Sea level", "precision":0.000001, "version":1},
            "areas":{root.to_string():{"id":root, "name":name, "parentId":null, "profile":"world", "footprint":footprint,
                "frame":{"origin":{"x":0,"y":0,"z":0},"rotation":0,"metresPerUnit":1,"floor":null},
                "spaceId":self.id, "version":1, "traits":[], "localTraits":[], "layers":{}, "boundary":null,
                "templateId":null,"templateInstanceId":null,"recipeJobId":null,"contextFeatureId":null,"context":"landscape"}},
            "layers":layers, "features":{}, "featureCount":0, "fields":[], "entities":{}, "templates":{},
            "magic":[], "landmarks":[], "magicSystems":settings.magic_systems, "confluences":settings.confluences,
            "epochs":settings.epochs, "humanEras":settings.human_eras, "views":[], "generations":[],
        });
        let revisions: Vec<_> = std::iter::once(("area", root.to_string()))
            .chain(layers.keys().map(|id| ("layer", id.clone())))
            .map(|(kind, id)| json!({"kind":kind,"id":id,"revisionId":id,"version":1}))
            .collect();
        let identities: Map<_, _> = revisions
            .iter()
            .map(|r| (r["id"].as_str().unwrap().into(), r["kind"].clone()))
            .collect();
        Ok(Document {
            world,
            scope: FieldScope {
                located: Scope {
                    world_id: self.id,
                    area_id: root,
                    space_id: self.id,
                },
                footprint,
                crs_id: reference,
                resolution: None,
                revision: 1,
                time: "present".into(),
            },
            coverage: Vec::new(),
            field_patches: Vec::new(),
            metadata: Map::from_iter([
                ("resources".into(), json!([])),
                ("revisions".into(), json!(revisions)),
                ("identities".into(), Value::Object(identities)),
            ]),
        })
    }
}
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen)]
pub fn generation_defaults() -> String {
    defaults::JSON.into()
}
