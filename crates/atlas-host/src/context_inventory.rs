//! Host management metadata. Presentation never receives private payloads or resource handles.
use atlas_gis::map_store::MapEntry;
use atlas_map::MapRef;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub maps: Vec<MapEntry>,
    pub orphans: Vec<Orphan>,
    pub cleanup: Vec<String>,
    pub problems: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Orphan {
    pub kind: String,
    pub id: String,
    pub reference: Option<MapRef>,
    pub problem: Option<String>,
}
#[derive(Deserialize)]
#[serde(tag = "method", content = "request", rename_all = "camelCase")]
pub enum Call {
    Maps,
    List,
    Delete(Target),
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    Map {
        id: atlas_map::Id,
        descendants: bool,
    },
    Orphan {
        orphan: Orphan,
    },
    Cleanup {
        id: String,
    },
}
pub fn selected_maps(
    maps: &[MapEntry],
    id: atlas_map::Id,
    descendants: bool,
) -> BTreeSet<atlas_map::Id> {
    let mut selected = BTreeSet::from([id]);
    if descendants {
        loop {
            let children: Vec<_> = maps
                .iter()
                .filter(|m| {
                    m.parent
                        .as_ref()
                        .is_some_and(|p| selected.contains(&p.map_id))
                })
                .map(|m| m.reference.map_id)
                .collect();
            let before = selected.len();
            selected.extend(children);
            if selected.len() == before {
                break;
            }
        }
    }
    selected
}
