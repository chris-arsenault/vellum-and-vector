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

mod domesticates;
#[cfg(test)]
mod tests;
mod tracts;

/// How a tract of land is worked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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

/// Declarative inline facts for each [`LandUse`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct LandUseFacts {
    pub(crate) cultivated: bool,
    pub(crate) clears_woodland: bool,
    pub(crate) kind: &'static str,
    pub(crate) keeps: &'static [Domestic],
    /// Food surplus per rural worker beyond self-feeding.
    pub(crate) yield_over: f64,
}

const LAND_USE_FACTS: [LandUseFacts; 12] = {
    use Domestic::*;
    [
        LandUseFacts {
            cultivated: true,
            clears_woodland: true,
            kind: "fields",
            keeps: &[Grain, Pulse, Draught, Fowl],
            yield_over: 0.58,
        },
        LandUseFacts {
            cultivated: true,
            clears_woodland: true,
            kind: "irrigated-fields",
            keeps: &[Grain, Pulse, Draught, Fowl],
            yield_over: 0.68,
        },
        LandUseFacts {
            cultivated: true,
            clears_woodland: true,
            kind: "terraced-fields",
            keeps: &[Grain, Pulse, Draught, Fowl],
            yield_over: 0.55,
        },
        LandUseFacts {
            cultivated: true,
            clears_woodland: true,
            kind: "flood-fields",
            keeps: &[Grain, Pulse, Draught, Fowl],
            yield_over: 0.65,
        },
        LandUseFacts {
            cultivated: true,
            clears_woodland: true,
            kind: "wet-fields",
            keeps: &[Grain, Pulse, Draught, Fowl],
            yield_over: 0.72,
        },
        LandUseFacts {
            cultivated: true,
            clears_woodland: true,
            kind: "orchards",
            keeps: &[Fruit],
            yield_over: 0.50,
        },
        LandUseFacts {
            cultivated: true,
            clears_woodland: false,
            kind: "fungal-beds",
            keeps: &[Cap],
            yield_over: 0.55,
        },
        LandUseFacts {
            cultivated: false,
            clears_woodland: false,
            kind: "managed-woods",
            keeps: &[],
            yield_over: 0.04,
        },
        LandUseFacts {
            cultivated: false,
            clears_woodland: true,
            kind: "grazing",
            keeps: &[Herd, Draught],
            yield_over: 0.28,
        },
        LandUseFacts {
            cultivated: false,
            clears_woodland: false,
            kind: "summer-grazing",
            keeps: &[Herd, Draught],
            yield_over: 0.22,
        },
        LandUseFacts {
            cultivated: false,
            clears_woodland: false,
            kind: "herding-range",
            keeps: &[Herd, Draught],
            yield_over: 0.20,
        },
        LandUseFacts {
            cultivated: false,
            clears_woodland: false,
            kind: "foraging-grounds",
            keeps: &[],
            yield_over: 0.10,
        },
    ]
};

impl LandUse {
    pub(crate) fn facts(self) -> &'static LandUseFacts {
        &LAND_USE_FACTS[self as usize]
    }

    pub fn cultivated(self) -> bool {
        self.facts().cultivated
    }

    pub fn kind(self) -> &'static str {
        self.facts().kind
    }

    pub(crate) fn keeps(self) -> &'static [Domestic] {
        self.facts().keeps
    }

    pub(crate) fn yield_over(self) -> f64 {
        self.facts().yield_over
    }

    pub(crate) fn clears_woodland(self) -> bool {
        self.facts().clears_woodland
    }
}

/// What a domesticate is to the people who keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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
                    t.use_kind.kind(),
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
