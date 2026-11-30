//! The features a creator turns on or off for a map: what each needs, which histories a
//! map records as absent without it, and the settings it opens. A feature says nothing
//! about which steps run or in what order; each registered step states its own feature.
mod domain;
mod physical;
use crate::parameters::Values;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Selected {
    pub enabled: bool,
    #[serde(default)]
    pub settings: Values,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration: Option<Values>,
}
// hpc-exempt: feature selection metadata, never numerical field storage.
pub type Selection = BTreeMap<String, Selected>;
#[derive(Clone)]
pub struct Context<'a> {
    pub selection: &'a Selection,
}
impl Context<'_> {
    pub fn enabled(&self, id: &str) -> bool {
        self.selection.get(id).is_some_and(|value| value.enabled)
    }
}
pub struct Feature {
    pub id: &'static str,
    pub domains: &'static [&'static str],
    pub requires: &'static [&'static str],
    pub absent: &'static [&'static str],
    pub parameters: &'static [&'static str],
    /// Settings a process of the feature declares that a map may set for itself. A map
    /// that sets none keeps none, so a process's default stays the process's to change.
    /// A feature lists the ones it opens; a declared setting it does not list is refused.
    pub controls: &'static [crate::parameters::NumericParameter],
}
pub struct Catalogue {
    pub features: Vec<Feature>,
}
impl Default for Catalogue {
    fn default() -> Self {
        Self {
            features: physical::features()
                .into_iter()
                .chain(domain::features())
                .collect(),
        }
    }
}
