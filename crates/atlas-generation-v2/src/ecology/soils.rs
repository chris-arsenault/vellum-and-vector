//! Soils: the rooting ground of every place, and the soil lands a map shows.
//!
//! Every natural region holds a catena: one soil for each of its five levels, floor to
//! crest, each formed on its parent — the region's rock, or what water, ice or wind
//! laid over it — under the air at that level, on that level's slope and height above
//! the region's lowest ground. A crest keeps thin, quick-draining soil; a foot gathers
//! what creeps down; a floor holds what rivers and lakes laid. Each body — a river's
//! plain, a salt pan, an old lake bed, a volcano, a craft's landscape — holds its own
//! catena on its own ground. The rock, deposit and soil catalogues (`atlas-materials`)
//! own the facts: how fast a rock weathers and what it leaves, what a deposit brings,
//! and how a kind is told from its properties.
//!
//! The wind lays loess as a sheet downwind of the dry and ice-scoured ground it lifts
//! silt from (`wind`); a place mostly under a sheet takes loess as its parent.
//!
//! A point's soil is the soil of the place holding it, at the level its height stands
//! at in that place. A refined map reads the same rock, deposits and climate and keeps
//! its parent's sheets and lands, so it agrees with the world where both see the same
//! ground.
use super::*;
use atlas_map::spatial::Overlay;
pub use crate::materials::{Deposit, SlopePosition, Soil, SoilKind, WaterSource};
use crate::materials::{Parent, Rock};
use hillslope::{Ground, Hillslope};

mod catena;
mod hillslope;
mod publish;
#[cfg(test)]
mod tests;
mod wind;
pub use catena::Catena;
pub use publish::{Bodies, SoilRegion};
pub use wind::LoessSheet;

/// What kind of water a place's drainage reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outlet {
    River,
    Lake,
    SaltLake,
    Sea,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SoilControls {
    pub fertility: f64,
    /// How sharply depth and drainage follow a place's levels, crest to floor.
    pub contrast: f64,
    pub zones: Vec<Zone<SoilKind>>,
}
impl Default for SoilControls {
    fn default() -> Self {
        Self {
            fertility: 0.55,
            contrast: 0.65,
            zones: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Soils {
    /// Each place's catena: the natural regions' in their order, then the bodies'.
    pub catenas: Vec<Catena>,
    /// The loess the wind laid.
    pub sheets: Vec<LoessSheet>,
    pub zones: Vec<Zone<SoilKind>>,
    /// The soil lands the map shows.
    pub regions: Vec<SoilRegion>,
}
/// Soils found by a point: the place holding it, at the level its height stands at.
pub struct SoilQuery<'a> {
    soils: &'a Soils,
    natural: &'a NaturalRegions,
    places: Places<'a>,
    zones: Zones<'a, SoilKind>,
}
impl SoilQuery<'_> {
    /// The soil of the place holding `p`, on the level most of that place stands at.
    pub fn at(&self, p: Point) -> Result<Option<Soil>, String> {
        self.soil(p, None)
    }
    /// The soil at `p`, ground `height_m` high.
    pub fn at_height(&self, p: Point, height_m: f64) -> Result<Option<Soil>, String> {
        self.soil(p, Some(height_m))
    }
    fn soil(&self, p: Point, height_m: Option<f64>) -> Result<Option<Soil>, String> {
        let Some(place) = self.places.at(p)? else {
            return Ok(None);
        };
        let catena = &self.soils.catenas[index(self.natural, place)];
        let soil = match height_m {
            Some(h) => catena.at(self.natural.conditions(place).position_at(h)),
            None => catena.dominant(),
        };
        let Some(soil) = soil else {
            return Ok(None);
        };
        Ok(Some(match self.zones.at(p)? {
            Some(zone) => zone.kind.impose(soil),
            None => soil,
        }))
    }
}
/// A place's catena in a map's list.
fn index(natural: &NaturalRegions, place: Place) -> usize {
    match place {
        Place::Region(r) => r,
        Place::Body(b) => natural.regions.len() + b,
    }
}
impl Soils {
    pub fn query<'a>(
        &'a self,
        k: &'a dyn SpatialKernel,
        natural: &'a NaturalRegions,
    ) -> Result<SoilQuery<'a>, String> {
        Ok(SoilQuery {
            soils: self,
            natural,
            places: natural.places(k)?,
            zones: Zones::new(k, &self.zones)?,
        })
    }
    /// A place's catena.
    pub fn catena(&self, natural: &NaturalRegions, place: Place) -> &Catena {
        &self.catenas[index(natural, place)]
    }
    /// The soils of `d`'s map, under the prevailing wind `wind` gives at a point in
    /// metres a second east and north.
    pub fn generate(
        d: &Domain<'_>,
        wind: &dyn Fn(Point) -> Result<Point, String>,
        bodies: Bodies<'_>,
        c: &SoilControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[c.contrast, c.fertility])?;
        let natural = bodies
            .natural
            .ok_or("Soils form on the map's natural regions")?;
        // Authored ground in a refined region carries on from its parent.
        let mut zones: Vec<Zone<SoilKind>> = parent
            .map(|p| {
                p.zones
                    .iter()
                    .filter(|z| !c.zones.iter().any(|own| own.id == z.id))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        zones.extend(c.zones.iter().cloned());
        let sheets = wind::Sheets { d, natural, wind }.lay(parent.map(|p| &p.sheets[..]))?;
        let catenas = natural
            .every_place()
            .map(|place| {
                catena::Forming {
                    d,
                    natural,
                    sheets: &sheets,
                    c,
                }
                .catena(place)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut soils = Self {
            catenas,
            sheets,
            zones,
            ..Self::default()
        };
        soils.regions = publish::Placing {
            d,
            natural,
            soils: &soils,
        }
        .lands(parent)?;
        Ok(soils)
    }
}
