//! Closed, weighed catalogue of localized magical loci (`LOCAL_MAGIC_SITES`), conditioned on
//! upstream geology, climate, hydrology, and cross-border craft `Presences`.
//!
//! Used by [`super::loci`] (`MagicLoci`, [`crate::resolution::FamilyKey::MagicLoci`]) during
//! `Localize` and `Decompose` without scale-band clamps.
use crate::materials::Craft;
use crate::spatial::Point;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed};
use atlas_map::{Geometry, Id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Localized magical locus form resolved by `MagicLoci` across map scales.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum LocalMagicSite {
    ThermalFissure,
    RimeSpire,
    SurgeBlowhole,
    TideWell,
    GlassVein,
    Barrow,
    RootHollow,
    WhisperGrove,
    ThinSpot,
    WayShrine,
}

impl LocalMagicSite {
    pub const ALL: [Self; 10] = [
        Self::ThermalFissure,
        Self::RimeSpire,
        Self::SurgeBlowhole,
        Self::TideWell,
        Self::GlassVein,
        Self::Barrow,
        Self::RootHollow,
        Self::WhisperGrove,
        Self::ThinSpot,
        Self::WayShrine,
    ];
}

/// How physical ground carves a localized magical locus (never a compass circle).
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
    /// Elevation- and climate-weighted contour hugging a hollow, mound, or pocket.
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
    pub craft: Craft,
    pub barrows_only: bool,
    pub rule: &'static str,
    pub shape: FormationShape,
    /// Earthwork vertical displacement share of half-width (`> 0` raises mound, `< 0` cuts fissure).
    pub earthwork_share: f64,
    pub base_weight: f64,
    pub volcanic_boost: f64,
    pub fault_boost: f64,
    pub basin_boost: f64,
    pub coastal_boost: f64,
    pub water_boost: f64,
    pub ice_boost: f64,
    pub wind_threshold_m_s: f64,
    pub wind_boost: f64,
    pub aridity_boost: f64,
    pub moisture_boost: f64,
    pub cold_boost: f64,
    pub parent_craft_boost: f64,
    pub rival_craft_boost: f64,
    pub requires_coast: bool,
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

/// Physical and magical conditions sampled from upstream processes at a candidate locus site.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalMagicGround {
    pub craft: Craft,
    pub barrows: bool,
    /// Normalized log-area size share in `[0, 1]`.
    pub great: f64,
    pub elevation_m: f64,
    pub temperature_c: f64,
    pub rainfall_mm_year: f64,
    pub wind_speed_m_s: f64,
    pub aurora_potential: f64,
    pub permeability: f64,
    pub volcanic: bool,
    pub fault_near: bool,
    pub basin: bool,
    pub coastal: bool,
    pub near_water: bool,
    pub near_ice: bool,
    pub parent_craft_strength: f64,
    pub rival_craft_strength: f64,
}

impl LocalMagicGround {
    pub fn typical() -> Self {
        Self {
            craft: Craft::Fire,
            barrows: false,
            great: 0.45,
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

impl Inputs for LocalMagicGround {
    fn typical() -> Self {
        Self::typical()
    }
}

impl Weighed<LocalMagicGround> for LocalMagicSiteFacts {
    fn weight(&self, g: &LocalMagicGround) -> f64 {
        if self.craft != g.craft || self.barrows_only != g.barrows {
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
        let mut factor = self.base_weight * (0.75 + 0.5 * (1. - g.great.clamp(0., 1.)));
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
        let resonance = 1. + self.parent_craft_boost * g.parent_craft_strength.clamp(0., 1.);
        (factor * gate * resonance).max(0.)
    }
}

pub static LOCAL_MAGIC_SITES: Catalogue<LocalMagicSiteFacts> = Catalogue {
    id: "local-magic-site",
    name: "Localized magical loci",
    about: "Localized magical formations resolved by MagicLoci across scales, conditioned on \
            upstream geology, climate, hydrology, and cross-border craft Presences.",
    items: &[
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::ThermalFissure, "Thermal fissure").about(
                "A volcanic or fault vent where stored stone-heat splits and warms surface rock.",
            ),
            craft: Craft::Fire,
            barrows_only: false,
            rule: "vent",
            shape: FormationShape::FaultCorridor,
            earthwork_share: -0.06,
            base_weight: 0.18,
            volcanic_boost: 3.2,
            fault_boost: 1.8,
            basin_boost: 0.,
            coastal_boost: 0.,
            water_boost: 0.3,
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
            entry: Entry::new(LocalMagicSite::RimeSpire, "Rime spire")
                .about("A wind-scoured high ridge or crag where bitter gusts gather aurora spark."),
            craft: Craft::Aurora,
            barrows_only: false,
            rule: "prism",
            shape: FormationShape::WindPlume,
            earthwork_share: 0.05,
            base_weight: 0.08,
            volcanic_boost: 0.,
            fault_boost: 0.,
            basin_boost: 0.5,
            coastal_boost: 0.2,
            water_boost: 0.,
            ice_boost: 2.2,
            wind_threshold_m_s: 5.,
            wind_boost: 2.8,
            aridity_boost: 0.,
            moisture_boost: 0.,
            cold_boost: 2.4,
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
            barrows_only: false,
            rule: "crush",
            shape: FormationShape::CoastStrip,
            earthwork_share: -0.05,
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
                .about("A coastal hollow or cove where deep surge wells up beneath heavy fog."),
            craft: Craft::Pressure,
            barrows_only: false,
            rule: "front",
            shape: FormationShape::CoastStrip,
            earthwork_share: -0.03,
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
            entry: Entry::new(LocalMagicSite::GlassVein, "Glass vein")
                .about("A hyper-arid mineral wash baked into translucent salt-glass crust."),
            craft: Craft::Salt,
            barrows_only: false,
            rule: "flat",
            shape: FormationShape::WindPlume,
            earthwork_share: 0.0,
            base_weight: 0.08,
            volcanic_boost: 0.4,
            fault_boost: 0.3,
            basin_boost: 2.6,
            coastal_boost: 0.4,
            water_boost: 0.,
            ice_boost: 0.,
            wind_threshold_m_s: 4.,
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
            entry: Entry::new(LocalMagicSite::Barrow, "Barrow")
                .about("An earthen burial tumulus preserving dry salt-bound memory on a heath."),
            craft: Craft::Salt,
            barrows_only: true,
            rule: "ground",
            shape: FormationShape::TerrainContour,
            earthwork_share: 0.11,
            base_weight: 0.45,
            volcanic_boost: 0.,
            fault_boost: 0.,
            basin_boost: 0.4,
            coastal_boost: 0.4,
            water_boost: 0.2,
            ice_boost: 0.,
            wind_threshold_m_s: 0.,
            wind_boost: 0.3,
            aridity_boost: 0.5,
            moisture_boost: 0.,
            cold_boost: 0.,
            parent_craft_boost: 2.4,
            rival_craft_boost: 0.,
            requires_coast: false,
            requires_water: false,
        },
        LocalMagicSiteFacts {
            entry: Entry::new(LocalMagicSite::RootHollow, "Root hollow")
                .about("A spring-fed valley pocket where deep soil and sap-vitality concentrate."),
            craft: Craft::Greenwood,
            barrows_only: false,
            rule: "wellspring",
            shape: FormationShape::ValleySeep,
            earthwork_share: -0.03,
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
            barrows_only: false,
            rule: "stand",
            shape: FormationShape::TerrainContour,
            earthwork_share: 0.0,
            base_weight: 0.12,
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
                "A localized pocket of spatial strain where rival magical fields brush close.",
            ),
            craft: Craft::Veil,
            barrows_only: false,
            rule: "tear",
            shape: FormationShape::TerrainContour,
            earthwork_share: 0.0,
            base_weight: 0.12,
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
            barrows_only: false,
            rule: "line",
            shape: FormationShape::TerrainContour,
            earthwork_share: 0.04,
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

/// A realized localized magical locus record mirrored for magic raster splatting.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
            "volcano must strongly boost Fire thermal fissures"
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
            LocalMagicSite::GlassVein.item().weight(&dry_basin)
                > LocalMagicSite::GlassVein.item().weight(&wet_hill) * 5.,
            "dry basin must strongly boost Salt glass veins"
        );

        let barrow_heath = LocalMagicGround {
            craft: Craft::Salt,
            barrows: true,
            parent_craft_strength: 0.7,
            ..LocalMagicGround::typical()
        };
        assert!(
            LocalMagicSite::Barrow.item().weight(&barrow_heath) > 1.0
                && LocalMagicSite::GlassVein.item().weight(&barrow_heath) == 0.,
            "barrow ground must weigh individual barrows exclusively"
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
            "high wind + cold ridge must strongly boost Aurora rime spires"
        );
    }
}
