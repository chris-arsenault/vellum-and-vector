//! Working land and how places are fed, realized off `Country::survey` and `StationGrid`.
//!
//! - **Domesticates:** Each language family in [`Cultures::languages`] tames everyday
//!   wild species from [`Biota`] whose climate tolerance and form fit its homeland and
//!   living leanings; inherited verbatim on Region refinement.
//! - **Formed single-polygon tracts:** World scale forms bounded contiguous agricultural
//!   and pastoral belts around living settlements via [`crate::forming`]; Region scale
//!   forms per-settlement von Thünen rings (orchards/gardens close in, fields and managed
//!   woods around, pasture/transhumance further, mobile `Range` in nomadic country). Every
//!   [`Tract`] is one connected polygon; `use_at(p)` runs pure-Rust ray-casting.
//! - **Per-tract clearings & unified provisioning:** Each cleared wooded tract emits its
//!   own bounded [`CoverChange`]; [`Provision`] totals come directly from tract areas,
//!   rural densities, and intensities and feed `Economy` directly.
use super::catalogues::{GroundInputs, GroundReader};
use super::peoples::Cultures;
use super::settlements::occupation::{geometry_contains, in_bounds, normalize_point};
use super::settlements::Settlements;
use super::*;
use crate::{
    continents::Continents,
    crafts::Magic,
    ecology::{Biomes, Biota, Cover, CoverChange, NaturalRegions, Wildlife},
    hydrology::WaterNetwork,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};

mod domesticates;
#[cfg(test)]
mod tests;
mod tracts;

/// How a tract of land is worked.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LandUse {
    /// Rain-fed fields.
    Arable,
    /// Fields watered by channels led from rivers.
    Irrigated,
    /// Fields on terraces cut into hillsides.
    Terraced,
    /// Fields sown on ground a river's flood leaves wet.
    FloodRecession,
    /// Fields kept flooded in warm wet lowland.
    WetFields,
    /// Orchards and tended groves.
    Orchard,
    /// Fungal beds in fungal country.
    FungalBeds,
    /// Woods cut and tended for timber and fuel.
    ManagedWood,
    /// Pasture kept near home.
    Pasture,
    /// Upland grazing herds climb to in summer.
    Transhumance,
    /// The range of a moving herding people.
    Range,
    /// Hunting and gathering grounds.
    Foraging,
}

impl LandUse {
    pub const ALL: [Self; 12] = [
        Self::Arable,
        Self::Irrigated,
        Self::Terraced,
        Self::FloodRecession,
        Self::WetFields,
        Self::Orchard,
        Self::FungalBeds,
        Self::ManagedWood,
        Self::Pasture,
        Self::Transhumance,
        Self::Range,
        Self::Foraging,
    ];
}

/// One [`LandUse`] of [`LAND_USES`].
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LandUseFacts {
    #[serde(flatten)]
    pub entry: Entry<LandUse>,
    /// The feature kind a tract of this use is published as.
    pub feature_kind: &'static str,
    pub cultivated: bool,
    pub clears_woodland: bool,
    /// The domesticates a tract of this use keeps.
    pub keeps: &'static [Domestic],
    /// Food surplus per rural worker beyond self-feeding.
    pub yield_over: f64,
}
impl CatalogueItem for LandUseFacts {
    type Key = LandUse;
    fn entry(&self) -> &Entry<LandUse> {
        &self.entry
    }
}
impl CatalogueKey for LandUse {
    type Item = LandUseFacts;
    fn catalogue() -> &'static Catalogue<LandUseFacts> {
        &LAND_USES
    }
}
impl Closed for LandUse {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

const fn land_use(
    entry: Entry<LandUse>,
    feature_kind: &'static str,
    [cultivated, clears_woodland]: [bool; 2],
    keeps: &'static [Domestic],
    yield_over: f64,
) -> LandUseFacts {
    LandUseFacts {
        entry,
        feature_kind,
        cultivated,
        clears_woodland,
        keeps,
        yield_over,
    }
}

/// Fields of grain and pulse, ploughed by draught beasts with fowl about the yards.
const FIELD_KEEPS: &[Domestic] = &[
    Domestic::Grain,
    Domestic::Pulse,
    Domestic::Draught,
    Domestic::Fowl,
];
const HERD_KEEPS: &[Domestic] = &[Domestic::Herd, Domestic::Draught];
/// Sown and planted, its ground cleared.
const TILLED: [bool; 2] = [true, true];
/// Grazed or gathered, its cover kept.
const UNTILLED: [bool; 2] = [false, false];

pub static LAND_USES: Catalogue<LandUseFacts> = Catalogue {
    id: "land-use",
    name: "Land use",
    about: "How a tract of working land is used: whether it is sown, whether its woods are \
            cleared, what it keeps and the food it yields beyond its workers' own.",
    items: &[
        land_use(
            Entry::new(LandUse::Arable, "Fields"),
            "fields",
            TILLED,
            FIELD_KEEPS,
            0.58,
        ),
        land_use(
            Entry::new(LandUse::Irrigated, "Irrigated fields"),
            "irrigated-fields",
            TILLED,
            FIELD_KEEPS,
            0.68,
        ),
        land_use(
            Entry::new(LandUse::Terraced, "Terraced fields"),
            "terraced-fields",
            TILLED,
            FIELD_KEEPS,
            0.55,
        ),
        land_use(
            Entry::new(LandUse::FloodRecession, "Flood fields"),
            "flood-fields",
            TILLED,
            FIELD_KEEPS,
            0.65,
        ),
        land_use(
            Entry::new(LandUse::WetFields, "Wet fields"),
            "wet-fields",
            TILLED,
            FIELD_KEEPS,
            0.72,
        ),
        land_use(
            Entry::new(LandUse::Orchard, "Orchards"),
            "orchards",
            TILLED,
            &[Domestic::Fruit],
            0.50,
        ),
        land_use(
            Entry::new(LandUse::FungalBeds, "Fungal beds"),
            "fungal-beds",
            [true, false],
            &[Domestic::Cap],
            0.55,
        ),
        land_use(
            Entry::new(LandUse::ManagedWood, "Managed woods"),
            "managed-woods",
            UNTILLED,
            &[],
            0.04,
        ),
        land_use(
            Entry::new(LandUse::Pasture, "Grazing"),
            "grazing",
            [false, true],
            HERD_KEEPS,
            0.28,
        ),
        land_use(
            Entry::new(LandUse::Transhumance, "Summer grazing"),
            "summer-grazing",
            UNTILLED,
            HERD_KEEPS,
            0.22,
        ),
        land_use(
            Entry::new(LandUse::Range, "Herding range"),
            "herding-range",
            UNTILLED,
            HERD_KEEPS,
            0.20,
        ),
        land_use(
            Entry::new(LandUse::Foraging, "Foraging grounds"),
            "foraging-grounds",
            UNTILLED,
            &[],
            0.10,
        ),
    ],
};

/// What a domesticate is to the people who keep it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Domestic {
    Grain,
    /// A pulse or root crop.
    Pulse,
    /// A fruit or nut tree.
    Fruit,
    /// A cultivated fungus.
    Cap,
    /// Herd beasts for milk, meat, wool or hides.
    Herd,
    /// A beast of burden or the plough.
    Draught,
    Fowl,
}

/// A tamed kind: the wild species it was bred from, and the language family whose folk
/// tamed it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Domesticate {
    pub id: Id,
    pub wild: Id,
    pub kind: Domestic,
    pub family: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tract {
    pub id: Id,
    pub settlement: Id,
    pub geometry: Geometry,
    pub use_kind: LandUse,
    pub intensity: f64,
    pub access: Point,
    /// The domesticates grown or kept on it.
    #[serde(default)]
    pub crops: Vec<Id>,
}

/// Per-tract spatial and demographic accounting stored alongside [`WorkingLand::tracts`]
/// so `use_at` stays off `StationGrid` and `Economy` reads exact tract areas and workers.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TractMeta {
    pub(crate) bounds: Bounds,
    pub(crate) area_km2: f64,
    pub(crate) rural_folk: f64,
}

/// How a place is fed: what its country grows over what its folk eat, and what its
/// own people eat.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provision {
    pub settlement: Id,
    /// People's worth of food its country grows beyond what its country folk eat.
    pub surplus: f64,
    /// Its own people.
    pub eaters: f64,
    /// Surplus less eaters: below nought, the place lives on food brought in.
    pub balance: f64,
}

/// Off-lattice upstream inputs for [`WorkingLand::generate`]. Zero `Country::survey` or
/// `StationGrid` references.
pub struct WorkingLandInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub outline: &'a Geometry,
    pub detail: Detail,
    pub lineage: Lineage,
    pub terrain: Option<&'a crate::elevation::Terrain>,
    pub continents: &'a Continents,
    pub natural: &'a NaturalRegions,
    pub biomes: Option<&'a Biomes>,
    pub cover: Option<&'a Cover>,
    pub wildlife: Option<&'a Wildlife>,
    pub biota: Option<&'a Biota>,
    pub water: &'a WaterNetwork,
    pub magic: &'a Magic<'a>,
    pub cultures: &'a Cultures,
    pub settlements: &'a Settlements,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkingLand {
    pub tracts: Vec<Tract>,
    #[serde(default)]
    pub clearings: Vec<CoverChange>,
    #[serde(default)]
    pub domesticates: Vec<Domesticate>,
    #[serde(default)]
    pub provisions: Vec<Provision>,
    #[serde(default)]
    pub(crate) tract_meta: Vec<TractMeta>,
    #[serde(default)]
    pub frame: Option<Bounds>,
    #[serde(default)]
    pub wrap: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LandUseControls {
    /// How far from market land is worked, toward one.
    pub extent: f64,
    /// How hard worked land is farmed, toward one.
    pub intensity: f64,
    /// How much herding is favoured over fields, toward one.
    pub pastoral: f64,
    /// How much of the woodland under fields and pasture has been cleared, toward one.
    pub clearing: f64,
    pub protected: Vec<Geometry>,
    pub pins: Vec<Tract>,
}

impl Default for LandUseControls {
    fn default() -> Self {
        Self {
            extent: 0.5,
            intensity: 0.6,
            pastoral: 0.5,
            clearing: 0.5,
            protected: vec![],
            pins: vec![],
        }
    }
}

impl WorkingLand {
    /// How the land at `p` is worked, if it is (pure-Rust ray-casting, zero `StationGrid`).
    pub fn use_at(&self, p: Point) -> Option<LandUse> {
        let p = normalize_point(p, self.frame, self.wrap);
        for (idx, t) in self.tracts.iter().enumerate() {
            if let Some(meta) = self.tract_meta.get(idx) {
                if !in_bounds_wrapped(p, meta.bounds, self.wrap) {
                    continue;
                }
            }
            if contains_wrapped(&t.geometry, p, self.wrap) {
                return Some(t.use_kind);
            }
        }
        None
    }

    pub fn provision(&self, settlement: Id) -> Option<&Provision> {
        self.provisions.iter().find(|p| p.settlement == settlement)
    }

    pub(crate) fn tract_rural_folk(&self, idx: usize) -> f64 {
        self.tract_meta.get(idx).map_or(0., |m| m.rural_folk)
    }

    pub fn features(&self) -> Vec<ProcessFeature> {
        self.tracts
            .iter()
            .map(|t| {
                feature(
                    t.id,
                    "plots",
                    t.use_kind.item().feature_kind,
                    t.geometry.clone(),
                    json!({
                        "use": t.use_kind,
                        "settlement": t.settlement,
                        "intensity": (t.intensity * 100.).round() / 100.,
                        "access": t.access,
                        "crops": t.crops,
                        "provision": self.provision(t.settlement),
                    }),
                )
            })
            .collect()
    }

    pub fn generate(
        inputs: &WorkingLandInputs<'_>,
        seed: u64,
        controls: &LandUseControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.extent,
            controls.intensity,
            controls.pastoral,
            controls.clearing,
        ])?;
        let ground = GroundReader::new(&GroundInputs {
            kernel: inputs.kernel,
            terrain: inputs.terrain,
            natural: inputs.natural,
            biomes: inputs.biomes,
            cover: inputs.cover,
            wildlife: inputs.wildlife,
            magic: inputs.magic,
            water: inputs.water,
        })?;
        let cultures_ix = inputs.cultures.lookup(inputs.kernel)?;
        let draw = Chance::for_seed(seed, "working countryside");

        let domesticates = match parent.filter(|p| !p.domesticates.is_empty()) {
            Some(p) => p.domesticates.clone(),
            None => domesticates::domesticate(inputs, &ground, draw)?,
        };

        let mut out = Self {
            domesticates,
            frame: Some(inputs.frame),
            wrap: inputs.wrap,
            ..Default::default()
        };

        tracts::build_tracts(
            inputs,
            &ground,
            &cultures_ix,
            controls,
            parent,
            seed,
            draw,
            &mut out,
        )?;
        tracts::apply_pins(inputs, controls, &mut out)?;
        tracts::compute_provisions(inputs, controls, &mut out);
        Ok(out)
    }
}

fn in_bounds_wrapped(p: Point, b: Bounds, wrap: Option<f64>) -> bool {
    if in_bounds(p, b) {
        return true;
    }
    if let Some(w) = wrap.filter(|&w| w > 0.) {
        return in_bounds([p[0] - w, p[1]], b) || in_bounds([p[0] + w, p[1]], b);
    }
    false
}

fn contains_wrapped(g: &Geometry, p: Point, wrap: Option<f64>) -> bool {
    if geometry_contains(g, p) {
        return true;
    }
    if let Some(w) = wrap.filter(|&w| w > 0.) {
        return geometry_contains(g, [p[0] - w, p[1]]) || geometry_contains(g, [p[0] + w, p[1]]);
    }
    false
}
