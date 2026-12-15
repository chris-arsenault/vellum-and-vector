//! Where people live, realized off the station lattice from [`WorldChronicle`],
//! [`Cultures`], and [`crate::civilization::catalogues::GroundReader`].
//!
//! - **Off-lattice rural occupation:** country folk are computed per `NaturalRegion` and
//!   `BodyKind::RiverPlain` zone from each living culture's `Ways` and `LivingFacts`,
//!   leaving unpeopled and dangerous ground at zero density.
//! - **World scale:** realizes chronicle places with their culture's `Pattern` (`Mobile`
//!   peoples camp unless anchored at a permanent port/mine/keep), culture- and
//!   control-driven census and `Order`, true multi-share `Cultures` demographics plus
//!   chronicle `presence` layers (preserving isolationist `>= 90%` heartlands and
//!   `CommonTongue` shares), travel-cost `satellite_of`, and `forming::halo` footprints.
//! - **Region scale:** preserves parent World places verbatim, activates unused chronicle
//!   loci on peopled ground, and populates lesser places (market towns, villages, nomadic
//!   camps) anchored to rivers, passes, resources, crafts, and peopled rural valleys.
use super::catalogues::{GroundInputs, GroundReader};
use super::chronicle::{ChronicleEvent, PlaceCause, PlaceStatus, SiteQuality, WorldChronicle};
use super::peoples::Cultures;
use super::*;
use crate::{
    continents::Continents,
    crafts::Magic,
    ecology::{Biomes, Cover, NaturalRegions, Resources, Wildlife},
    hydrology::WaterNetwork,
    languages::LanguageFamilies,
};

pub(crate) mod living;
pub(crate) mod occupation;
mod regional;
#[cfg(test)]
mod tests;

/// Maximum travel-cost multiple of a superior order's spacing for `satellite_of` linkage.
const SATELLITE_MAX_MULT: f64 = 2.8;
/// Default reach radius (m) recorded on ruined places.
const RUIN_DEFAULT_REACH_M: f64 = 4_000.;
/// World-coordinate spacing (m) for deterministic rural valley candidate anchors at Region.
const RURAL_ANCHOR_CELL_M: f64 = 24_000.;
/// Base travel separation (m) between regional villages at default `abundance = 0.5`.
const REGION_VILLAGE_SPACING_M: f64 = 12_000.;

/// What a settlement does: the first is its role.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum SettlementRole {
    Market,
    Port,
    RiverPort,
    Crossing,
    Pass,
    Mining,
    Fishing,
    Farming,
    Herding,
    Sanctuary,
    Stronghold,
    /// Hearth-keepers' forges on Fire's veins.
    Forge,
    /// Readers' ice archive on charged ice.
    Archive,
    /// Divers' sounding station on a Pressure coast.
    Sounding,
    /// Rakers' oath court on a Salt pan.
    OathCourt,
    /// Tenders' grove town on living Greenwood.
    Grove,
    /// Keepers' door house on a Veil door.
    DoorPort,
    /// A mobile people's seasonal camp.
    Camp,
}

/// A settlement's order among central places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    Camp,
    Village,
    MarketTown,
    Town,
    City,
    Metropolis,
}

impl Order {
    /// Metres of travel between neighbouring places of this order or above.
    pub(crate) fn spacing_m(self) -> f64 {
        match self {
            Self::Camp => 70_000.,
            Self::Village => REGION_VILLAGE_SPACING_M,
            Self::MarketTown => 22_000.,
            Self::Town => 65_000.,
            Self::City => 190_000.,
            Self::Metropolis => 450_000.,
        }
    }

    /// Share of its reach's rural folk drawn to a place of this order.
    pub(crate) fn draw(self) -> f64 {
        match self {
            Self::Camp => 0.55,
            Self::Village => 0.25,
            Self::MarketTown => 0.45,
            Self::Town => 0.42,
            Self::City => 0.30,
            Self::Metropolis => 0.12,
        }
    }

    /// The kind of place it is, as maps sort and label settlements.
    pub fn role(self) -> &'static str {
        match self {
            Self::Metropolis | Self::City => "city",
            Self::Town => "town",
            Self::MarketTown => "marketTown",
            Self::Village => "village",
            Self::Camp => "camp",
        }
    }
}

/// Minimum population for a settlement to warrant a multi-district City map rather than
/// opening directly in Street view (aligned with [`Order::City`]).
pub const CITY_MAP_MIN_POPULATION: u64 = 20_000;

/// Derive a monotonic settlement [`Order`] from population.
pub(crate) fn order_for_pop(pop: u64) -> Order {
    match pop {
        95_000.. => Order::Metropolis,
        CITY_MAP_MIN_POPULATION.. => Order::City,
        4_500.. => Order::Town,
        1_200.. => Order::MarketTown,
        _ => Order::Village,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Siting {
    Anywhere,
    Mouth,
    BetweenRivers {
        first: Id,
        second: Id,
        radius_m: f64,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementRequest {
    pub id: Id,
    pub name: String,
    pub center: Point,
    pub radius_m: f64,
    pub role: Option<SettlementRole>,
    pub census: Option<u64>,
    pub envelope: Option<Geometry>,
    pub siting: Siting,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettlementControls {
    /// More, closer places toward one.
    pub abundance: f64,
    /// How far the greatest places stand above the rest toward one.
    pub concentration: f64,
    /// How much of the people live in towns, against their own ways, toward one.
    pub urbanization: f64,
    /// How much a site's offers draw towns to it toward one.
    pub interaction: f64,
    /// Tighter built ground toward one.
    pub compactness: f64,
    pub requests: Vec<SettlementRequest>,
}

impl Default for SettlementControls {
    fn default() -> Self {
        Self {
            abundance: 0.5,
            concentration: 0.5,
            urbanization: 0.5,
            interaction: 0.55,
            compactness: 0.65,
            requests: vec![],
        }
    }
}

/// Who lives in a settlement: shares of its peoples, faiths, and spoken tongues.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Community {
    pub peoples: Vec<(Id, f64)>,
    pub faiths: Vec<(Id, f64)>,
    /// Shares of its people by spoken language family or common tongue ID.
    #[serde(default)]
    pub tongues: Vec<(Id, f64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settlement {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    pub name: Option<String>,
    pub center: Point,
    #[serde(with = "crate::store::compact_geometry")]
    pub envelope: Geometry,
    pub role: SettlementRole,
    #[serde(default)]
    pub functions: Vec<SettlementRole>,
    #[serde(default = "default_order")]
    pub order: Order,
    /// Metres across which its people come to it: the radius of its reach.
    pub reach_m: f64,
    pub development: f64,
    pub census: Option<u64>,
    /// The country folk within its reach.
    #[serde(default)]
    pub hinterland: u64,
    /// The place of the next order up whose reach it lies in.
    pub satellite_of: Option<Id>,
    pub evidence: Vec<Id>,
    #[serde(default)]
    pub community: Community,
    /// Why it stands where it does.
    #[serde(default)]
    pub founding: String,
    /// Living, contested, or ruined status from the world chronicle.
    #[serde(default = "default_status")]
    pub status: PlaceStatus,
    /// Local terrain qualities recorded during geometric siting.
    #[serde(default)]
    pub site_qualities: Vec<SiteQuality>,
    /// Ordered historical chronicle beats for this place.
    #[serde(default)]
    pub chronicle: Vec<ChronicleEvent>,
    /// Structured upstream causes with feature IDs.
    #[serde(default)]
    pub causes: Vec<PlaceCause>,
    /// Deep language family substrate (toponymy).
    #[serde(default)]
    pub substrate_language: Option<Id>,
}

fn default_order() -> Order {
    Order::Town
}

fn default_status() -> PlaceStatus {
    PlaceStatus::Living
}

impl Settlement {
    /// A market town at `center` on `envelope`, to be filled in.
    pub fn new(id: Id, center: Point, envelope: Geometry) -> Self {
        Self {
            id,
            name: None,
            center,
            envelope,
            role: SettlementRole::Market,
            functions: vec![SettlementRole::Market],
            order: Order::Town,
            reach_m: 3_000.,
            development: 0.5,
            census: None,
            hinterland: 0,
            satellite_of: None,
            evidence: vec![],
            community: Community::default(),
            founding: String::new(),
            status: PlaceStatus::Living,
            site_qualities: vec![],
            chronicle: vec![],
            causes: vec![],
            substrate_language: None,
        }
    }

    /// True when this settlement is large enough to refine through a multi-district City map.
    /// Hamlets, villages, market towns, and small towns skip Urban composition and open
    /// directly in Street view.
    pub fn warrants_city_map(&self) -> bool {
        matches!(self.order, Order::City | Order::Metropolis)
            || self.census.is_some_and(|n| n >= CITY_MAP_MIN_POPULATION)
    }
}

/// Off-lattice rural carrying zone (either a `BodyKind::RiverPlain` body or a
/// `NaturalRegion`) queried without `StationGrid` or GEOS via pure-Rust ray-casting.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuralZone {
    pub bounds: Bounds,
    pub center: Point,
    pub area_km2: f64,
    /// Country folk per square kilometre on this zone (zero on unpeopled ground).
    pub rural_km2: f64,
    /// Living settlement index into [`Settlements::centers`] serving this zone's market.
    pub market: Option<u32>,
    /// Parent [`NaturalRegions::regions`] index when applicable.
    #[serde(default)]
    pub region: Option<u32>,
    pub geometry: Geometry,
}

/// Off-lattice upstream inputs for [`Settlements::generate`]. Zero `Country::survey` or
/// `StationGrid` references.
pub struct SettlementInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub outline: &'a Geometry,
    pub detail: Detail,
    pub lineage: Lineage,
    pub continents: &'a Continents,
    pub natural: &'a NaturalRegions,
    pub biomes: Option<&'a Biomes>,
    pub cover: Option<&'a Cover>,
    pub wildlife: Option<&'a Wildlife>,
    pub water: &'a WaterNetwork,
    pub resources: &'a Resources,
    pub magic: &'a Magic<'a>,
    pub cultures: &'a Cultures,
    pub families: Option<&'a LanguageFamilies>,
    pub chronicle: Option<&'a WorldChronicle>,
    pub height: &'a dyn Fn(Point) -> Result<f64, String>,
}

impl SettlementInputs<'_> {
    pub fn scale(&self) -> crate::scale::ScaleContext {
        let local = matches!(self.detail, Detail::City | Detail::Street)
            .then_some(crate::geology::LocalScale::City);
        crate::scale::ScaleContext::of(
            self.frame,
            crate::scale::Scale::default(),
            local,
            self.detail != Detail::World,
            None,
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settlements {
    pub centers: Vec<Settlement>,
    #[serde(default)]
    pub zones: Vec<RuralZone>,
    #[serde(default)]
    pub subjects: crate::resolution::SubjectSet<super::settlements_family::SettlementDomain>,
    #[serde(default)]
    pub frame: Option<Bounds>,
    #[serde(default)]
    pub wrap: Option<f64>,
}

impl Settlements {
    /// Settlements given outright, with no country folk mapped around them.
    pub fn of(centers: Vec<Settlement>) -> Self {
        Self {
            centers,
            ..Self::default()
        }
    }

    fn zone_at(&self, p: Point) -> Option<&RuralZone> {
        let p = occupation::normalize_point(p, self.frame, self.wrap);
        self.zones
            .iter()
            .find(|z| occupation::zone_contains(z, p, self.wrap))
    }

    /// Country folk a square kilometre at `p`.
    pub fn rural_at(&self, p: Point) -> f64 {
        self.zone_at(p).map_or(0., |z| z.rural_km2)
    }

    /// The settlement the folk at `p` go to market at.
    pub fn market_at(&self, p: Point) -> Option<&Settlement> {
        let idx = self.zone_at(p)?.market? as usize;
        self.centers.get(idx)
    }

    /// How lived-in the ground at `p` is, nought to one+: country folk, and the pull of
    /// nearby places.
    pub fn intensity(&self, p: Point) -> f64 {
        let rural = (self.rural_at(p) / 80.).min(1.);
        self.centers.iter().fold(rural, |value, s| {
            let d = dist_m(p, s.center, self.wrap);
            value + s.development / (1. + (d / (s.reach_m * 0.18).max(1.)).powi(2))
        })
    }

    /// Each settlement one by one; historic chronicle places carry a decoupled salience
    /// floor so small contested keeps, ruins and arcane retreats are never buried by census.
    pub fn instances(&self) -> Vec<crate::prominence::Instance> {
        self.centers
            .iter()
            .map(|s| {
                let pop = s.census.unwrap_or(0) as f64;
                let historic_floor = if !s.chronicle.is_empty() {
                    40_000. + 5_000. * s.chronicle.len() as f64
                } else {
                    0.
                };
                crate::prominence::Instance {
                    id: s.id,
                    layer: "settlements".into(),
                    kind: "settlement".into(),
                    class: None,
                    at: s.center,
                    salience: pop.max(historic_floor),
                }
            })
            .collect()
    }

    pub fn features(&self) -> Vec<ProcessFeature> {
        let meta_by_id: BTreeMap<Id, crate::resolution::SubjectMeta> = self
            .subjects
            .all()
            .unwrap_or_default()
            .into_iter()
            .filter(|s| !s.is_distribution() && !s.domain.is_tract)
            .map(|s| (s.place_id, s.to_meta()))
            .collect();
        self.centers
            .iter()
            .flat_map(|s| {
                let shares = |v: &[(Id, f64)]| -> BTreeMap<String, f64> {
                    v.iter().map(|(id, x)| (id.to_string(), *x)).collect()
                };
                let census = s.census.unwrap_or(0);
                let status = match s.status {
                    PlaceStatus::Living => "inhabited",
                    PlaceStatus::Contested => "contested",
                    PlaceStatus::Ruined => "ruined",
                };
                let founded = s.chronicle.first().map(|e| e.era.label());
                let facts = json!({
                    "role": s.role,
                    "functions": s.functions,
                    "order": s.order,
                    "settlementRole": s.order.role(),
                    "cityMapEligible": s.warrants_city_map(),
                    "status": status,
                    "fortress": s.role == SettlementRole::Stronghold,
                    "founded": founded,
                    "population": census,
                    "communityPopulation": census + s.hinterland,
                    "census": s.census,
                    "hinterlandKm2": (std::f64::consts::PI * s.reach_m * s.reach_m * 1e-6).round(),
                    "name": s.name,
                    "development": s.development,
                    "interactionMetres": s.reach_m,
                    "settlement": s.id,
                    "parentCentre": s.satellite_of,
                    "evidence": s.evidence,
                    "siteReason": s.founding,
                    "siteQualities": s.site_qualities,
                    "chronicle": s.chronicle,
                    "causes": s.causes,
                    "substrateLanguage": s.substrate_language,
                    "peoples": {
                        "custom": shares(&s.community.peoples),
                        "faith": shares(&s.community.faiths),
                        "tongue": shares(&s.community.tongues),
                    },
                });
                let subj = meta_by_id.get(&s.id).cloned().unwrap_or_default();
                [
                    feature(
                        s.id,
                        "settlements",
                        "settlement",
                        point(s.center),
                        facts.clone(),
                    )
                    .with_subject(subj.clone()),
                    feature(
                        child(s.id, "occupied envelope"),
                        "settlements",
                        "settlement-footprint",
                        s.envelope.clone(),
                        facts,
                    )
                    .with_subject(subj),
                ]
            })
            .collect()
    }

    /// Generate settlements off the station lattice from [`SettlementInputs`].
    pub fn generate(
        inputs: &SettlementInputs<'_>,
        seed: u64,
        controls: &SettlementControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.abundance,
            controls.concentration,
            controls.urbanization,
            controls.interaction,
            controls.compactness,
        ])?;
        let ground = GroundReader::new(&GroundInputs {
            kernel: inputs.kernel,
            terrain: None,
            natural: inputs.natural,
            biomes: inputs.biomes,
            cover: inputs.cover,
            wildlife: inputs.wildlife,
            magic: inputs.magic,
            water: inputs.water,
        })?;
        let cultures_ix = inputs.cultures.lookup(inputs.kernel)?;
        let land_mask = occupation::LandMask::new(inputs)?;
        let (mut zones, eff_areas) = occupation::build_rural_zones(inputs, &ground, &cultures_ix)?;
        let graph = occupation::TravelGraph::build(inputs, &zones, &ground)?;
        let draw = Chance::for_seed(seed, "civilization occupation");

        let mut centers = vec![];
        let mut metas = vec![];
        match inputs.detail {
            Detail::World => {
                if let Some(chronicle) = inputs.chronicle {
                    living::realize_world_places(
                        inputs,
                        chronicle,
                        &cultures_ix,
                        &mut centers,
                        &mut metas,
                    )?;
                }
                living::apply_requests(
                    inputs,
                    &land_mask,
                    &cultures_ix,
                    controls,
                    draw,
                    &mut centers,
                    &mut metas,
                )?;
            }
            Detail::Region => {
                let inherited_loci = regional::inherit_parent_places(
                    inputs,
                    parent,
                    controls,
                    &mut centers,
                    &mut metas,
                )?;
                regional::populate_region_places(
                    inputs,
                    &ground,
                    &land_mask,
                    &cultures_ix,
                    &zones,
                    &graph,
                    &inherited_loci,
                    seed,
                    controls,
                    &mut centers,
                    &mut metas,
                )?;
                living::apply_requests(
                    inputs,
                    &land_mask,
                    &cultures_ix,
                    controls,
                    draw,
                    &mut centers,
                    &mut metas,
                )?;
            }
            Detail::City | Detail::Street => {
                regional::inherit_parent_places(
                    inputs,
                    parent,
                    controls,
                    &mut centers,
                    &mut metas,
                )?;
                living::apply_requests(
                    inputs,
                    &land_mask,
                    &cultures_ix,
                    controls,
                    draw,
                    &mut centers,
                    &mut metas,
                )?;
            }
        }

        let scale = inputs.scale();
        let raw_subjects = super::settlements_family::resolve_settlement_subjects(
            inputs,
            scale,
            &cultures_ix,
            &zones,
            seed,
            controls,
            parent.map(|p| &p.subjects).filter(|s| !s.is_empty()),
            &mut centers,
            &mut metas,
        )?;

        living::size_and_assign_parents(
            inputs,
            &cultures_ix,
            &graph,
            &mut zones,
            &eff_areas,
            controls,
            draw,
            &mut centers,
            &metas,
        );
        living::populate_communities(inputs, &cultures_ix, &mut centers, &metas)?;
        living::build_footprints(
            inputs,
            &land_mask,
            &cultures_ix,
            controls,
            seed,
            draw,
            &mut centers,
            &metas,
        )?;
        let subjects = super::settlements_family::sync_settlement_subjects(
            inputs.kernel,
            raw_subjects,
            &centers,
        )?;

        Ok(Self {
            centers,
            zones,
            subjects,
            frame: Some(inputs.frame),
            wrap: inputs.wrap,
        })
    }
}

pub(crate) fn dist_m(a: Point, b: Point, wrap: Option<f64>) -> f64 {
    let mut dx = (a[0] - b[0]).abs();
    if let Some(w) = wrap {
        if w > 0. && dx > 0.5 * w {
            dx = (w - dx).abs();
        }
    }
    dx.hypot(a[1] - b[1])
}

pub(crate) fn point_in_chart(mut p: Point, frame: Bounds, wrap: Option<f64>) -> Point {
    if let Some(w) = wrap {
        if w > 0. {
            p[0] += ((0.5 * (frame.0 + frame.2) - p[0]) / w).round() * w;
        }
    }
    p
}

pub(crate) fn in_frame(frame: Bounds, p: Point) -> bool {
    p[0] >= frame.0 && p[0] <= frame.2 && p[1] >= frame.1 && p[1] <= frame.3
}

pub(crate) fn founding_text(role: SettlementRole, o: Order) -> String {
    let why = match role {
        SettlementRole::Market => "a market for the country around it",
        SettlementRole::Port => "a sheltered harbour",
        SettlementRole::RiverPort => "a landing on a navigable river",
        SettlementRole::Crossing => "a crossing of a river too deep to wade",
        SettlementRole::Pass => "the col a road climbs over",
        SettlementRole::Mining => "a vein or quarry worked nearby",
        SettlementRole::Fishing => "rich fishing grounds",
        SettlementRole::Farming => "good fields",
        SettlementRole::Herding => "water and winter grazing for the herds",
        SettlementRole::Sanctuary => "a holy place of its faith",
        SettlementRole::Stronghold => "high ground over a mixed frontier",
        SettlementRole::Forge => "Fire's veins its hearth-keepers work",
        SettlementRole::Archive => "charged ice its readers keep",
        SettlementRole::Sounding => "a Pressure coast its divers sound",
        SettlementRole::OathCourt => "a Salt pan its rakers tend",
        SettlementRole::Grove => "living Greenwood its tenders keep",
        SettlementRole::DoorPort => "a Veil door its keepers house",
        SettlementRole::Camp => "the seasonal round of a moving people",
    };
    let size = match o {
        Order::Metropolis => "A great city",
        Order::City => "A city",
        Order::Town => "A town",
        Order::MarketTown => "A market town",
        Order::Village => "A village",
        Order::Camp => "A camp",
    };
    format!("{size} grown on {why}")
}
