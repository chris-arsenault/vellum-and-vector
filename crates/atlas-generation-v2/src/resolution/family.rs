//! Domain contract (`Family`) for progressive geographic resolution (Essay §§02–06), and the
//! [`FAMILIES`] catalogue exposed through the native catalogue binding.
//!
//! A `Family` defines *how* its geographic phenomenon behaves — what aggregate [`Distribution`]s
//! exist, where occurrences [`Family::localize`], how an established subject [`Family::articulate`]s
//! its occupied [`Body`] and physical `Ground` work, how a complex [`Family::decompose`]s into
//! `PartOf` constituents, and what [`Effect`]s it [`Family::effects`] manifests.
//! [`super::resolve`] owns *when* each operation runs against `ScaleContext`.
use super::container::{
    Body, CarrierAnchor, CourseStretch, Distribution, Effect, Radii, Salience, Subject, SubjectSet,
};
use crate::{scale::ScaleContext, spatial::Point, store::ByteStore};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use atlas_map::{Bounds, Geometry, Id};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::sync::Arc;

/// Registered multiscale feature family resolved through [`super::resolve`].
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum FamilyKey {
    /// Cataract systems, waterfalls, divided arms, and rapids localized from river descent.
    Cascades,
    /// Volcanic edifices, calderas, summit craters,seamounts, and fissure vents localized from active belts.
    Volcanics,
    /// Mountain ranges, structural ridge belts, flanking spurs, and hills localized from deformed provinces.
    Orogens,
    /// Caprock tablelands, retreating escarpment rims, detached mesas, and exposed bedrock outcrops.
    Escarpments,
    /// Impact craters, terraced complex astroblemes, central peak uplifts, and eroded ring remnants.
    Impacts,
    /// Coastal shelf islands, barrier islands, oceanic chain islets, and offshore skerries.
    Islands,
    /// Basin lakes, cirque tarns, kettle ponds, oxbow pools, salt pans, and springs.
    Lakes,
    /// Prograding river deltas, tidal estuaries, distributary lobes, and mouth shoals.
    RiverMouths,
    /// Highland ice caps, valley glacier tongues, cirque amphitheatres, and terminal moraines.
    Glaciers,
    /// Soluble-rock subterranean karst drainage, collapse sinkholes, and resurgence cave mouths.
    Karst,
    /// Magical craft anchors, corridors, fissures, barrow mounds, doors, and shrines.
    MagicLoci,
    /// Volatile inter-craft fronts, wild zones, steam fractures, rot halos, and sealed doors.
    CraftMeetings,
    /// Woodland, riparian gallery, wetland, and fungal stands, glade clearings, and dated disturbance scars.
    Stands,
    /// Herd grounds, seasonal migration corridors, coastal and wetland breeding colonies, and apex lairs.
    Fauna,
    /// Mineralized ore veins, alluvial placer bars, closed-basin salt fields, peat bogs, and fishing banks.
    Deposits,
    /// Metropolises, cities, market towns, villages, hamlets, and seasonal camps with settled footprints.
    Settlements,
    /// River and marsh crossings, mountain passes, harbors, raised wetland causeways, and reservoir dams.
    CrossingsAndWorks,
    /// Regional fortresses, temples, academies, mines, quarries, waystations, mills, battlefields, great works, and ruins.
    Landmarks,
}

/// Catalogue facts for one [`FamilyKey`] in [`FAMILIES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FamilyFacts {
    #[serde(flatten)]
    pub entry: Entry<FamilyKey>,
    /// Physical unit in which an aggregate [`Distribution`] measures abundance.
    pub measure: &'static str,
}

impl FamilyKey {
    pub const ALL: [Self; 18] = [
        Self::Cascades,
        Self::Volcanics,
        Self::Orogens,
        Self::Escarpments,
        Self::Impacts,
        Self::Islands,
        Self::Lakes,
        Self::RiverMouths,
        Self::Glaciers,
        Self::Karst,
        Self::MagicLoci,
        Self::CraftMeetings,
        Self::Stands,
        Self::Fauna,
        Self::Deposits,
        Self::Settlements,
        Self::CrossingsAndWorks,
        Self::Landmarks,
    ];

    pub fn side_key(self, product_key: &str) -> String {
        format!("{product_key}.{}", self.item().id())
    }
}

impl<D> SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    pub fn write_beside(
        &self,
        store: &dyn ByteStore,
        family: FamilyKey,
        product_key: &str,
    ) -> Result<(), String> {
        let key = family.side_key(product_key);
        if !self.is_empty() {
            self.write_to(store, &key)?;
        } else if store.exists(&key)? {
            // A product made again under the same key may hold none where it once held some.
            store.delete(&key)?;
        }
        Ok(())
    }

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

/// Catalogue of progressive-resolution feature families.
pub static FAMILIES: Catalogue<FamilyFacts> = Catalogue {
    id: "featureFamilies",
    name: "Feature families",
    about: "Multiscale geographic feature families resolved through crate::resolution.",
    items: &[
        FamilyFacts {
            entry: Entry::new(FamilyKey::Cascades, "Cascades").about(
                "Cataract systems, waterfalls, island-split arms, and rapids localized from river descent beyond grade.",
            ),
            measure: "metres of descent beyond grade",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Volcanics, "Volcanics").about(
                "Volcanic edifices, calderas, summit craters, seamounts, and flank fissure vents localized across active provinces.",
            ),
            measure: "square kilometres of ground under edifices",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Orogens, "Orogens").about(
                "Mountain ranges, folded and fault-block ridge belts, flanking spurs, and hills localized from deformed provinces.",
            ),
            measure: "square kilometres of ground under ranges and hills",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Escarpments, "Escarpments").about(
                "Caprock tablelands, retreating escarpment rims, detached mesas, and exposed bedrock outcrops.",
            ),
            measure: "square kilometres of caprock, scarp, and outcrop ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Impacts, "Impacts").about(
                "Impact craters, terraced complex astroblemes, central peak uplifts, and eroded ring remnants.",
            ),
            measure: "square kilometres of preserved impact-crater ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Islands, "Islands").about(
                "Coastal shelf islands, barrier islands, oceanic chain islets, and offshore skerries.",
            ),
            measure: "square kilometres of offshore island and skerry ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Lakes, "Lakes").about(
                "Basin lakes, cirque tarns, kettle ponds, oxbow pools, salt pans, and groundwater or geothermal springs.",
            ),
            measure: "square kilometres of standing-water and spring catchment",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::RiverMouths, "River mouths").about(
                "Prograding river deltas, tidal estuaries, distributary lobes, and mouth shoals.",
            ),
            measure: "square kilometres of deltaic fan and estuarine funnel",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Glaciers, "Glaciers").about(
                "Highland ice caps, valley glacier tongues, cirque amphitheatres, and terminal moraines.",
            ),
            measure: "square kilometres of glacial ice, cirque, and moraine ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Karst, "Karst").about(
                "Soluble-rock subterranean karst drainage, collapse sinkholes, and resurgence cave mouths.",
            ),
            measure: "square kilometres of subterranean karst drainage",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::MagicLoci, "Magic loci").about(
                "Magical craft anchors, corridors, thermal fissures, rime spires, tide wells, glass veins, barrows, doors, and shrines.",
            ),
            measure: "square kilometres of craft-resonant ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::CraftMeetings, "Craft meetings").about(
                "Volatile inter-craft confluences, wild zones, steam fractures, rot halos, and sealed doors.",
            ),
            measure: "square kilometres of inter-craft strain front",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Stands, "Stands").about(
                "Woodland, riparian gallery, wetland, and fungal stands, interior glade clearings, and dated disturbance scars.",
            ),
            measure: "square kilometres of canopy, wetland, and scar stand ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Fauna, "Fauna").about(
                "Grazing herd grounds, seasonal migration corridors, coastal and wetland breeding colonies, and apex territorial lairs.",
            ),
            measure: "square kilometres of trophic wildlife habitat capacity",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Deposits, "Deposits").about(
                "Mineralized ore veins, alluvial placer gravels, closed-basin salt fields, peat bogs, and continental-shelf fishing banks.",
            ),
            measure: "square kilometres of prospectable mineral, organic, and marine resource ground",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Settlements, "Settlements").about(
                "Metropolises, cities, towns, villages, hamlets, and seasonal camps localized from rural occupation with settled footprints.",
            ),
            measure: "rural and town inhabitants supported by inhabited country",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::CrossingsAndWorks, "Crossings and works").about(
                "Bridges, fords, ferries, mountain passes, harbors, raised wetland causeways, and valley-impounding reservoir dams.",
            ),
            measure: "kilometres of river, marsh, coast, and col crossing frontage",
        },
        FamilyFacts {
            entry: Entry::new(FamilyKey::Landmarks, "Landmarks").about(
                "Fortresses, temples, academies, mines, quarries, waystations, mills, battlefields, great works, and ruins.",
            ),
            measure: "regional civic, extractive, sacred, and defensive site capacity",
        },
    ],
};

/// Aggregate [`Distribution`] evidence discovered on a map (`Potential` / `Distribution`, Essay §02).
#[derive(Clone, Debug)]
pub struct DistributionSpec<D> {
    /// Deterministic lineage identity derived from the physical host (reach, province), never
    /// from a random map storage ID.
    pub id: Id,
    pub kind: String,
    pub distribution: Distribution,
    pub anchor: CarrierAnchor,
    pub domain: D,
}

/// Spatial search context passed to [`Family::sites`] during `Localize` and `Settle`.
pub struct Search<'a, D> {
    pub at: Point,
    pub within_m: f64,
    pub distribution: Option<&'a Subject<D>>,
    pub established: Option<&'a Subject<D>>,
}

impl<D> Search<'_, D> {
    /// How far across the ground being read for a site is: the feature's own extent, or the
    /// spacing its distribution places features at.
    pub fn own_span_m(&self) -> f64 {
        let placed = self.established.map(|s| s.radii.extent_m);
        let spread = || {
            let whole = self.distribution?.roles.distribution.as_ref()?;
            Some(whole.spacing_m)
        };
        placed.or_else(spread).unwrap_or(self.within_m)
    }
}

/// Candidate physical site offered by [`Family::sites`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    pub point: Point,
    pub anchor: CarrierAnchor,
    pub weight: f64,
    pub bearing_rad: f64,
}

/// Newly localized or decomposed `Established` occurrence before `resolve` wraps it into a
/// [`Subject`].
#[derive(Clone, Debug)]
pub struct Occurrence<D> {
    pub kind: String,
    pub at: Point,
    pub geometry: Geometry,
    pub anchor: CarrierAnchor,
    pub stretch: Option<CourseStretch>,
    pub radii: Radii,
    pub salience: Salience,
    pub domain: D,
}

/// Spatial [`Body`] and typed physical `Ground` deformation emitted once when [`super::resolve`]
/// first articulates an `Established` subject (`Articulate`, Essay §04).
pub struct Articulation<G> {
    pub body: Option<Body>,
    pub ground: Vec<G>,
}

impl<G> Articulation<G> {
    pub fn is_empty(&self) -> bool {
        self.body.is_none() && self.ground.is_empty()
    }
}

impl<G> Default for Articulation<G> {
    fn default() -> Self {
        Self {
            body: None,
            ground: Vec::new(),
        }
    }
}

/// Progressive geographic resolution contract implemented by each domain family (Essay §§02–06).
pub trait Family {
    /// Typed domain payload stored on [`Subject::domain`] (ADR 0020).
    type Domain: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static;
    /// Typed physical ground or corridor deformation emitted once upon first articulation.
    type Ground;

    const KEY: FamilyKey;

    /// Aggregate [`Distribution`]s this map has physical evidence for.
    fn distributions(
        &self,
        scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<Self::Domain>>, String>;

    /// Physical [`Radii`] of an occurrence taking `magnitude` of `distribution`.
    fn radii(&self, distribution: &Subject<Self::Domain>, magnitude: f64) -> Radii;

    /// Eligible physical sites within `search`, weighted by local rock/network/course evidence.
    fn sites(&self, search: &Search<'_, Self::Domain>) -> Result<Vec<Site>, String>;

    /// Localize occurrence `id` consuming `magnitude` of `distribution` onto `site` (`Localize`).
    fn localize(
        &self,
        id: Id,
        distribution: &Subject<Self::Domain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<Self::Domain>, String>;

    /// Update derived geometry/domain when an inherited subject settles onto a finer `site`.
    fn settle(&self, subject: &mut Subject<Self::Domain>, site: &Site) -> Result<(), String>;

    /// Articulate local morphological composition, occupied [`Body`], and physical [`Self::Ground`]
    /// deformation (`Articulate`). Called **once** on the first map whose fine mesh resolves
    /// `subject.radii.extent_m`.
    fn articulate(
        &self,
        subject: &mut Subject<Self::Domain>,
    ) -> Result<Articulation<Self::Ground>, String>;

    /// Decompose an established complex into addressable `PartOf` constituents (`Decompose`).
    /// Called once a map's base sampling lattice resolves `subject.radii.constituent_m`.
    fn decompose(
        &self,
        whole: &Subject<Self::Domain>,
    ) -> Result<Vec<Occurrence<Self::Domain>>, String>;

    /// Manifest cross-process environmental effects (`Manifest`: `Heat`, `Spray`).
    fn effects(&self, subject: &Subject<Self::Domain>) -> Result<Vec<Effect>, String>;

    /// Articulate an effect's non-circular footprint outline once `effect.reach_m` resolves.
    fn effect_footprint(
        &self,
        subject: &Subject<Self::Domain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String>;

    /// Aggregate budget already accounted for by an existing or authored `Established` subject.
    fn accounted_budget(&self, subject: &Subject<Self::Domain>) -> f64;
}
