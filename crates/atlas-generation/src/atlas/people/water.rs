use crate::field::{landmarks::lifecycle, poi::publication, projection};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

/// What a map publishes and the published records its owners share.
pub struct Publication {
    pub physical: Vec<projection::channels::Channel>,
    pub derived: BTreeSet<String>,
    pub rivers: bool,
    pub lakes: bool,
    pub places: Rc<RefCell<publication::Publication>>,
    pub landmarks: Rc<lifecycle::Operations>,
    pub crossed_features: BTreeSet<atlas_map::Id>,
}
