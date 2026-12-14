//! The crafts as a later process reads them: every craft made before it, together.
use super::*;
use crate::{
    geography::{Owned, Upstream},
    geology::Geology,
    hydrology::{HydroFeature, IceGeography, WaterNetwork},
    magic_foundations::MagicSources,
    processes::ProcessId,
};
use atlas_map::{
    spatial::{Overlay, Predicate, SpatialKernel},
    Position,
};
use serde_json::json;

/// How a craft altered rock at the surface without moving it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GroundAlteration {
    BakedRock,
    WeakenedRock,
    SteamFractures,
    RootBinding,
    BrineCrust,
}

/// The crafts present to one reader, each with the owner that made it.
pub struct Magic<'a> {
    crafts: Vec<(ProcessId, &'a CraftProduct)>,
}
/// How the crafts' landscapes change the air at points: within one craft the landscape
/// that changes it most, nested landscapes reading their innermost; the crafts together.
pub struct AirReader<'a> {
    changing: Vec<&'a Landscape>,
    index: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
}
impl AirReader<'_> {
    /// Degrees warmer and millimetres a year wetter the crafts make the air at `p`.
    pub fn at(&self, p: Point) -> Result<(f64, f64), String> {
        let here = self.index.covering(Position::XY(p))?;
        let mut each: BTreeMap<Craft, (f64, f64)> = BTreeMap::new();
        for i in here {
            let (warming, wetting) = self.changing[i].air();
            let held = each.entry(self.changing[i].craft()).or_default();
            if warming.abs() > held.0.abs() {
                held.0 = warming;
            }
            held.1 = held.1.max(wetting);
        }
        Ok(each
            .values()
            .fold((0., 0.), |(t, w), (a, b)| (t + a, w + b)))
    }
}
macro_rules! each_craft {
    ($f:ident) => {
        [
            $f::<FireCraft>,
            $f::<AuroraCraft>,
            $f::<PressureCraft>,
            $f::<SaltCraft>,
            $f::<GreenwoodCraft>,
            $f::<VeilCraft>,
            $f::<BarrowCraft>,
            $f::<HallowedCraft>,
        ]
    };
}
fn declared<'a, T>(up: &Upstream<'a>) -> Result<Option<(ProcessId, &'a CraftProduct)>, String>
where
    T: Owned + std::ops::Deref<Target = CraftProduct> + 'static,
{
    if !up.reads(T::ID) {
        return Ok(None);
    }
    Ok(up.optional::<T>()?.map(|t| (T::ID, &**t)))
}
fn present<T>(g: &Geology) -> Option<(ProcessId, &CraftProduct)>
where
    T: Owned + std::ops::Deref<Target = CraftProduct> + 'static,
{
    T::get(g).map(|t| (T::ID, &**t))
}
impl<'a> Magic<'a> {
    /// Every craft the reading process declares among its reads and the map has made.
    pub fn read(up: &Upstream<'a>) -> Result<Self, String> {
        let mut crafts = vec![];
        for read in each_craft!(declared) {
            crafts.extend(read(up)?);
        }
        Ok(Self { crafts })
    }
    /// Every craft the map has made, as the published map shows them.
    pub fn of(g: &'a Geology) -> Self {
        Self {
            crafts: each_craft!(present)
                .into_iter()
                .filter_map(|read| read(g))
                .collect(),
        }
    }
    #[cfg(test)]
    pub(crate) fn from_products(crafts: Vec<(ProcessId, &'a CraftProduct)>) -> Self {
        Self { crafts }
    }
    pub fn is_empty(&self) -> bool {
        self.crafts.is_empty()
    }
    /// The owners of the crafts present, with what each made.
    pub fn crafts(&self) -> impl Iterator<Item = (ProcessId, &'a CraftProduct)> + '_ {
        self.crafts.iter().copied()
    }
    pub fn landscapes(&self) -> impl Iterator<Item = &'a Landscape> + '_ {
        self.crafts.iter().flat_map(|(_, c)| &c.landscapes)
    }
    pub fn meetings(&self) -> impl Iterator<Item = &'a Meeting> + '_ {
        self.crafts.iter().flat_map(|(_, c)| &c.meetings)
    }
    pub fn changes(&self) -> impl Iterator<Item = (ProcessId, &'a WorldChange)> + '_ {
        self.crafts
            .iter()
            .flat_map(|(owner, c)| c.changes.iter().map(move |x| (*owner, x)))
    }
    /// A reader of how the crafts' landscapes change the air.
    pub fn air(&self, k: &'a dyn SpatialKernel) -> Result<AirReader<'a>, String> {
        let changing: Vec<&'a Landscape> =
            self.landscapes().filter(|s| s.air() != (0., 0.)).collect();
        let shapes: Vec<Geometry> = changing.iter().map(|s| s.geometry.clone()).collect();
        Ok(AirReader {
            index: k.index(&shapes)?,
            changing,
        })
    }
    /// Early source records with the crafts' bindings read in place of the same origin.
    pub fn effective_sources(&self, early: &MagicSources) -> MagicSources {
        let mut effective = early.clone();
        for binding in self.crafts.iter().flat_map(|(_, c)| &c.bindings) {
            if let Some(slot) = effective.records.iter_mut().find(|s| s.id == binding.id) {
                *slot = binding.clone();
            } else {
                effective.records.push(binding.clone());
            }
        }
        effective
    }
    /// The water network with the crafts' warm reaches and root-bound banks.
    pub fn effective_water(
        &self,
        k: &dyn SpatialKernel,
        base: &WaterNetwork,
    ) -> Result<WaterNetwork, String> {
        let mut water = base.clone();
        for (_, change) in self.changes() {
            let (cause, reach, kind, attr, area) = match change {
                WorldChange::WarmWater {
                    cause,
                    reach,
                    geometry,
                    warming_c,
                } => (
                    cause,
                    reach,
                    "warm-water",
                    ("warmingC", json!(warming_c)),
                    geometry,
                ),
                WorldChange::RootedBanks {
                    cause,
                    reach,
                    geometry,
                } => (
                    cause,
                    reach,
                    "root-bound-banks",
                    ("reach", json!(reach)),
                    geometry,
                ),
                _ => continue,
            };
            let Some(r) = base.reaches.iter().find(|r| r.id == *reach) else {
                continue;
            };
            let (Some(line), Some(poly)) = (
                super::linear_only(r.geometry.clone()),
                atlas_map::regions::polygon(area.clone()),
            ) else {
                continue;
            };
            let Some(g) = k
                .overlay(&line, &poly, Overlay::Intersection)?
                .and_then(super::linear_only)
            else {
                continue;
            };
            if k.length(&g)? <= 0. {
                continue;
            }
            water.landforms.push(HydroFeature {
                id: Id::v5(*cause, kind.as_bytes()),
                cause: *cause,
                kind: kind.into(),
                layer: "rivers".into(),
                geometry: g,
                attributes: [("carrier".into(), json!(reach)), (attr.0.into(), attr.1)].into(),
                subject: Default::default(),
            });
        }
        // Springs rising inside craft landscapes or confluences stay ordinary `spring` features
        // carrying a `ManifestationOf` link and craft attribute rather than separate clone kinds.
        let craft_zones: Vec<(Id, Craft, &Geometry)> = self
            .landscapes()
            .map(|l| (l.id, l.craft(), &l.geometry))
            .collect();
        for f in &mut water.landforms {
            if f.kind != "spring" {
                continue;
            }
            for &(zone_id, craft, geom) in &craft_zones {
                if k.relation(geom, &f.geometry, Predicate::Covers)? {
                    f.attributes.insert("craft".into(), json!(craft));
                    f.subject = f.subject.clone().with_place_id(f.id).with_relation(
                        crate::resolution::SemanticRelation::ManifestationOf { cause: zone_id },
                    );
                    break;
                }
            }
        }
        Ok(water)
    }
    /// The ice with what the crafts preserved of it beyond its climate.
    pub fn effective_ice(
        &self,
        k: &dyn SpatialKernel,
        base: &IceGeography,
    ) -> Result<IceGeography, String> {
        let mut ice = base.clone();
        // Ice melted from beneath leaves its record and lies as thawed ground.
        for (_, change) in self.changes() {
            let WorldChange::MeltIce {
                cause,
                ice: target,
                geometry,
            } = change
            else {
                continue;
            };
            let Some(idx) = ice.records.iter().position(|r| r.id == *target) else {
                continue;
            };
            let Some(thawed) = super::areal_overlay(
                k,
                &ice.records[idx].geometry,
                geometry,
                Overlay::Intersection,
            )?
            else {
                continue;
            };
            let layer = ice.records[idx].layer.clone();
            match super::areal_overlay(
                k,
                &ice.records[idx].geometry,
                geometry,
                Overlay::Difference,
            )? {
                Some(left) => ice.records[idx].geometry = left,
                None => {
                    ice.records.remove(idx);
                }
            }
            ice.records.push(HydroFeature {
                id: Id::v5(*cause, b"thawed-ground"),
                cause: *cause,
                kind: "thawed-ground".into(),
                layer,
                geometry: thawed,
                attributes: [("carrier".into(), json!(target))].into(),
                subject: Default::default(),
            });
        }
        let mut retained = BTreeMap::<Id, f64>::new();
        let mut melt = vec![1f64; base.meltwater.len()];
        for (_, change) in self.changes() {
            let WorldChange::PreserveIce {
                cause,
                ice: target,
                geometry,
                fraction,
            } = change
            else {
                continue;
            };
            let Some(r) = base.records.iter().find(|r| r.id == *target) else {
                continue;
            };
            let Some(inside) =
                super::areal_overlay(k, &r.geometry, geometry, Overlay::Intersection)?
            else {
                continue;
            };
            let f = fraction.clamp(0., 1.);
            for (i, m) in base.meltwater.iter().enumerate() {
                let here = Geometry::Point {
                    coordinates: Position::XY(m.point),
                };
                if k.relation(&inside, &here, Predicate::Covers)? {
                    melt[i] = melt[i].min(1. - f);
                }
            }
            let share = k.area(&inside)? / k.area(&r.geometry)?.max(1.);
            let kept = retained.entry(r.id).or_default();
            *kept = kept.max(f * share);
            ice.records.push(HydroFeature {
                id: Id::v5(*cause, b"preserved-ice"),
                cause: *cause,
                kind: "preserved-ice".into(),
                layer: r.layer.clone(),
                geometry: inside,
                attributes: [
                    ("carrier".into(), json!(r.id)),
                    ("retainedFraction".into(), json!(f)),
                ]
                .into(),
                subject: Default::default(),
            });
        }
        for r in &mut ice.records {
            if let Some(f) = retained.get(&r.id) {
                r.attributes.insert("retainedFraction".into(), json!(f));
            }
        }
        for (m, kept) in ice.meltwater.iter_mut().zip(melt) {
            m.volume_m3_year *= kept;
        }
        Ok(ice)
    }
}
