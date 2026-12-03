//! The seven magical crafts. Each is a process of its own on its own medium: a stock
//! moves through that medium, gathers into landscapes and changes the world. A craft
//! runs where its medium and sources exist in the causal chain and reads everything made
//! before it; the later of two crafts resolves where they meet. Later processes read the
//! crafts through [`Magic`], and the world's own products through the changes the crafts
//! command of them.
use crate::{
    hydrology::{Amendment, StationGrid},
    magic_foundations::Source,
    spatial::Point,
    stage::ProcessFeature,
};
use atlas_map::{Geometry, Id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod aurora;
mod fire;
mod greenwood;
mod hallowed;
pub(crate) mod lattice;
mod meeting;
mod pressure;
mod salt;
#[cfg(test)]
pub(crate) mod testing;
mod veil;
mod view;
pub use view::{GroundAlteration, Magic};

/// The ground a craft runs on: the drainage station lattice sampled on the terrain as
/// ice, water and every earlier owner left it.
pub(crate) struct Ground<'a> {
    pub d: &'a crate::hydrology::Domain<'a>,
    pub m: &'a crate::hydrology::Mesh,
    pub seed: u64,
}
/// Realize one craft process on its ground from the terrain and the products it declares
/// among its reads.
pub(crate) fn realize(
    ground: &Ground<'_>,
    terrain: &crate::elevation::Terrain,
    up: &crate::geography::Upstream<'_>,
    c: &CraftControls,
    parent: Option<&CraftProduct>,
) -> Result<CraftProduct, String> {
    use crate::geography::Owned;
    if c.strength == 0. {
        return Ok(CraftProduct::default());
    }
    let mut out = match up.owner() {
        FireCraft::ID => fire::realize(ground, terrain, up, c)?,
        AuroraCraft::ID => aurora::realize(ground, up, c)?,
        PressureCraft::ID => pressure::realize(ground, up, c)?,
        SaltCraft::ID => salt::realize(ground, up, c)?,
        BarrowCraft::ID => salt::barrows(ground, up, c)?,
        GreenwoodCraft::ID => greenwood::realize(ground, up, c)?,
        VeilCraft::ID => veil::realize(ground, up, c)?,
        HallowedCraft::ID => hallowed::realize(ground, up, c)?,
        owner => return Err(format!("{owner} is not a magical craft")),
    };
    if let Some(parent) = parent {
        out.inherit(ground.d, parent)?;
    }
    out.protect(ground.d.kernel, c)?;
    out.answer(ground.d.kernel, c)?;
    Ok(out)
}
impl CraftProduct {
    /// A refined region keeps its parent's landscapes where they reach it, so its edge
    /// meets the world around it; what the region adds of its own lies alongside.
    fn inherit(
        &mut self,
        d: &crate::hydrology::Domain<'_>,
        parent: &CraftProduct,
    ) -> Result<(), String> {
        let own: std::collections::BTreeSet<_> = self.landscapes.iter().map(|s| s.id).collect();
        for old in parent.landscapes.iter().filter(|s| !own.contains(&s.id)) {
            if let Some(geometry) = d.clip(&old.geometry)? {
                self.landscapes.push(Landscape {
                    geometry,
                    ..old.clone()
                });
            }
        }
        Ok(())
    }
    /// Ground an author protects keeps out of the changes the craft makes to the world.
    fn protect(
        &mut self,
        k: &dyn atlas_map::spatial::SpatialKernel,
        c: &CraftControls,
    ) -> Result<(), String> {
        if c.protected.is_empty() {
            return Ok(());
        }
        let mut kept = vec![];
        for mut x in self.changes.drain(..) {
            let mut g = Some(x.geometry().clone());
            for mask in &c.protected {
                if let Some(shape) = g {
                    g = k.overlay(&shape, mask, atlas_map::spatial::Overlay::Difference)?;
                }
            }
            if let Some(g) = g {
                *x.geometry_mut() = g;
                kept.push(x);
            }
        }
        self.changes = kept;
        Ok(())
    }
    /// Each author request the craft could not meet: an error when it was required, a
    /// notice otherwise.
    fn answer(
        &mut self,
        k: &dyn atlas_map::spatial::SpatialKernel,
        c: &CraftControls,
    ) -> Result<(), String> {
        for r in &c.requests {
            let near = Geometry::Point {
                coordinates: atlas_map::Position::XY(r.near),
            };
            let mut met = false;
            if let Some(reaction) = r.reaction {
                for m in self.meetings.iter().filter(|m| m.reaction == reaction) {
                    met |= k.distance(&near, &m.geometry)? <= r.within_m;
                }
            } else {
                for s in &self.landscapes {
                    let kind = r.landscape.is_none_or(|kind| kind == s.kind);
                    met |= kind && k.distance(&near, &s.geometry)? <= r.within_m;
                }
            }
            if met {
                continue;
            }
            let reason =
                "No landscape of this craft with its source and medium in the requested area";
            if r.required {
                return Err(format!("{}: {reason}", r.id));
            }
            self.notices.insert(r.id, reason.into());
        }
        Ok(())
    }
}

/// The seven crafts, in the order the causal chain realizes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Craft {
    Fire,
    Aurora,
    Pressure,
    Salt,
    Greenwood,
    Veil,
    Hallowed,
}

/// What people did that a craft grows from: maintained boundaries for Hallowed, mass
/// death for Salt, and old groves and peat for Greenwood.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PracticeKind {
    MaintainedBoundary,
    DeathSite,
    AncientGrove,
    Peat,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub id: Id,
    pub evidence: Id,
    pub kind: PracticeKind,
    pub geometry: Geometry,
    pub reach_m: f64,
    pub strength: f64,
}

/// An author's request that a landscape or a meeting lie near a place.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: Id,
    pub near: Point,
    pub within_m: f64,
    pub required: bool,
    pub landscape: Option<LandscapeKind>,
    pub reaction: Option<Reaction>,
    pub paired_door: bool,
}
/// How strongly and how far one craft works in a world, the ground an author keeps
/// from it, and the landscapes the author asks of it. A strength of zero leaves the
/// craft out of the world.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CraftControls {
    pub strength: f64,
    pub extent: f64,
    pub protected: Vec<Geometry>,
    pub requests: Vec<Request>,
}
impl Default for CraftControls {
    fn default() -> Self {
        Self {
            strength: 1.,
            extent: 1.,
            protected: vec![],
            requests: vec![],
        }
    }
}
impl CraftControls {
    pub fn validate(&self) -> Result<(), String> {
        if !self.strength.is_finite()
            || !self.extent.is_finite()
            || self.extent <= 0.
            || self.strength < 0.
        {
            return Err("A craft's extent must be positive and its strength nonnegative".into());
        }
        for r in &self.requests {
            if r.id == Id::NIL
                || !r.within_m.is_finite()
                || r.within_m < 0.
                || !r.near.iter().all(|v| v.is_finite())
            {
                return Err(
                    "A magical landscape request needs an identity and finite search area".into(),
                );
            }
        }
        Ok(())
    }
}

/// The landscapes the crafts make.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LandscapeKind {
    ActiveVein,
    SpentVein,
    EmberGround,
    ThawBelt,
    FallenDebris,
    WarmRiver,
    CoreGravel,
    ChargedIce,
    RimeGround,
    RelictColdValley,
    MeltLine,
    CrushShore,
    FogCoast,
    ShelteredWake,
    StormTrack,
    SaltPan,
    GlassFlat,
    BrineSeep,
    BrineDust,
    Sabkha,
    BarrowHeath,
    Deepwood,
    WendingFen,
    WellMeadow,
    OasisChain,
    Door,
    WildZone,
    WardInterior,
    WardRim,
}
impl LandscapeKind {
    pub fn craft(self) -> Craft {
        use LandscapeKind::*;
        match self {
            ActiveVein | SpentVein | EmberGround | ThawBelt | FallenDebris | WarmRiver
            | CoreGravel => Craft::Fire,
            ChargedIce | RimeGround | RelictColdValley | MeltLine => Craft::Aurora,
            CrushShore | FogCoast | ShelteredWake | StormTrack => Craft::Pressure,
            SaltPan | GlassFlat | BrineSeep | BrineDust | Sabkha | BarrowHeath => Craft::Salt,
            Deepwood | WendingFen | WellMeadow | OasisChain => Craft::Greenwood,
            Door | WildZone => Craft::Veil,
            WardInterior | WardRim => Craft::Hallowed,
        }
    }
    fn name(self) -> String {
        serde_json::json!(self)
            .as_str()
            .unwrap_or("landscape")
            .to_owned()
    }
}
/// Ground a craft's stock gathered on: the share of the craft's landscape kind there, its
/// source and the carrier it reached the ground through.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Landscape {
    pub id: Id,
    pub source: Id,
    pub carrier: Id,
    pub kind: LandscapeKind,
    pub geometry: Geometry,
    pub strength: f64,
    pub reach_m: f64,
}
impl Landscape {
    pub fn craft(&self) -> Craft {
        self.kind.craft()
    }
}
/// What happens where two crafts meet: a process of its own, never a net of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reaction {
    CrackedRim,
    SteamShore,
    RotHalo,
    ScaldedSpring,
    BurntClean,
    BreachedCoast,
    FrozenForest,
    PreservedDead,
    SaltedSpring,
    FogSabkha,
    DyingTrees,
    /// Another craft's ground inside a Hallowed ward, held weaker there.
    Warded,
    /// The same craft's force gathered at the ward's rim instead.
    WardEdge,
    /// A Veil door inside a ward, sealed.
    SealedDoor,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: Id,
    pub first: Id,
    pub second: Id,
    pub reaction: Reaction,
    pub geometry: Geometry,
    pub strength: f64,
}
/// A tear in space where crafts strain against each other: the landscape it opens, the
/// point it opens at, the door it pairs with if it is stable, or the ground of its wild
/// zone as another survey finds it if it is not.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tear {
    pub id: Id,
    pub point: Point,
    pub partner: Option<Id>,
    pub alternate: Option<Geometry>,
}
/// A change a craft commands of a product it does not own; the owner's effective
/// product applies it for every later reader.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorldChange {
    /// Rock altered at the surface without moving.
    Rock {
        cause: Id,
        geometry: Geometry,
        alteration: GroundAlteration,
    },
    /// A reach of river warmed by the ground it crosses.
    WarmWater {
        cause: Id,
        reach: Id,
        geometry: Geometry,
        warming_c: f64,
    },
    /// Banks bound by roots, where a river runs through living ground.
    RootedBanks {
        cause: Id,
        reach: Id,
        geometry: Geometry,
    },
    /// Ice that lasts beyond its climate: the share of its melt it keeps.
    PreserveIce {
        cause: Id,
        ice: Id,
        geometry: Geometry,
        fraction: f64,
    },
    /// Ice melted away by the ground beneath it.
    MeltIce {
        cause: Id,
        ice: Id,
        geometry: Geometry,
    },
    /// Land worn away into the sea.
    Coast { cause: Id, geometry: Geometry },
}
impl WorldChange {
    pub fn cause(&self) -> Id {
        match self {
            Self::Rock { cause, .. }
            | Self::WarmWater { cause, .. }
            | Self::RootedBanks { cause, .. }
            | Self::PreserveIce { cause, .. }
            | Self::MeltIce { cause, .. }
            | Self::Coast { cause, .. } => *cause,
        }
    }
    /// What the change alters, for revision lineage: the carrier when it has one.
    pub fn target(&self) -> Option<Id> {
        match self {
            Self::Rock { .. } | Self::Coast { .. } => None,
            Self::WarmWater { reach, .. } | Self::RootedBanks { reach, .. } => Some(*reach),
            Self::PreserveIce { ice, .. } | Self::MeltIce { ice, .. } => Some(*ice),
        }
    }
    pub fn geometry(&self) -> &Geometry {
        match self {
            Self::Rock { geometry, .. }
            | Self::WarmWater { geometry, .. }
            | Self::RootedBanks { geometry, .. }
            | Self::PreserveIce { geometry, .. }
            | Self::MeltIce { geometry, .. }
            | Self::Coast { geometry, .. } => geometry,
        }
    }
    fn geometry_mut(&mut self) -> &mut Geometry {
        match self {
            Self::Rock { geometry, .. }
            | Self::WarmWater { geometry, .. }
            | Self::RootedBanks { geometry, .. }
            | Self::PreserveIce { geometry, .. }
            | Self::MeltIce { geometry, .. }
            | Self::Coast { geometry, .. } => geometry,
        }
    }
}
/// A craft's stock on the drainage stations, read anywhere by interpolation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CraftField {
    pub grid: StationGrid,
    pub stock: Vec<f32>,
}
impl CraftField {
    pub fn at(&self, p: Point) -> f64 {
        self.grid.blend(&self.stock, p)
    }
}
/// How a craft changes the air over the ground it holds, station by station: degrees
/// warmer (below nought, cooler) and millimetres more water a year.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AirChange {
    pub grid: StationGrid,
    pub warming_c: Vec<f32>,
    pub wetting_mm: Vec<f32>,
}
/// What one craft made of a map.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CraftProduct {
    pub field: Option<CraftField>,
    pub air: Option<AirChange>,
    pub landscapes: Vec<Landscape>,
    pub meetings: Vec<Meeting>,
    /// Sources this craft bound to the medium it realized them in.
    pub bindings: Vec<Source>,
    pub changes: Vec<WorldChange>,
    /// Ground the craft moved.
    pub earthworks: Vec<Amendment>,
    /// Veil's tears: each a door with its partner far off, or a wild zone with the
    /// ground as another survey finds it.
    #[serde(default)]
    pub tears: Vec<Tear>,
    pub notices: BTreeMap<Id, String>,
}
impl CraftProduct {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .landscapes
            .iter()
            .map(|s| ProcessFeature {
                id: s.id,
                layer: "magic",
                kind: s.kind.name(),
                geometry: s.geometry.clone(),
                attributes: serde_json::json!({
                    "system": s.craft(), "source": s.source, "carrier": s.carrier,
                    "strength": s.strength, "reachMetres": s.reach_m,
                    "tear": self.tears.iter().find(|t| t.id == s.id),
                }),
            })
            .collect();
        out.extend(self.meetings.iter().map(|m| ProcessFeature {
            id: m.id,
            layer: "magic",
            kind: serde_json::json!(m.reaction)
                .as_str()
                .unwrap_or("confluence")
                .into(),
            geometry: m.geometry.clone(),
            attributes: serde_json::json!({
                "first": m.first, "second": m.second, "strength": m.strength, "confluence": true,
            }),
        }));
        // Rock the craft altered at the surface shows with the geology.
        out.extend(self.changes.iter().filter_map(|x| {
            let WorldChange::Rock {
                cause,
                geometry,
                alteration,
            } = x
            else {
                return None;
            };
            Some(ProcessFeature {
                id: Id::v5(*cause, b"surface alteration"),
                layer: "geology",
                kind: serde_json::json!(alteration).as_str()?.to_owned(),
                geometry: geometry.clone(),
                attributes: serde_json::json!({ "cause": cause }),
            })
        }));
        out
    }
}

macro_rules! craft_owners {
    ($($ty:ident => $craft:ident),+ $(,)?) => {$(
        #[doc = concat!("The ", stringify!($craft), " craft's landscapes of a map.")]
        #[derive(Clone, Debug, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $ty(pub CraftProduct);
        impl $ty {
            pub const CRAFT: Craft = Craft::$craft;
            pub fn features(&self) -> Vec<ProcessFeature> {
                self.0.features()
            }
        }
        impl std::ops::Deref for $ty {
            type Target = CraftProduct;
            fn deref(&self) -> &CraftProduct {
                &self.0
            }
        }
        impl From<CraftProduct> for $ty {
            fn from(p: CraftProduct) -> Self {
                Self(p)
            }
        }
    )+};
}
craft_owners! {
    FireCraft => Fire,
    AuroraCraft => Aurora,
    PressureCraft => Pressure,
    SaltCraft => Salt,
    BarrowCraft => Salt,
    GreenwoodCraft => Greenwood,
    VeilCraft => Veil,
    HallowedCraft => Hallowed,
}
