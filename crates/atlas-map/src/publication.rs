//! Map-only publication values, independent of numerical generation storage.
use crate::{HistoryEntry, MapEntity, MapFeature, MapSample};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedAsset {
    pub id: String,
    pub media_type: String,
    pub location: String,
    pub byte_length: u64,
    pub illustration: bool,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct PublicationBatch {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<MapFeature>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<MapSample>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub entities: Vec<MapEntity>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<PublishedAsset>,
    /// Registry columns first used by this batch's features, in the order they first appear.
    /// A map stores each column once; a later batch naming it again changes nothing but may
    /// mark it numeric.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<crate::MapColumn>,
}
