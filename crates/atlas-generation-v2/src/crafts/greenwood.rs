//! Greenwood: a life-sustaining force carried in sap and groundwater. It rises at springs
//! and lives on in old dense vegetation and deep peat, and spreads from root to root
//! through ground that can carry growth; bare rock, open water and ice stop it. Across dry
//! country it runs along the rivers in chains of oases. The ground decides how far it
//! goes: deep, moist, mild soil carries it furthest.
//!
//! Its spread is what shapes it, so its living ground is grown: fronts from every spring,
//! peat and old wood set out at once across rooting ground, each as fast as the ground
//! roots it, and stop where the vitality they carry falls below living. Within that
//! ground, dry country is well meadow about its springs and oasis elsewhere, poorly
//! drained ground is fen, and the rest is deepwood.
use super::{
    meeting::{meet, of_kinds},
    *,
};
use crate::{
    ecology::{Soil, SoilKind, Soils},
    forming::{corridor, form, halo, level, Contour, Extent, Seed, Style, Swell},
    geography::Upstream,
    hydrology::{IceGeography, WaterNetwork},
};
use atlas_map::{spatial::Overlay, Position};
#[cfg(test)]
#[path = "greenwood_tests.rs"]
mod tests;

/// Soil, in metres, deep enough for growth to root fully, and rain, in millimetres a year,
/// wet enough; the mean warmth from which growth roots at all, and the degrees above it
/// at which it roots fully.
const ROOTING_DEPTH_M: f64 = 1.;
const ROOTING_RAIN_MM: f64 = 900.;
const ROOTING_WARMTH_C: [f64; 2] = [2., 10.];
/// The vitality a spring gives the ground about it, old wet growth, and peat.
const SPRING: f64 = 1.;
const OLD_GROWTH: f64 = 0.5;
const PEAT: f64 = 0.7;
/// Rooting ground and rain that mark old dense growth, and the wetness that keeps peat.
const OLD_GROWTH_ROOTING: f64 = 0.8;
const OLD_GROWTH_RAIN_MM: f64 = 1_300.;
const PEAT_WETNESS: f64 = 0.6;
/// How well a perennial river carries roots through ground that otherwise could not.
const RIVERSIDE_ROOTING: f64 = 0.5;
/// Metres vitality carries through fully rooting ground before falling to a third, and
/// how unevenly its front advances, over swells this many of its reaches broad.
const REACH_M: f64 = 60_000.;
const ROUGHNESS: f64 = 0.55;
const ROUGH_SWELL: f64 = 0.5;
/// Vitality that marks Greenwood ground, soil drainage below which it is fen, rain below
/// which its ground is dry country, and the metres about a spring in dry country its
/// well meadow reaches.
const LIVING: f64 = 0.2;
const FEN_DRAINAGE: f64 = 0.28;
const DRY_RAIN_MM: f64 = 400.;
const WELL_MEADOW_M: f64 = 15_000.;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let natural = up.get::<crate::ecology::NaturalRegions>()?;
    let soils = up.get::<Soils>()?.query(g.k(), natural)?;
    let soil = |p: Point| soils.at(p);
    let grounds: Vec<(Id, Geometry)> = natural
        .every_place()
        .map(|place| {
            let (geometry, _, id) = natural.shape(place);
            (id, geometry.clone())
        })
        .collect();
    grow(
        g,
        &Inputs {
            water: up.get()?,
            ice: up.get()?,
            soil: &soil,
            grounds: &grounds,
            fire: up.optional::<FireCraft>()?.map(|x| &x.0),
            aurora: up.optional::<AuroraCraft>()?.map(|x| &x.0),
            pressure: up.optional::<PressureCraft>()?.map(|x| &x.0),
            salt: up.optional::<SaltCraft>()?.map(|x| &x.0),
        },
        c,
    )
}
/// What Greenwood reads of the world: the springs and rivers, the ice that stops it, the
/// soil at a point, the places of ground old wood and peat may hold, and the crafts it
/// meets.
pub(super) struct Inputs<'a> {
    pub water: &'a WaterNetwork,
    pub ice: &'a IceGeography,
    pub soil: &'a dyn Fn(Point) -> Result<Option<Soil>, String>,
    pub grounds: &'a [(Id, Geometry)],
    pub fire: Option<&'a CraftProduct>,
    pub aurora: Option<&'a CraftProduct>,
    pub pressure: Option<&'a CraftProduct>,
    pub salt: Option<&'a CraftProduct>,
}
pub(super) fn grow(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let mut out = CraftProduct::default();
    let Some(land) = g.land() else {
        return Ok(out);
    };
    let rooting = Rooting::new(g, i)?;
    let springs: Vec<(Id, Point)> = i
        .water
        .landforms
        .iter()
        .filter(|f| f.kind == "spring")
        .map(|f| {
            Ok((
                f.id,
                crate::spatial::xy(g.k().interior_position(&f.geometry)?),
            ))
        })
        .collect::<Result<_, String>>()?;
    let mut sources: Vec<(Id, Point, f64)> =
        springs.iter().map(|&(id, at)| (id, at, SPRING)).collect();
    sources.extend(rooting.old(g, i.grounds)?);
    let living = spread(g, land, &rooting, &sources, c)?;
    landscapes(g, i.soil, &living, &springs, &mut out)?;
    banks(g, i.water, &out.landscapes.clone(), &mut out)?;
    meetings(g, i, &springs, &mut out)?;
    Ok(out)
}

/// How well ground roots growth at a point: deep soil, enough rain and warmth, nothing
/// over it; a perennial river carries roots through ground that otherwise could not.
struct Rooting<'a> {
    i: &'a Inputs<'a>,
    blocked: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
    rivers: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
}
impl<'a> Rooting<'a> {
    fn new(g: &'a Ground<'a>, i: &'a Inputs<'a>) -> Result<Self, String> {
        let k = g.k();
        let mut barriers: Vec<Geometry> = i
            .ice
            .records
            .iter()
            .filter(|r| matches!(r.kind.as_str(), "ice-cap" | "glacier" | "snowfield"))
            .map(|r| r.geometry.clone())
            .collect();
        barriers.extend(i.water.lakes.iter().map(|w| w.geometry.clone()));
        let mut banks = vec![];
        for r in i.water.reaches.iter().filter(|r| r.perennial) {
            // Size riparian rooting corridors from physical river width + floodplain floor
            // rather than collapsing with grid resolution.
            let reach = (r.width_m * 14.).max(g.mesh_m() * 0.75).max(1_200.);
            banks.extend(corridor(
                k,
                &r.geometry,
                &|_, _| reach,
                &g.edge("rooted rivers"),
            )?);
        }
        Ok(Self {
            i,
            blocked: k.index(&barriers)?,
            rivers: k.index(&banks)?,
        })
    }
    fn within(index: &dyn atlas_map::spatial::SpatialIndex, p: Point) -> Result<bool, String> {
        Ok(!index.covering(Position::XY(p))?.is_empty())
    }
    /// How well the soil roots growth at `p` in its climate, from nought to one.
    fn soil(&self, g: &Ground<'_>, p: Point) -> Result<f64, String> {
        let Some(soil) = (self.i.soil)(p)?.filter(|s| s.kind != SoilKind::Bare) else {
            return Ok(0.);
        };
        let air = g.site(p)?.climate;
        let warm = ((air.temperature_c - ROOTING_WARMTH_C[0]) / ROOTING_WARMTH_C[1]).clamp(0., 1.);
        let wet = (air.rainfall_mm_year / ROOTING_RAIN_MM).clamp(0., 1.);
        let deep = (soil.depth_m / ROOTING_DEPTH_M).clamp(0., 1.);
        Ok(deep * wet * warm)
    }
    /// How readily a front takes the ground at `p`.
    fn at(&self, g: &Ground<'_>, p: Point) -> Result<f64, String> {
        if Self::within(&*self.blocked, p)? {
            return Ok(0.);
        }
        let root = self.soil(g, p)?;
        if Self::within(&*self.rivers, p)? {
            Ok(root.max(RIVERSIDE_ROOTING))
        } else {
            Ok(root)
        }
    }
    /// The grounds that hold Greenwood already: deep wet peat, and old dense wood where
    /// the ground roots growth fully under heavy rain; each with its vitality.
    fn old(
        &self,
        g: &Ground<'_>,
        grounds: &[(Id, Geometry)],
    ) -> Result<Vec<(Id, Point, f64)>, String> {
        let mut out = vec![];
        for (id, ground) in grounds {
            let heart = crate::spatial::xy(g.k().interior_position(ground)?);
            if !g.on_land(heart)? || Self::within(&*self.blocked, heart)? {
                continue;
            }
            let Some(soil) = (self.i.soil)(heart)? else {
                continue;
            };
            let rain = g.site(heart)?.climate.rainfall_mm_year;
            let wet = (rain / ROOTING_RAIN_MM).clamp(0., 1.);
            let peat = matches!(
                soil.kind,
                SoilKind::Peat | SoilKind::Fen | SoilKind::Organic
            );
            if peat && wet > PEAT_WETNESS {
                out.push((*id, heart, PEAT));
            } else if self.soil(g, heart)? > OLD_GROWTH_ROOTING && rain > OLD_GROWTH_RAIN_MM {
                out.push((*id, heart, OLD_GROWTH));
            }
        }
        Ok(out)
    }
}
/// The ground each source's vitality lives on: a front from every source at once over
/// the rooting ground, each going as far as its vitality stays living.
fn spread(
    g: &Ground<'_>,
    land: &Geometry,
    rooting: &Rooting<'_>,
    sources: &[(Id, Point, f64)],
    c: &CraftControls,
) -> Result<Vec<(Id, f64, Geometry)>, String> {
    let reach = REACH_M * c.extent;
    let seeds: Vec<Seed> = sources
        .iter()
        .filter(|(_, _, level)| level * c.strength > LIVING)
        .map(|&(id, at, level)| Seed {
            at,
            cause: Some(id),
            km2: f64::INFINITY,
            // Vitality falls to a third over each reach of travel through full rooting.
            reach_m: reach * (level * c.strength / LIVING).ln(),
        })
        .collect();
    if seeds.is_empty() {
        return Ok(vec![]);
    }
    let sample = |p: Point| rooting.at(g, p);
    let favour = |root: &f64| *root;
    let toll = |_: &f64, _: &f64| 0.;
    let mesh_m = g.mesh_m();
    let places = form(
        g.k(),
        &crate::forming::Ground {
            area: land,
            parts: &[],
        },
        &Style {
            purpose: "greenwood",
            seed: g.seed,
            mesh_m,
            detail: Some(g.detail()),
            sample: &sample,
            favour: &favour,
            toll: &toll,
            drag: None,
            seeds,
            scattered: None,
            extent: Extent::Budget,
            pace: Swell {
                strength: ROUGHNESS,
                scale_m: ROUGH_SWELL * reach,
            },
            warp: Swell {
                strength: g.edge("greenwood").pull_m,
                scale_m: g.edge("greenwood").scale_m,
            },
        },
    )?;
    Ok(places
        .into_iter()
        .filter_map(|p| {
            let cause = p.cause?;
            let level = sources.iter().find(|s| s.0 == cause)?.2;
            Some((cause, level * c.strength, p.geometry))
        })
        .collect())
}

/// What the living ground is: in dry country well meadow about its springs and oasis
/// elsewhere, poorly drained ground fen, the rest deepwood.
fn landscapes(
    g: &Ground<'_>,
    soil: &dyn Fn(Point) -> Result<Option<Soil>, String>,
    living: &[(Id, f64, Geometry)],
    springs: &[(Id, Point)],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.k();
    let edge = g.edge("greenwood ground");
    let mesh_m = g.mesh_m();
    let rain = |p: Point| Ok(g.site(p)?.climate.rainfall_mm_year);
    let drainage = |p: Point| Ok((soil)(p)?.map_or(1., |s| s.drainage));
    let below = |at: f64| Contour {
        level: at,
        above: false,
        mesh_m,
    };
    let mut meadows = vec![];
    for &(_, at) in springs {
        meadows.extend(halo(k, at, &|_| WELL_MEADOW_M, &edge)?);
    }
    let meadows = union(k, &meadows)?;
    let minus = |a: &Geometry, b: Option<&Geometry>| -> Result<Option<Geometry>, String> {
        match b {
            Some(b) => areal_overlay(k, a, b, Overlay::Difference),
            None => Ok(atlas_map::regions::polygon(a.clone())),
        }
    };
    for (cause, vitality, ground) in living {
        let dry = level(k, ground, &rain, below(DRY_RAIN_MM), &edge)?;
        let wet = minus(ground, dry.as_ref())?;
        let fen = match &wet {
            Some(w) => level(k, w, &drainage, below(FEN_DRAINAGE), &edge)?,
            None => None,
        };
        let deep = match &wet {
            Some(w) => minus(w, fen.as_ref())?,
            None => None,
        };
        let well = match (&dry, &meadows) {
            (Some(d), Some(m)) => areal_overlay(k, d, m, Overlay::Intersection)?,
            _ => None,
        };
        let oasis = match &dry {
            Some(d) => minus(d, well.as_ref())?,
            None => None,
        };
        let kinds = [
            (LandscapeKind::Deepwood, deep),
            (LandscapeKind::WendingFen, fen),
            (LandscapeKind::WellMeadow, well),
            (LandscapeKind::OasisChain, oasis),
        ];
        for (kind, geometry) in kinds {
            let Some(geometry) = geometry else { continue };
            out.landscapes.push(Landscape {
                id: Id::v5(*cause, format!("{kind:?}").as_bytes()),
                source: *cause,
                carrier: *cause,
                kind,
                geometry,
                strength: vitality.clamp(0.05, 1.),
                reach_m: REACH_M,
            });
        }
    }
    Ok(())
}
/// Rivers running through living ground keep root-bound banks.
fn banks(
    g: &Ground<'_>,
    water: &WaterNetwork,
    living: &[Landscape],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.k();
    for r in &water.reaches {
        let mut rooted = false;
        for s in living {
            rooted |= k.relation(
                &r.geometry,
                &s.geometry,
                atlas_map::spatial::Predicate::Intersects,
            )?;
        }
        if rooted {
            out.changes.push(WorldChange::RootedBanks {
                cause: Id::v5(r.id, b"greenwood banks"),
                reach: r.id,
                geometry: r.geometry.clone(),
            });
        }
    }
    Ok(())
}
/// Where Greenwood's living ground meets ground another craft holds: Fire speeds growth
/// until it rots and boils the springs within it, Aurora freezes the forest front,
/// Pressure's pressed coasts salt the coastal springs, Salt kills the trees from below.
fn meetings(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    springs: &[(Id, Point)],
    out: &mut CraftProduct,
) -> Result<(), String> {
    use LandscapeKind::*;
    let own = out.landscapes.clone();
    let living = of_kinds(&own, &[Deepwood, WendingFen, WellMeadow, OasisChain]);
    if let Some(fire) = i.fire {
        let warm = of_kinds(&fire.landscapes, &[ActiveVein, EmberGround]);
        for (cause, geometry) in meet(g, &warm, &living, Reaction::RotHalo, out)? {
            out.changes.push(WorldChange::Rock {
                cause,
                geometry,
                alteration: GroundAlteration::SteamFractures,
            });
        }
        scalded(g, &warm, &living, springs, out)?;
    }
    let mut met = |other: Option<&CraftProduct>, kinds: &[LandscapeKind], reaction| match other {
        Some(other) => meet(
            g,
            &of_kinds(&other.landscapes, kinds),
            &living,
            reaction,
            out,
        ),
        None => Ok(vec![]),
    };
    let cold = [ChargedIce, RimeGround, RelictColdValley, MeltLine];
    met(i.aurora, &cold, Reaction::FrozenForest)?;
    met(i.pressure, &[CrushShore, FogCoast], Reaction::SaltedSpring)?;
    let salted = [SaltPan, GlassFlat, BrineSeep, BarrowHeath];
    met(i.salt, &salted, Reaction::DyingTrees)?;
    Ok(())
}
/// The springs within Fire's warm ground boil: each the ground about the spring that the
/// warmth holds.
fn scalded(
    g: &Ground<'_>,
    warm: &[&Landscape],
    living: &[&Landscape],
    springs: &[(Id, Point)],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.k();
    for &(spring, at) in springs {
        let here = [Position::XY(at)];
        let Some(fire) = warm
            .iter()
            .find(|s| k.covers_points(&s.geometry, &here).is_ok_and(|c| c[0]))
        else {
            continue;
        };
        let Some(grove) = living
            .iter()
            .find(|s| k.covers_points(&s.geometry, &here).is_ok_and(|c| c[0]))
        else {
            continue;
        };
        let reach = g.mesh_m();
        let Some(about) = halo(k, at, &|_| reach, &g.edge("scalded springs"))? else {
            continue;
        };
        let Some(geometry) = areal_overlay(k, &about, &fire.geometry, Overlay::Intersection)?
        else {
            continue;
        };
        out.meetings.push(Meeting {
            id: Id::v5(spring, b"scalded spring"),
            first: fire.id,
            second: grove.id,
            reaction: Reaction::ScaldedSpring,
            geometry,
            strength: fire.strength.min(grove.strength),
        });
    }
    Ok(())
}
