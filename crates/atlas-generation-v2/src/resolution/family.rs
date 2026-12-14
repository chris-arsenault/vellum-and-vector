//! The contract a family of features fills in, and the catalogue that names every family.
//!
//! A family says *how*: where its kind occurs, where a member can sit, what a member is, what
//! ground it covers, what parts it has and what it does to the ground around it. It never says
//! *when*. [`super::resolve`] compares the sizes a family reports with what the map notes and
//! draws, and calls the family only for the questions that map answers, so no family tests the
//! scale, scans for finished features or matches them against inherited ones.
use super::container::{
    Body, CarrierAnchor, CourseStretch, Effect, Population, Salience, Sizes, Subject, SubjectSet,
};
use crate::{scale::ScaleContext, spatial::Point, store::ByteStore};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use atlas_map::{Bounds, Geometry, Id};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::sync::Arc;

/// A family of features resolved through [`super::resolve`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum FamilyKey {
    /// Waterfalls, cataracts and rapids on a river's steep stretches.
    Cascades,
    /// Volcanic centres, their calderas, craters and flank vents on a belt.
    Volcanics,
}

/// One family of [`FAMILIES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FamilyFacts {
    #[serde(flatten)]
    pub entry: Entry<FamilyKey>,
    /// What a population of the family counts its budget in.
    pub measure: &'static str,
}

impl FamilyKey {
    pub const ALL: [Self; 2] = [Self::Cascades, Self::Volcanics];

    /// The key under which the family's subjects are stored beside the product that holds them.
    pub fn side_key(self, product_key: &str) -> String {
        format!("{product_key}.{}", self.item().id())
    }
}
impl<D> SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    /// Store a family's set beside the product that holds it. An empty set stores nothing.
    pub fn write_beside(
        &self,
        store: &dyn ByteStore,
        family: FamilyKey,
        product_key: &str,
    ) -> Result<(), String> {
        if !self.is_empty() {
            self.write_to(store, &family.side_key(product_key))?;
        }
        Ok(())
    }

    /// The family's set stored beside a product, or an empty one where none was stored. With a
    /// window, only what reaches into it is loaded.
    pub fn load_beside(
        store: Arc<dyn ByteStore>,
        family: FamilyKey,
        product_key: &str,
        window: Option<Bounds>,
    ) -> Result<Self, String> {
        let key = family.side_key(product_key);
        if store.exists(&key)? {
            Self::load_from(store, key, window)
        } else {
            Ok(Self::default())
        }
    }
}
impl CatalogueKey for FamilyKey {
    type Item = FamilyFacts;
    fn catalogue() -> &'static Catalogue<FamilyFacts> {
        &FAMILIES
    }
}
impl Closed for FamilyKey {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for FamilyFacts {
    type Key = FamilyKey;
    fn entry(&self) -> &Entry<FamilyKey> {
        &self.entry
    }
}

/// Every family of features the library resolves. A new family adds a row here and fills in
/// [`Family`]; storage and the shared lookup follow the row.
pub static FAMILIES: Catalogue<FamilyFacts> = Catalogue {
    id: "featureFamilies",
    name: "Feature families",
    about: "The families of features resolved across map scales by the resolution library.",
    items: &[
        FamilyFacts {
            entry: Entry::new(FamilyKey::Cascades, "Cascades").about(
                "Waterfalls, cataracts and rapids: where a river spends descent beyond what its bed would carry at grade.",
            ),
            measure: "metres of descent beyond grade",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Volcanics, "Volcanics").about(
                "Volcanic centres along a belt's fractures, with their calderas, craters and flank vents.",
            ),
            measure: "square kilometres of ground under edifices",
        },
    ],
};

/// A population a map has evidence for: a stretch, belt or ground where the family's kind occurs
/// and that no coarser map held. The library discounts what an inherited population already
/// covers and counts known individuals on the support into [`Population::claimed`].
#[derive(Clone, Debug)]
pub struct Opening<D> {
    /// The population's identity, the same whenever the same map is made again: derive it from
    /// what causes the population (a reach, a province), never from a map's stored identity.
    pub id: Id,
    pub kind: String,
    pub population: Population,
    /// Where the population lies on a carrier, for one that follows a course.
    pub anchor: CarrierAnchor,
    pub domain: D,
}

/// A search for places a feature could sit.
pub struct Search<'a, D> {
    /// The middle of the search: a member's nominal place, or where a coarser map left it.
    pub at: Point,
    /// How far from the middle the place may be.
    pub within_m: f64,
    /// The population the member is drawn from, for a member no map has yet placed.
    pub population: Option<&'a Subject<D>>,
    /// The individual being settled, for one a coarser map already holds.
    pub individual: Option<&'a Subject<D>>,
}

/// A place a feature could sit, as the family's evidence weighs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub point: Point,
    /// What the place is on: a fraction of a course, a flank of a host body, or open ground.
    pub anchor: CarrierAnchor,
    /// How strongly the evidence favours the place. A family offers plain places as well as
    /// favoured ones, so a feature can always be built somewhere in its search; nought or less
    /// leaves a place out.
    pub weight: f64,
    /// The direction the ground runs at the place — downstream, along the fracture — in radians.
    pub bearing_rad: f64,
}

/// An individual as its family makes it: a member of a population seated on a site, or a part of
/// a whole.
#[derive(Clone, Debug)]
pub struct Member<D> {
    pub kind: String,
    pub at: Point,
    pub geometry: Geometry,
    pub anchor: CarrierAnchor,
    pub stretch: Option<CourseStretch>,
    pub sizes: Sizes,
    pub salience: Salience,
    pub domain: D,
}

/// What a family supplies. Every method answers for one feature on the map the family was built
/// for; the library decides which features to ask about.
pub trait Family {
    /// The family's own typed payload on a subject (ADR 0020).
    type Domain: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static;

    /// The family's row in [`FAMILIES`].
    const KEY: FamilyKey;

    /// The populations this map has evidence for. Evidence is of a stretch or ground where the
    /// kind occurs and of how much, never of a finished feature.
    fn openings(&self, scale: ScaleContext) -> Result<Vec<Opening<Self::Domain>>, String>;

    /// The sizes of a member of `population` that takes `magnitude` of its budget, whatever site
    /// it is later given. A larger magnitude must not give a smaller renown: members come
    /// greatest first, and the library stops walking a population at the first member the map
    /// does not note.
    fn sizes(&self, population: &Subject<Self::Domain>, magnitude: f64) -> Sizes;

    /// The places within the search where a feature could sit, each weighed by the evidence.
    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String>;

    /// The member `id` of `population` that takes `magnitude` of its budget, seated on `site`.
    /// What form it takes is the family's draw, keyed by the member's identity. The form may
    /// make it less notable than [`Family::sizes`] said, or broader; a map that does not note
    /// it as formed, or has no clear ground for it there, does not establish it.
    fn member(
        &self,
        id: Id,
        population: &Subject<Self::Domain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Member<Self::Domain>, String>;

    /// Move an individual a coarser map placed onto the site this map settled it on. The library
    /// has already set its place and its anchor to the site's; the family changes what else
    /// follows the place — its geometry, and its anchor where it spans more than the site.
    fn reseat(&self, individual: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String>;

    /// The ground the individual covers, asked once a map can draw its extent.
    fn body(&self, individual: &Subject<Self::Domain>) -> Result<Option<Body>, String>;

    /// The individual's parts, asked once a map notes a part. Each part is an individual with
    /// sizes of its own, so a finer map gives it a body and parts in turn.
    fn parts(&self, whole: &Subject<Self::Domain>) -> Result<Vec<Member<Self::Domain>>, String>;

    /// What the individual does to the ground around it: each effect's medium, source, reach
    /// and strength.
    fn effects(&self, individual: &Subject<Self::Domain>) -> Result<Vec<Effect>, String>;

    /// The ground one of the individual's effects covers, asked once a map can draw the effect's
    /// reach. It lies within that reach of the effect's source and need not surround it.
    fn outline(
        &self,
        individual: &Subject<Self::Domain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String>;

    /// How much of a population's budget an individual holds that no population's sequence made:
    /// an authored feature, or one a coarser process already built.
    fn cost(&self, individual: &Subject<Self::Domain>) -> f64;
}
