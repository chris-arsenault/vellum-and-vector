//! Extensible catalogue of localized regional/local magical sites (POIs) conditioned on
//! upstream geology, climate, hydrology, and parent-world magical resonance.
//!
//! Adding a new localized magic site requires only adding a key to [`LocalMagicSite`] and
//! an entry to [`LOCAL_MAGIC_SITES`]; every craft discovers and weighs its regional POIs
//! through the same [`atlas_catalogue::Weighed`] contract.
use crate::spatial::Point;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Span, Weighed};
use atlas_map::{Geometry, Id};
use atlas_materials::Craft;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A localized magical site discovered at Country, Province, City, or Ground scale.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum LocalMagicSite {
    ThermalFissure,
    EmberSpring,
    RimeSpire,
    FrostHollow,
    SurgeBlowhole,
    TideWell,
    BrineSeepSpring,
    GlassVein,
    RootHollow,
    WhisperGrove,
    ThinSpot,
    WayShrine,
}
impl LocalMagicSite {
    pub const ALL: [Self; 12] = [
        Self::ThermalFissure,
        Self::EmberSpring,
        Self::RimeSpire,
        Self::FrostHollow,
        Self::SurgeBlowhole,
        Self::TideWell,
        Self::BrineSeepSpring,
        Self::GlassVein,
        Self::RootHollow,
        Self::WhisperGrove,
        Self::ThinSpot,
        Self::WayShrine,
    ];
}

/// How the physical ground carves a localized magical formation (never a compass circle).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum FormationShape {
    /// Jagged fracture corridor following a fault or volcanic rift.
    FaultCorridor,
    /// Downhill seepage tongue flowing along the valley terrain gradient.
    ValleySeep,
    /// Downwind plume streaming off an exposed ridge or arid basin.
    WindPlume,
    /// Elevation- and climate-weighted contour hugging a hollow, cirque, or pocket.
    TerrainContour,
    /// Shoreline-hugging strip carved along an exposed headland or cove.
    CoastStrip,
}

/// Authored facts and environmental weighing for one entry of [`LOCAL_MAGIC_SITES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalMagicSiteFacts {
    #[serde(flatten)]
    pub entry: Entry<LocalMagicSite>,
    /// The magical craft this localized site belongs to.
    pub craft: Craft,
    /// Presentation rule id used for map symbol and colour lookup.
    pub rule: &'static str,
    /// How upstream terrain, wind, faults, or coastlines carve this formation's shape.
    pub shape: FormationShape,
    /// Physical map span (metres) across which this localized site emerges.
    pub span_m: Span,
    /// Influence reach as a share of the map's physical span.
    pub reach_fraction: f64,
    /// Base suitability before environmental conditioning.
    pub base_weight: f64,
    /// Multiplier added when sited on volcanic, caldera, or crater ground.
    pub volcanic_boost: f64,
    /// Multiplier added near tectonic faults or shear belts.
    pub fault_boost: f64,
    /// Multiplier added in topographic basins or closed hollows.
    pub basin_boost: f64,
    /// Multiplier added along coastal shores.
    pub coastal_boost: f64,
    /// Multiplier added near rivers, lakes, or springs.
    pub water_boost: f64,
    /// Multiplier added near active or relict ice.
    pub ice_boost: f64,
    /// Wind speed (m/s) above which wind amplification begins.
    pub wind_threshold_m_s: f64,
    /// Multiplier added under sustained high wind.
    pub wind_boost: f64,
    /// Multiplier added in arid climates (low annual rainfall).
    pub aridity_boost: f64,
    /// Multiplier added in humid climates (high annual rainfall).
    pub moisture_boost: f64,
    /// Multiplier added in cold or high-alpine climates.
    pub cold_boost: f64,
    /// Multiplier added when the parent world already carries this craft nearby.
    pub parent_craft_boost: f64,
    /// Multiplier added when rival craft fields approach (required when > 0).
    pub rival_craft_boost: f64,
    /// When true, the site requires coastal ground.
    pub requires_coast: bool,
    /// When true, the site requires water nearby.
    pub requires_water: bool,
}

impl CatalogueItem for LocalMagicSiteFacts {
    type Key = LocalMagicSite;
    fn entry(&self) -> &Entry<LocalMagicSite> {
        &self.entry
    }
}
impl CatalogueKey for LocalMagicSite {
    type Item = LocalMagicSiteFacts;
    fn catalogue() -> &'static Catalogue<LocalMagicSiteFacts> {
        &LOCAL_MAGIC_SITES
    }
}
impl Closed for LocalMagicSite {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// Physical and magical conditions sampled from upstream processes at a candidate site.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalMagicGround {
    /// Craft currently discovering localized sites.
    pub craft: Craft,
    /// Shortest physical side of the current map frame, in metres.
    pub map_span_m: f64,
    /// Terrain elevation in metres.
    pub elevation_m: f64,
    /// Mean annual temperature in degrees Celsius.
    pub temperature_c: f64,
    /// Annual rainfall in millimetres per year.
    pub rainfall_mm_year: f64,
    /// Local mean wind speed in metres per second.
    pub wind_speed_m_s: f64,
    /// Sky aurora deposition potential (0 to 1).
    pub aurora_potential: f64,
    /// Bedrock permeability (0 to 1).
    pub permeability: f64,
    /// True on or beside a volcano, caldera, shield volcano, or crater.
    pub volcanic: bool,
    /// True near a tectonic fault or shear belt.
    pub fault_near: bool,
    /// True inside a topographic basin or closed hollow.
    pub basin: bool,
    /// True along the coast.
    pub coastal: bool,
    /// True beside a river, lake, or spring.
    pub near_water: bool,
    /// True on or beside active or relict ice.
    pub near_ice: bool,
    /// Strength (0 to 1) of this same craft inherited nearby from the parent world.
    pub parent_craft_strength: f64,
    /// Strength (0 to 1) of a rival craft nearby (used for Veil thin spots).
    pub rival_craft_strength: f64,
}
impl LocalMagicGround {
    pub fn typical() -> Self {
        Self {
            craft: Craft::Fire,
            map_span_m: 160_000.,
            elevation_m: 950.,
            temperature_c: 10.,
            rainfall_mm_year: 900.,
            wind_speed_m_s: 9.,
            aurora_potential: 0.35,
            permeability: 0.4,
            volcanic: true,
            fault_near: true,
            basin: false,
            coastal: false,
            near_water: true,
            near_ice: false,
            parent_craft_strength: 0.4,
            rival_craft_strength: 0.0,
        }
    }
}

impl atlas_catalogue::Inputs for LocalMagicGround {
    fn typical() -> Self {
        Self::typical()
    }
}

impl Weighed<LocalMagicGround> for LocalMagicSiteFacts {
    fn weight(&self, g: &LocalMagicGround) -> f64 {
        if self.craft != g.craft {
            return 0.;
        }
        if g.map_span_m < self.span_m.low || g.map_span_m > self.span_m.high {
            return 0.;
        }
        if self.requires_coast && !g.coastal {
            return 0.;
        }
        if self.requires_water && !g.near_water {
            return 0.;
        }
        if self.rival_craft_boost > 0. && g.rival_craft_strength <= 0.05 {
            return 0.;
        }
        let dryness = (1. - g.rainfall_mm_year / 850.).clamp(0., 1.);
        let wetness = (g.rainfall_mm_year / 1_400.).clamp(0., 1.);
        let coldness =
            ((10. - g.temperature_c) / 22.).clamp(0., 1.) + (g.elevation_m / 4_000.).clamp(0., 0.5);
        let wind_excess = if self.wind_boost > 0. {
            ((g.wind_speed_m_s - self.wind_threshold_m_s) / 10.).clamp(0., 1.5)
        } else {
            0.
        };
        // Primary environmental prerequisites: sites whose catalogue entry declares a strong
        // aridity, cold, moisture, or volcanic driver require that physical regime rather than
        // triggering from a secondary landform boost alone (e.g. a wet alpine basin never spawns
        // hyper-arid salt-glass, and a warm lowland basin never spawns a frost hollow).
        let mut gate = 1.0f64;
        if self.aridity_boost >= 1.5 {
            if dryness <= 0.05 {
                return 0.;
            }
            gate *= (dryness / 0.35).clamp(0., 1.);
        }
        if self.cold_boost >= 1.5 {
            let cold_or_wind = coldness
                .max(if g.near_ice { 0.85 } else { 0. })
                .max(g.aurora_potential.clamp(0., 1.) * 0.9)
                .max(if self.wind_boost >= 1.5 {
                    wind_excess * 0.8
                } else {
                    0.
                });
            if cold_or_wind <= 0.12 {
                return 0.;
            }
            gate *= (cold_or_wind / 0.4).clamp(0., 1.);
        }
        if self.moisture_boost >= 1.5 {
            if g.temperature_c < -2. {
                return 0.;
            }
            let hydro = wetness.max(if g.near_water { 0.45 } else { 0. });
            if hydro <= 0.15 {
                return 0.;
            }
            gate *= (hydro / 0.4).clamp(0., 1.);
        }
        if self.volcanic_boost >= 1.5
            && !g.volcanic
            && !g.fault_near
            && g.parent_craft_strength <= 0.15
        {
            gate *= 0.05;
        }
        let mut factor = self.base_weight;
        if g.volcanic {
            factor += self.volcanic_boost;
        }
        if g.fault_near {
            factor += self.fault_boost;
        }
        if g.basin {
            factor += self.basin_boost;
        }
        if g.coastal {
            factor += self.coastal_boost;
        }
        if g.near_water {
            factor += self.water_boost;
        }
        if g.near_ice {
            factor += self.ice_boost;
        }
        factor += self.wind_boost * wind_excess;
        factor += self.aridity_boost * dryness * (0.5 + 0.5 * g.permeability.clamp(0., 1.));
        factor += self.moisture_boost * wetness;
        factor +=
            self.cold_boost * coldness.min(1.5) * (0.4 + 0.6 * g.aurora_potential.clamp(0., 1.));
        factor += self.rival_craft_boost * g.rival_craft_strength.clamp(0., 1.);
        // Parent world resonance amplifies local emergence while still permitting rare
        // physically driven discoveries where geology/climate strongly align.
        let resonance = 1. + self.parent_craft_boost * g.parent_craft_strength.clamp(0., 1.);
        (factor * gate * resonance).max(0.)
    }
}

pub static LOCAL_MAGIC_SITES: Catalogue<LocalMagicSiteFacts> = Catalogue {
    id: "local-magic-site",
    name: "Localized magical sites",
    about: "Regional and local magical points of interest discovered as maps zoom in, \
            conditioned on upstream geology, climate, hydrology, and parent-world resonance.",
    items: &[
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::ThermalFissure, "Thermal fissure").about(
                "A minor volcanic or fault vent where stored stone-heat reaches the surface.",
            ),
            craft: Craft::Fire,
            rule: "vent",
            shape: FormationShape::FaultCorridor,
            span_m: Span {
                low: 800.,
                high: 1_400_000.,
            },
            reach_fraction: 0.045,
            base_weight: 0.15,
            volcanic_boost: 3.2,
            fault_boost: 1.6,
            basin_boost: 0.,
            coastal_boost: 0.,
            water_boost: 0.,
            ice_boost: 0.,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 0.2,
            moisture_boost: 0.,
            cold_boost: 0.,
            parent_craft_boost: 1.8,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::EmberSpring, "Ember spring").about(
                "A geothermal seep where heated bedrock warms groundwater at a valley or fault.",
            ),
            craft: Craft::Fire,
            rule: "spring",
            shape: FormationShape::ValleySeep,
            span_m: Span {
                low: 500.,
                high: 1_200_000.,
            },
            reach_fraction: 0.04,
            base_weight: 0.1,
            volcanic_boost: 2.6,
            fault_boost: 1.8,
            basin_boost: 0.4,
            coastal_boost: 0.,
            water_boost: 1.5,
            ice_boost: 0.3,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 0.,
            moisture_boost: 0.3,
            cold_boost: 0.,
            parent_craft_boost: 1.6,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: true,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::RimeSpire, "Rime spire")
                .about("A wind-scoured high ridge or peak where bitter gusts gather aurora spark."),
            craft: Craft::Aurora,
            rule: "prism",
            shape: FormationShape::WindPlume,
            span_m: Span {
                low: 800.,
                high: 1_400_000.,
            },
            reach_fraction: 0.055,
            base_weight: 0.05,
            volcanic_boost: 0.,
            fault_boost: 0.,
            basin_boost: 0.,
            coastal_boost: 0.2,
            water_boost: 0.,
            ice_boost: 2.0,
            wind_threshold_m_s: 6.,
            wind_boost: 2.8,
            aridity_boost: 0.,
            moisture_boost: 0.,
            cold_boost: 2.4,
            parent_craft_boost: 1.6,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::FrostHollow, "Frost hollow")
                .about("A cold alpine basin or relict-ice depression where sky-charge settles."),
            craft: Craft::Aurora,
            rule: "well",
            shape: FormationShape::TerrainContour,
            span_m: Span {
                low: 500.,
                high: 1_200_000.,
            },
            reach_fraction: 0.045,
            base_weight: 0.05,
            volcanic_boost: 0.,
            fault_boost: 0.,
            basin_boost: 1.8,
            coastal_boost: 0.,
            water_boost: 0.3,
            ice_boost: 2.5,
            wind_threshold_m_s: 4.,
            wind_boost: 0.8,
            aridity_boost: 0.,
            moisture_boost: 0.2,
            cold_boost: 2.6,
            parent_craft_boost: 1.7,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::SurgeBlowhole, "Surge blowhole").about(
                "An exposed headland chasm where deep-water pressure punches through coastal rock.",
            ),
            craft: Craft::Pressure,
            rule: "crush",
            shape: FormationShape::CoastStrip,
            span_m: Span {
                low: 500.,
                high: 1_400_000.,
            },
            reach_fraction: 0.042,
            base_weight: 0.15,
            volcanic_boost: 0.4,
            fault_boost: 0.8,
            basin_boost: 0.,
            coastal_boost: 2.8,
            water_boost: 0.,
            ice_boost: 0.,
            wind_threshold_m_s: 6.,
            wind_boost: 1.6,
            aridity_boost: 0.,
            moisture_boost: 0.4,
            cold_boost: 0.,
            parent_craft_boost: 2.0,
            rival_craft_boost: 0.,
            requires_coast: true,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::TideWell, "Tide well")
                .about("A coastal karst hollow or cove where deep surge wells up beneath fog."),
            craft: Craft::Pressure,
            rule: "front",
            shape: FormationShape::CoastStrip,
            span_m: Span {
                low: 500.,
                high: 1_200_000.,
            },
            reach_fraction: 0.045,
            base_weight: 0.15,
            volcanic_boost: 0.,
            fault_boost: 0.4,
            basin_boost: 0.9,
            coastal_boost: 2.4,
            water_boost: 0.8,
            ice_boost: 0.,
            wind_threshold_m_s: 4.,
            wind_boost: 0.7,
            aridity_boost: 0.,
            moisture_boost: 0.7,
            cold_boost: 0.,
            parent_craft_boost: 1.8,
            rival_craft_boost: 0.,
            requires_coast: true,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::BrineSeepSpring, "Brine seep")
                .about("A dry-basin or rain-shadow salt seep crusting the floor of a hollow."),
            craft: Craft::Salt,
            rule: "pan",
            shape: FormationShape::ValleySeep,
            span_m: Span {
                low: 500.,
                high: 1_400_000.,
            },
            reach_fraction: 0.045,
            base_weight: 0.08,
            volcanic_boost: 0.,
            fault_boost: 0.3,
            basin_boost: 2.8,
            coastal_boost: 0.6,
            water_boost: 0.3,
            ice_boost: 0.,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 3.0,
            moisture_boost: 0.,
            cold_boost: 0.,
            parent_craft_boost: 1.8,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::GlassVein, "Glass flat")
                .about("A hyper-arid mineral wash baked into translucent salt-glass crust."),
            craft: Craft::Salt,
            rule: "flat",
            shape: FormationShape::WindPlume,
            span_m: Span {
                low: 500.,
                high: 1_200_000.,
            },
            reach_fraction: 0.04,
            base_weight: 0.04,
            volcanic_boost: 0.4,
            fault_boost: 0.,
            basin_boost: 2.2,
            coastal_boost: 0.3,
            water_boost: 0.,
            ice_boost: 0.,
            wind_threshold_m_s: 5.,
            wind_boost: 0.9,
            aridity_boost: 3.4,
            moisture_boost: 0.,
            cold_boost: 0.,
            parent_craft_boost: 1.9,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::RootHollow, "Root hollow")
                .about("A spring-fed valley pocket where deep soil and sap-vitality concentrate."),
            craft: Craft::Greenwood,
            rule: "wellspring",
            shape: FormationShape::ValleySeep,
            span_m: Span {
                low: 500.,
                high: 1_400_000.,
            },
            reach_fraction: 0.045,
            base_weight: 0.12,
            volcanic_boost: 0.2,
            fault_boost: 0.,
            basin_boost: 1.4,
            coastal_boost: 0.,
            water_boost: 2.2,
            ice_boost: 0.,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 0.,
            moisture_boost: 2.2,
            cold_boost: 0.,
            parent_craft_boost: 1.8,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: true,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::WhisperGrove, "Whisper grove").about(
                "A sheltered wet valley stand or riparian pocket humming with rooted growth.",
            ),
            craft: Craft::Greenwood,
            rule: "stand",
            shape: FormationShape::TerrainContour,
            span_m: Span {
                low: 500.,
                high: 1_200_000.,
            },
            reach_fraction: 0.042,
            base_weight: 0.1,
            volcanic_boost: 0.,
            fault_boost: 0.,
            basin_boost: 0.9,
            coastal_boost: 0.2,
            water_boost: 1.6,
            ice_boost: 0.,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 0.,
            moisture_boost: 2.6,
            cold_boost: 0.,
            parent_craft_boost: 1.9,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::ThinSpot, "Thin spot").about(
                "A localized point of spatial strain where rival magical landscapes brush close.",
            ),
            craft: Craft::Veil,
            rule: "tear",
            shape: FormationShape::TerrainContour,
            span_m: Span {
                low: 500.,
                high: 1_400_000.,
            },
            reach_fraction: 0.04,
            base_weight: 0.1,
            volcanic_boost: 0.4,
            fault_boost: 0.9,
            basin_boost: 0.4,
            coastal_boost: 0.2,
            water_boost: 0.2,
            ice_boost: 0.3,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 0.2,
            moisture_boost: 0.2,
            cold_boost: 0.2,
            parent_craft_boost: 1.6,
            rival_craft_boost: 3.5,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::WayShrine, "Way shrine")
                .about("A maintained boundary stone or wayside sanctuary along walked routes."),
            craft: Craft::Hallowed,
            rule: "line",
            shape: FormationShape::TerrainContour,
            span_m: Span {
                low: 500.,
                high: 1_400_000.,
            },
            reach_fraction: 0.035,
            base_weight: 0.25,
            volcanic_boost: 0.,
            fault_boost: 0.,
            basin_boost: 0.3,
            coastal_boost: 0.3,
            water_boost: 0.8,
            ice_boost: 0.,
            wind_threshold_m_s: 0.,
            wind_boost: 0.,
            aridity_boost: 0.,
            moisture_boost: 0.2,
            cold_boost: 0.,
            parent_craft_boost: 2.2,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
    ],
};

/// A realized localized magical POI emitted by a craft on a regional or local map.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSite {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    pub site: LocalMagicSite,
    #[serde(with = "crate::store::compact_id")]
    pub evidence: Id,
    pub point: Point,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub strength: f64,
    pub reach_m: f64,
    /// Human-readable geographic and climatic cause explaining why this formation exists here.
    #[serde(default)]
    pub reason: String,
}
impl LocalSite {
    pub fn craft(&self) -> Craft {
        self.site.item().craft
    }
    pub fn rule(&self) -> &'static str {
        self.site.item().rule
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_magic_sites_are_closed_and_respond_to_physical_conditions() {
        assert_eq!(atlas_catalogue::check_closed::<LocalMagicSite>(), Ok(()));

        let volcano_fire = LocalMagicGround {
            volcanic: true,
            ..LocalMagicGround::typical()
        };
        let plain_fire = LocalMagicGround {
            volcanic: false,
            fault_near: false,
            parent_craft_strength: 0.,
            ..LocalMagicGround::typical()
        };
        assert!(
            LocalMagicSite::ThermalFissure.item().weight(&volcano_fire)
                > LocalMagicSite::ThermalFissure.item().weight(&plain_fire) * 4.,
            "volcano must strongly boost minor Fire sites"
        );

        let dry_basin = LocalMagicGround {
            craft: Craft::Salt,
            basin: true,
            rainfall_mm_year: 140.,
            ..LocalMagicGround::typical()
        };
        let wet_hill = LocalMagicGround {
            craft: Craft::Salt,
            basin: false,
            rainfall_mm_year: 1_600.,
            parent_craft_strength: 0.,
            ..LocalMagicGround::typical()
        };
        assert!(
            LocalMagicSite::BrineSeepSpring.item().weight(&dry_basin)
                > LocalMagicSite::BrineSeepSpring.item().weight(&wet_hill) * 5.,
            "dry basin must strongly boost minor Salt sites"
        );

        let windy_peak = LocalMagicGround {
            craft: Craft::Aurora,
            elevation_m: 3_200.,
            temperature_c: -4.,
            wind_speed_m_s: 19.,
            aurora_potential: 0.7,
            near_ice: true,
            ..LocalMagicGround::typical()
        };
        let calm_lowland = LocalMagicGround {
            craft: Craft::Aurora,
            elevation_m: 100.,
            temperature_c: 18.,
            wind_speed_m_s: 2.,
            aurora_potential: 0.05,
            near_ice: false,
            parent_craft_strength: 0.,
            ..LocalMagicGround::typical()
        };
        assert!(
            LocalMagicSite::RimeSpire.item().weight(&windy_peak)
                > LocalMagicSite::RimeSpire.item().weight(&calm_lowland) * 10.,
            "high wind + cold ridge must strongly boost minor Aurora sites"
        );

        // Environmental prerequisite gates: secondary landform boosts alone must not spawn
        // sites that contradict local climate.
        let wet_alpine_basin = LocalMagicGround {
            craft: Craft::Salt,
            basin: true,
            rainfall_mm_year: 1_400.,
            wind_speed_m_s: 12.,
            ..LocalMagicGround::typical()
        };
        assert_eq!(
            LocalMagicSite::GlassVein.item().weight(&wet_alpine_basin),
            0.,
            "hyper-arid salt glass must not spawn in a wet basin"
        );
        assert_eq!(
            LocalMagicSite::BrineSeepSpring
                .item()
                .weight(&wet_alpine_basin),
            0.,
            "dry-basin brine seep must not spawn in wet ground"
        );

        let warm_tropical_basin = LocalMagicGround {
            craft: Craft::Aurora,
            basin: true,
            elevation_m: 120.,
            temperature_c: 24.,
            wind_speed_m_s: 3.,
            aurora_potential: 0.05,
            near_ice: false,
            ..LocalMagicGround::typical()
        };
        assert_eq!(
            LocalMagicSite::FrostHollow
                .item()
                .weight(&warm_tropical_basin),
            0.,
            "frost hollow must not spawn in a warm tropical basin"
        );

        let high_wind_ridge = LocalMagicGround {
            craft: Craft::Aurora,
            elevation_m: 1_200.,
            temperature_c: 8.,
            wind_speed_m_s: 18.,
            aurora_potential: 0.25,
            near_ice: false,
            ..LocalMagicGround::typical()
        };
        assert!(
            LocalMagicSite::RimeSpire.item().weight(&high_wind_ridge) > 3.,
            "high wind ridge must still spawn minor Aurora rime spires"
        );
    }
}
