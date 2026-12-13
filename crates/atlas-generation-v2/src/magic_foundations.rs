//! Geological origins of magic and their early physical forcing.
use crate::{elevation::Terrain, spatial::Point, stage::ProcessFeature};
use atlas_catalogue::Closed;
use atlas_map::{spatial::SpatialKernel, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use serde_json::json;

mod composition;
mod forcing;
pub use forcing::{EarlyForcing, SourceForcing};

pub const PRODUCT: &str = "magic-source-records";
pub const WORLD: &str = "world-source-composition";
pub const REGIONAL: &str = "regional-source-realization";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SourceKind {
    FireVein,
    FallenCore,
    PressureLocus,
    AuroraSupply,
    GreenwoodAquifer,
    SaltBasin,
    IceCharge,
    LivingSpring,
    Brine,
    Interference,
    MaintainedBoundary,
}
impl SourceKind {
    pub fn domain(self) -> &'static str {
        match self {
            Self::FireVein | Self::FallenCore => "fire",
            Self::PressureLocus => "pressure",
            Self::AuroraSupply | Self::IceCharge => "aurora",
            Self::GreenwoodAquifer | Self::LivingSpring => "greenwood",
            Self::SaltBasin | Self::Brine => "salt",
            Self::Interference => "veil",
            Self::MaintainedBoundary => "hallowed",
        }
    }
    pub fn rule(self) -> &'static str {
        match self {
            Self::FireVein => "mineral-vein",
            Self::FallenCore => "fallen-cores",
            Self::PressureLocus => "deep-rays",
            Self::AuroraSupply => "deposition-potential",
            Self::GreenwoodAquifer => "aquifer-potential",
            Self::SaltBasin => "brine-potential",
            Self::IceCharge => "ice-charge",
            Self::LivingSpring => "living-spring",
            Self::Brine => "brine",
            Self::Interference => "interference",
            Self::MaintainedBoundary => "maintained-boundary",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "medium",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SourceBody {
    FracturedRock {
        warming_c: f64,
        relict: bool,
    },
    ImpactDebris {
        stock_kg: f64,
    },
    DeepWater {
        pressure: f64,
        reflections: Vec<Point>,
    },
    SkyDeposition {
        supply: f64,
    },
    AquiferPotential,
    ClosedBasinPotential,
    ChargedIce {
        ice: Id,
    },
    GroundwaterSpring {
        spring: Id,
    },
    BrineDeposit {
        basin_or_burial: Id,
    },
    Tear {
        first: Id,
        second: Id,
    },
    Maintained {
        community: Id,
    },
}
impl SourceBody {
    pub fn kind(&self) -> SourceKind {
        use SourceKind::*;
        match self {
            Self::FracturedRock { .. } => FireVein,
            Self::ImpactDebris { .. } => FallenCore,
            Self::DeepWater { .. } => PressureLocus,
            Self::SkyDeposition { .. } => AuroraSupply,
            Self::AquiferPotential => GreenwoodAquifer,
            Self::ClosedBasinPotential => SaltBasin,
            Self::ChargedIce { .. } => IceCharge,
            Self::GroundwaterSpring { .. } => LivingSpring,
            Self::BrineDeposit { .. } => Brine,
            Self::Tear { .. } => Interference,
            Self::Maintained { .. } => MaintainedBoundary,
        }
    }
    pub fn potential(&self) -> bool {
        matches!(
            self,
            Self::SkyDeposition { .. } | Self::AquiferPotential | Self::ClosedBasinPotential
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: Id,
    pub evidence: Id,
    pub origin: Point,
    pub geometry: Geometry,
    /// Physical falloff around the support (not the length of a vein or ray).
    pub radius_m: f64,
    pub body: SourceBody,
    pub pinned: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceRequest {
    pub id: Id,
    pub kind: SourceKind,
    pub target: Geometry,
    pub within_m: f64,
    pub required: bool,
    /// Optional orientation of a mineral conduit or ocean ray, in radians.
    pub bearing: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceControls {
    /// Relative abundance of each lore domain; zero disables new origins.
    pub fire: f64,
    pub pressure: f64,
    pub aurora: f64,
    pub greenwood: f64,
    pub salt: f64,
    pub veil: f64,
    pub hallowed: f64,
    pub rarity: f64,
    pub strength: f64,
    pub vein_reach: f64,
    pub fallen_cores: f64,
    pub ray_reach: f64,
    pub ray_bearing: Option<f64>,
    pub deposition: f64,
    pub requests: Vec<SourceRequest>,
    pub pins: Vec<Source>,
}
impl Default for SourceControls {
    fn default() -> Self {
        Self {
            fire: 1.,
            pressure: 1.,
            aurora: 1.,
            greenwood: 1.,
            salt: 1.,
            veil: 1.,
            hallowed: 1.,
            rarity: 0.55,
            strength: 1.,
            vein_reach: 1.,
            fallen_cores: 0.7,
            ray_reach: 1.,
            ray_bearing: None,
            deposition: 1.,
            requests: vec![],
            pins: vec![],
        }
    }
}
impl SourceControls {
    fn abundance(&self, kind: SourceKind) -> f64 {
        match kind.domain() {
            "fire" => self.fire,
            "pressure" => self.pressure,
            "aurora" => self.aurora,
            "greenwood" => self.greenwood,
            "salt" => self.salt,
            "veil" => self.veil,
            _ => self.hallowed,
        }
    }
    fn validate(&self) -> Result<(), String> {
        if ![
            self.fire,
            self.pressure,
            self.aurora,
            self.greenwood,
            self.salt,
            self.veil,
            self.hallowed,
            self.strength,
            self.vein_reach,
            self.fallen_cores,
            self.ray_reach,
            self.deposition,
        ]
        .iter()
        .all(|v| v.is_finite() && *v >= 0.)
            || !(0.0..=1.).contains(&self.rarity)
            || self.ray_bearing.is_some_and(|x| !x.is_finite())
        {
            return Err(
                "Choose finite nonnegative source controls and rarity between zero and one".into(),
            );
        }
        for r in &self.requests {
            if r.id == Id::NIL
                || !r.within_m.is_finite()
                || r.within_m < 0.
                || r.bearing.is_some_and(|b| !b.is_finite())
            {
                return Err("A source request needs an identity and a valid physical search radius and direction".into());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceNotice {
    pub request: Id,
    pub required: bool,
    pub reason: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SourceBinding {
    pub request: Id,
    pub source: Id,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MagicSources {
    pub records: Vec<Source>,
    pub notices: Vec<SourceNotice>,
    #[serde(default)]
    pub bindings: Vec<SourceBinding>,
    pub periodic_width: Option<f64>,
}
impl MagicSources {
    pub fn generate(
        k: &dyn SpatialKernel,
        terrain: &Terrain,
        seed: u64,
        controls: &SourceControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        controls.validate()?;
        composition::generate(k, terrain, seed, controls, parent)
    }
    pub fn features(&self) -> impl Iterator<Item = ProcessFeature> + '_ {
        self.records.iter().map(|s| {
            let kind = s.body.kind();
            ProcessFeature {
                id: s.id,
                layer: "magic",
                kind: format!("{}:{}", kind.domain(), kind.rule()),
                geometry: s.geometry.clone(),
                attributes: json!({
                    "system": kind.domain(), "rule": kind.rule(),
                    "sourceOrigin": s.origin, "sourceBody": s.body, "evidence": s.evidence,
                    "radiusMetres": s.radius_m, "potential": s.body.potential(), "pinned": s.pinned
                }),
                subject: Default::default(),
            }
        })
    }
}

fn point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
fn line(points: impl IntoIterator<Item = Point>) -> Geometry {
    Geometry::LineString {
        coordinates: points.into_iter().map(Position::XY).collect(),
    }
}
