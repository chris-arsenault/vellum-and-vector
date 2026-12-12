//! Political powers and the ground they hold, realized off `Country::survey` and
//! `StationGrid` via [`crate::forming`] and [`WorldChronicle`].
//!
//! - **Distinct forms, distinct mechanics:** [`FormFacts`] defines each polity form's
//!   base reach, territorial area budget, maritime tolerance, Veil-door enclave reach,
//!   seat-sharing rule, and authority/military character. A `Confederacy` shares fronts
//!   across multiple peer council seats; a `Khanate` sweeps herding range while holding
//!   settled ploughland lightly; a `TempleDomain` projects across faithful ground;
//!   `CityState`s hold compact coastal hinterlands and federate into maritime `League`s.
//! - **Chronicle continuity & unheld wilds:** living realms, capitals, rivalries,
//!   contested keeps, and fallen predecessors come from [`WorldChronicle`]; borders follow
//!   geography and leave sparse/dangerous country unheld (`holder(p) == None`) while
//!   cultures cross political lines freely.
//! - **Resolution-independent diplomacy & Region inheritance:** rivalries rest on km²
//!   claim-territory overlap and chronicle flashpoints; alliances rest on shared faith
//!   and real trade value; Region refinement clips and refines parent polities without
//!   dropping border-crossing powers and emits every `"hold"` feature at its settlement's
//!   actual coordinates.
use super::catalogues::Mode;
use super::catalogues::{GroundInputs, GroundReader};
use super::chronicle::{PlaceStatus, PolityRelation, WorldChronicle};
use super::livelihood::{Economy, Good};
use super::peoples::{Cultures, FolkRank, Governance, Pattern, Ways};
use super::provisioning::{LandUse, WorkingLand};
use super::settlements::occupation::{geometry_contains, in_bounds, normalize_point};
use super::settlements::{Order, Settlement, SettlementRole, Settlements};
use super::*;
use crate::{
    continents::Continents,
    crafts::Magic,
    ecology::{Biomes, Cover, NaturalRegions, Wildlife},
    hydrology::WaterNetwork,
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};

mod diplomacy;
mod seats;
mod territory;
#[cfg(test)]
mod tests;

/// World-scale working mesh floor (m) for `forming::form_by_seed` on continental maps.
const REALM_WORLD_MESH_FLOOR_M: f64 = 22_000.;
/// Region-scale working mesh floor (m) for finer regional clipping and borders.
const REALM_REGION_MESH_FLOOR_M: f64 = 4_000.;
/// World-fixed `forming` pace and edge-warp swells for political boundaries.
const REALM_PACE_STRENGTH: f64 = 0.42;
const REALM_PACE_SCALE_M: f64 = 165_000.;
const REALM_WARP_STRENGTH_M: f64 = 38_000.;
const REALM_WARP_SCALE_M: f64 = 145_000.;
/// Physical barrier tolls (m) paid by advancing political fronts.
const REALM_CREST_TOLL_M: f64 = 210_000.;
const REALM_UPLAND_TOLL_M: f64 = 72_000.;
const REALM_RIVER_TOLL_M: f64 = 145_000.;
const REALM_REGION_TOLL_M: f64 = 46_000.;
const REALM_ARID_TOLL_M: f64 = 125_000.;
/// Maximum distance (m) from a Veil tear for a seat to project a paired-door enclave.
const DOOR_ENCLAVE_ACCESS_M: f64 = 40_000.;
/// Maximum snap distance (m) when matching a settlement on a refined coast/river bank
/// to an adjacent polity territory.
const HOLD_SNAP_M: f64 = 28_000.;

/// The form a political power takes.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PolityForm")]
pub enum Form {
    Kingdom,
    /// Towns ruled together by a delegate council, sharing land across peer seats.
    Confederacy,
    CityState,
    /// Merchant cities joined along maritime/river trade corridors.
    League,
    /// Holy ground ruled from a temple or sanctuary.
    TempleDomain,
    Khanate,
    Chiefdom,
}

/// Typed political relationship between two polities (or to a fallen chronicle power).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Relation {
    Rival,
    Ally,
    /// Pays tribute to the other.
    Tributary,
    /// Belongs to the other (a maritime/merchant league).
    Member,
    /// Living successor claiming the heritage of a fallen chronicle realm.
    SuccessorOf,
}

impl Form {
    pub const ALL: [Self; 7] = [
        Self::Kingdom,
        Self::Confederacy,
        Self::CityState,
        Self::League,
        Self::TempleDomain,
        Self::Khanate,
        Self::Chiefdom,
    ];
}

/// One political [`Form`] of [`FORMS`]: its spatial projection, enclave capability,
/// institutional and military character, and the seat it rules from.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FormFacts {
    #[serde(flatten)]
    pub entry: Entry<Form>,
    /// Metres of travel a 100k-person seat projects at default centralization (`0.55`).
    pub reach_m: f64,
    /// Nominal held territory budget (km²) for a 100k-person seat at default centralization.
    pub budget_km2: f64,
    /// Multiplier applied to coastal/harbour favour (`> 1` favours maritime shores).
    pub maritime_favour: f64,
    /// Reach fraction projected through a paired Veil door into an enclave.
    pub enclave_ratio: f64,
    /// Upper clamp on population strength scaling.
    pub max_strength: f64,
    /// Whether peer towns launch territorial fronts together under one polity.
    pub multi_seat: bool,
    /// Institutional basis of authority.
    pub authority: &'static str,
    /// Military / enforcement organization.
    pub levy: &'static str,
    /// The title of the seat the power rules from, shown on its palace.
    pub palace_title: &'static str,
    /// What the seat is, as its palace's purpose records it.
    pub palace_purpose: &'static str,
}
impl CatalogueItem for FormFacts {
    type Key = Form;
    fn entry(&self) -> &Entry<Form> {
        &self.entry
    }
}
impl CatalogueKey for Form {
    type Item = FormFacts;
    fn catalogue() -> &'static Catalogue<FormFacts> {
        &FORMS
    }
}
impl Closed for Form {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static FORMS: Catalogue<FormFacts> = Catalogue {
    id: "polity-form",
    name: "Polity forms",
    about: "The forms a political power takes: how far a seat projects, the ground it may \
            hold, how it treats shores and Veil doors, and how it rules and fights.",
    items: &[
        FormFacts {
            entry: Entry::new(Form::Kingdom, "Kingdom"),
            reach_m: 420_000.,
            budget_km2: 260_000.,
            maritime_favour: 1.0,
            enclave_ratio: 0.45,
            max_strength: 2.4,
            multi_seat: false,
            authority: "hereditary crown and landed lords",
            levy: "lordly knights and peasant levies",
            palace_title: "Palace",
            palace_purpose: "the royal palace",
        },
        FormFacts {
            entry: Entry::new(Form::Confederacy, "Confederacy").about(
                "Towns ruled together by a delegate council, sharing land across peer seats.",
            ),
            reach_m: 260_000.,
            budget_km2: 120_000.,
            maritime_favour: 1.05,
            enclave_ratio: 0.35,
            max_strength: 1.8,
            multi_seat: true,
            authority: "delegate council of peer towns",
            levy: "town militia and elected wardens",
            palace_title: "Council Hall",
            palace_purpose: "the council hall where the towns' delegates meet",
        },
        FormFacts {
            entry: Entry::new(Form::CityState, "City-state"),
            reach_m: 115_000.,
            budget_km2: 36_000.,
            maritime_favour: 1.25,
            enclave_ratio: 0.45,
            max_strength: 1.25,
            multi_seat: false,
            authority: "merchant guild and chartered magistrates",
            levy: "city guard and contracted ships",
            palace_title: "Merchants' Hall",
            palace_purpose: "the merchants' hall of the city's rulers",
        },
        FormFacts {
            entry: Entry::new(Form::League, "League")
                .about("Merchant cities joined along maritime and river trade corridors."),
            reach_m: 125_000.,
            budget_km2: 42_000.,
            maritime_favour: 1.35,
            enclave_ratio: 0.50,
            max_strength: 1.4,
            multi_seat: false,
            authority: "federated council of allied trade ports",
            levy: "allied merchant fleet and harbour garrisons",
            palace_title: "Merchants' Hall",
            palace_purpose: "the merchants' hall of the city's rulers",
        },
        FormFacts {
            entry: Entry::new(Form::TempleDomain, "Temple domain")
                .about("Holy ground ruled from a temple or sanctuary."),
            reach_m: 380_000.,
            budget_km2: 210_000.,
            maritime_favour: 0.95,
            enclave_ratio: 0.45,
            max_strength: 2.2,
            multi_seat: false,
            authority: "vowed temple hierarchy and sacred law",
            levy: "vowed military order and temple guard",
            palace_title: "Temple Court",
            palace_purpose: "the temple from which the domain is ruled",
        },
        FormFacts {
            entry: Entry::new(Form::Khanate, "Khanate"),
            reach_m: 580_000.,
            budget_km2: 340_000.,
            maritime_favour: 0.75,
            enclave_ratio: 0.25,
            max_strength: 2.4,
            multi_seat: false,
            authority: "mobile khanate and tributary range",
            levy: "mounted steppe warbands",
            palace_title: "Court",
            palace_purpose: "the khan's winter court",
        },
        FormFacts {
            entry: Entry::new(Form::Chiefdom, "Chiefdom"),
            reach_m: 95_000.,
            budget_km2: 30_000.,
            maritime_favour: 0.90,
            enclave_ratio: 0.25,
            max_strength: 1.25,
            multi_seat: false,
            authority: "kinship clan chiefs and moot",
            levy: "clan war-host",
            palace_title: "Hall",
            palace_purpose: "the chief's hall",
        },
    ],
};

/// Recorded cause explaining a polity's origin, claim, or diplomatic standing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolityCause {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Id>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Polity {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_id")]
    pub capital: Id,
    pub center: Point,
    /// The ground it holds directly.
    #[serde(with = "crate::store::compact_geometry")]
    pub territory: Geometry,
    /// The ground it claims, held or not (may overlap neighbours' territory/claims).
    #[serde(with = "crate::store::compact_geometry")]
    pub claim: Geometry,
    #[serde(default = "kingdom")]
    pub form: Form,
    /// The people whose way of governing it follows.
    #[serde(default)]
    pub people: Option<Id>,
    /// Secondary seats: regional capitals, peer council towns, or a league's member ports.
    pub seats: Vec<Id>,
    pub controlled: Vec<Id>,
    /// Places it holds that another power claims (or chronicle contested keeps).
    pub contested: Vec<Id>,
    #[serde(default)]
    pub relations: Vec<(Id, Relation)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub causes: Vec<PolityCause>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levy: Option<String>,
    /// Fallen chronicle realm ID whose heritage this polity claims, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<Id>,
    /// Coordinates of each controlled settlement so `"hold"` features sit on the described
    /// place rather than the capital.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub hold_points: BTreeMap<Id, Point>,
    /// Cached bounding box of `territory` for fast pure-Rust `holder(p)` rejection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Bounds>,
}

fn kingdom() -> Form {
    Form::Kingdom
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Realms {
    pub polities: Vec<Polity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) frame: Option<Bounds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) wrap: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RealmControls {
    /// More, smaller powers toward one.
    pub fragmentation: f64,
    /// Further direct reach from a power's seat toward one.
    pub centralization: f64,
    /// Wider claims beyond held ground toward one.
    pub frontier: f64,
    pub independent: Vec<Id>,
    pub allegiance: BTreeMap<Id, Id>,
}

impl Default for RealmControls {
    fn default() -> Self {
        Self {
            fragmentation: 0.5,
            centralization: 0.55,
            frontier: 0.45,
            independent: vec![],
            allegiance: Default::default(),
        }
    }
}

/// Off-lattice upstream inputs for [`Realms::generate`]. Zero `Country::survey` or
/// `StationGrid` references.
pub struct RealmsInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub outline: &'a Geometry,
    pub detail: Detail,
    pub terrain: Option<&'a crate::elevation::Terrain>,
    pub continents: &'a Continents,
    pub natural: &'a NaturalRegions,
    pub biomes: Option<&'a Biomes>,
    pub cover: Option<&'a Cover>,
    pub wildlife: Option<&'a Wildlife>,
    pub water: &'a WaterNetwork,
    pub magic: &'a Magic<'a>,
    pub cultures: &'a Cultures,
    pub chronicle: Option<&'a WorldChronicle>,
    pub settlements: &'a Settlements,
    pub working_land: &'a WorkingLand,
    pub economy: &'a Economy,
}

impl Realms {
    /// The power holding the ground at `p` via wrap-aware pure-Rust ray-casting (zero
    /// `StationGrid`, zero GEOS).
    pub fn holder(&self, p: Point) -> Option<&Polity> {
        let q = normalize_point(p, self.frame, self.wrap);
        self.polities
            .iter()
            .find(|polity| polity_contains(&polity.territory, polity.bounds, q, self.wrap))
    }

    pub fn features(&self) -> Vec<ProcessFeature> {
        self.polities
            .iter()
            .flat_map(|r| {
                let mut facts = json!({
                    "capital": r.capital,
                    "form": r.form,
                    "people": r.people,
                    "seats": r.seats,
                    "controlled": r.controlled,
                    "contested": r.contested,
                    "relations": r.relations,
                });
                if let Some(map) = facts.as_object_mut() {
                    if let Some(auth) = &r.authority {
                        map.insert("authority".into(), json!(auth));
                    }
                    if let Some(levy) = &r.levy {
                        map.insert("levy".into(), json!(levy));
                    }
                    if !r.causes.is_empty() {
                        map.insert("causes".into(), json!(r.causes));
                    }
                }
                let holds = r.controlled.iter().map(|s| {
                    let role = if *s == r.capital {
                        Some("capital")
                    } else if r.seats.contains(s) {
                        Some("regionalCapital")
                    } else {
                        None
                    };
                    let mut hfacts =
                        json!({"polityId": r.id, "contested": r.contested.contains(s)});
                    if let (Some(role), Some(map)) = (role, hfacts.as_object_mut()) {
                        map.insert("settlementRole".into(), json!(role));
                    }
                    let at = r.hold_points.get(s).copied().unwrap_or(r.center);
                    feature(
                        Id::v5(r.id, &s.to_bytes()),
                        "realms",
                        "hold",
                        point(at),
                        json!({"describes": s, "facts": hfacts}),
                    )
                });
                [
                    feature(r.id, "realms", "realm", r.territory.clone(), facts),
                    feature(
                        child(r.id, "claim"),
                        "realms",
                        "claim",
                        r.claim.clone(),
                        json!({"realm": r.id, "capital": r.capital, "form": r.form}),
                    ),
                ]
                .into_iter()
                .chain(holds)
                .collect::<Vec<_>>()
            })
            .collect()
    }

    pub fn generate(
        inputs: &RealmsInputs<'_>,
        seed: u64,
        controls: &RealmControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.fragmentation,
            controls.centralization,
            controls.frontier,
        ])?;
        if let Some(parent) = parent {
            return territory::inherited(inputs, controls, parent);
        }
        let ground = GroundReader::new(&GroundInputs {
            kernel: inputs.kernel,
            terrain: inputs.terrain,
            natural: inputs.natural,
            biomes: inputs.biomes,
            cover: inputs.cover,
            wildlife: inputs.wildlife,
            water: inputs.water,
            magic: inputs.magic,
        })?;
        let cultures_ix = inputs.cultures.lookup(inputs.kernel)?;
        let draw = Chance::for_seed(seed, "political seats");
        let plans = seats::plan_polities(inputs, &cultures_ix, controls, draw)?;
        let mut out = territory::form_world(inputs, &ground, &cultures_ix, &plans, seed, controls)?;
        diplomacy::hold_places(inputs, &plans, controls, &mut out)?;
        diplomacy::federate_leagues(inputs, &cultures_ix, &mut out);
        diplomacy::relate(inputs, &plans, &mut out)?;
        Ok(out)
    }
}

pub(super) fn polity_contains(
    geom: &Geometry,
    bounds: Option<Bounds>,
    p: Point,
    wrap: Option<f64>,
) -> bool {
    let hit = |pt: Point| bounds.is_none_or(|b| in_bounds(pt, b)) && geometry_contains(geom, pt);
    if hit(p) {
        return true;
    }
    if let Some(w) = wrap.filter(|&w| w > 0.) {
        for shift in [-w, w] {
            if hit([p[0] + shift, p[1]]) {
                return true;
            }
        }
    }
    false
}

pub(super) fn geometry_bounds(g: &Geometry) -> Option<Bounds> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut visit = |pos: &Position| {
        let p = xy(*pos);
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    };
    match g {
        Geometry::Polygon { coordinates } => {
            for ring in coordinates {
                for pos in ring {
                    visit(pos);
                }
            }
        }
        Geometry::MultiPolygon { coordinates } => {
            for poly in coordinates {
                for ring in poly {
                    for pos in ring {
                        visit(pos);
                    }
                }
            }
        }
        _ => return None,
    }
    (min_x.is_finite() && max_x.is_finite()).then_some(Bounds(min_x, min_y, max_x, max_y))
}

pub(super) fn polity_cause(
    kind: &str,
    target: Option<Id>,
    detail: impl Into<String>,
) -> PolityCause {
    PolityCause {
        kind: kind.into(),
        target,
        detail: detail.into(),
    }
}
