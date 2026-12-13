//! Salt: a preserving residue carried in brine. It forms where a lake dried in a basin
//! with no outlet, and where many lives ended. It seeps downslope with the groundwater
//! through permeable ground and lasts where the ground stays dry; rain flushes it out.
//! In the basins it crusts, and the wind carries the crust on as dust. The driest flats
//! turn to glass. Behind a still Pressure shore a closed lagoon dries to a sabkha.
//!
//! The pans are the dried basins themselves and the fringe of closed saline lakes; the
//! seep is a plume carried downhill from them as far as the rain lets the brine last; the
//! dust a plume downwind. Fire's warm ground is burnt clean of salt as the salt forms.
use super::{
    meeting::{meet, of_kinds},
    *,
};
use crate::{
    climate::Wind,
    forming::{around, halo, level, plume, shore, Carry, Contour},
    geography::Upstream,
    hydrology::{OutletKind, WaterNetwork},
};
use atlas_map::spatial::Overlay;
#[cfg(test)]
#[path = "salt_tests.rs"]
mod tests;

/// Brine a dry pan, the margin of a closed saline lake and the dry end of a river that
/// withered start with.
const PAN_BRINE: f64 = 1.;
const SALINE_SHORE_BRINE: f64 = 0.8;
const DRY_END_BRINE: f64 = 0.6;
/// Metres about a closed saline lake its shore dries salt.
const SALINE_SHORE_M: f64 = 8_000.;
/// Rain in millimetres a year at which a basin's crust no longer holds: its brine stands
/// at its full level only where none falls, and none where this much does.
const DISSOLVING_RAIN_MM: f64 = 1_000.;
/// Metres the brine of a geological pan can seep at most; the metres it seeps before rain
/// of `FLUSHING_RAIN_MM` a year flushes it to a third; and the permeability through which
/// it seeps that far.
const SEEP_REACH_M: f64 = 150_000.;
const FLUSH_REACH_M: f64 = 10_000.;
const FLUSHING_RAIN_MM: f64 = 2_500.;
const PERMEABLE: f64 = 0.35;
/// Brine that makes a salt pan, glass at the driest core, and seeped ground.
const PAN: f64 = 0.5;
const GLASS: f64 = 0.7;
const GLASS_RAIN_MM: f64 = 250.;
const SEEP: f64 = 0.12;
/// Burial-brine profile for `magic-barrows` (Salt of the dead).
///
/// Unlike an evaporite basin crust, burial brine binds into heath turf (persisting up to
/// `BARROW_DISSOLVING_RAIN_MM` before heavy rainfall flushes it out), while its localized
/// source caps downslope valley seepage shorter than a continental salt pan.
const BARROW_DISSOLVING_RAIN_MM: f64 = 1_200.;
const BARROW_MIN_BRINE: f64 = 0.12;
const BARROW_SEEP_REACH_M: f64 = 90_000.;
const BARROW_FLUSH_REACH_M: f64 = 8_000.;
const BARROW_FLUSHING_RAIN_MM: f64 = 2_000.;

#[derive(Clone, Copy)]
struct SeepProfile {
    min_brine: f64,
    reach_m: f64,
    flush_reach_m: f64,
    flushing_rain_mm: f64,
}

const PAN_SEEP: SeepProfile = SeepProfile {
    min_brine: SEEP,
    reach_m: SEEP_REACH_M,
    flush_reach_m: FLUSH_REACH_M,
    flushing_rain_mm: FLUSHING_RAIN_MM,
};

const BARROW_SEEP: SeepProfile = SeepProfile {
    min_brine: BARROW_MIN_BRINE,
    reach_m: BARROW_SEEP_REACH_M,
    flush_reach_m: BARROW_FLUSH_REACH_M,
    flushing_rain_mm: BARROW_FLUSHING_RAIN_MM,
};
/// Dust a crust's brine lifts, as a multiple of it, at rain short of `DUSTING_RAIN_MM`;
/// the metres the wind carries it at most and over which its load thins to a third; how
/// it spreads as it goes; and the dust that marks a dust field.
const DUST_LIFT: f64 = 4.;
const DUSTING_RAIN_MM: f64 = 600.;
const DUST_REACH_M: f64 = 300_000.;
const DUST_FADE_M: f64 = 90_000.;
const DUST_SPREAD: f64 = 0.4;
const DUST: f64 = 0.25;
/// A dry coast low enough to be a sabkha behind still water, in metres; the rain below
/// which it dries; and the metres off the still water it lies within.
const SABKHA_HEIGHT_M: f64 = 40.;
const SABKHA_RAIN_MM: f64 = 350.;
const SABKHA_REACH_M: f64 = 20_000.;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let wind = up.get::<Wind>()?;
    let wind = |p: Point| wind.sample(p).map(|w| w.vector);
    crust(
        g,
        &Inputs {
            water: up.get()?,
            wind: &wind,
            fire: up.optional::<FireCraft>()?.map(|f| &f.0),
            pressure: up.optional::<PressureCraft>()?.map(|p| &p.0),
        },
        c,
    )
}
/// What Salt reads of the world: the basins the water left dry, the wind that carries
/// the crust, and the crafts it meets.
pub(super) struct Inputs<'a> {
    pub water: &'a WaterNetwork,
    pub wind: &'a dyn Fn(Point) -> Option<Point>,
    pub fire: Option<&'a CraftProduct>,
    pub pressure: Option<&'a CraftProduct>,
}
/// A place brine starts from: its cause, its ground, and the brine it holds there.
struct Basin {
    cause: Id,
    ground: Geometry,
    brine: f64,
}
pub(super) fn crust(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let mut formed = vec![];
    for basin in basins(g, i.water, c)? {
        formed.extend(salted(g, &basin, i.wind, c)?);
    }
    let mut out = CraftProduct::default();
    burn(g, i.fire, formed, &mut out)?;
    sabkha(g, i.pressure, &mut out)?;
    if let Some(pressure) = i.pressure {
        use LandscapeKind::*;
        let fogged = of_kinds(&pressure.landscapes, &[FogCoast]);
        let own = out.landscapes.clone();
        let salted = of_kinds(&own, &[SaltPan, BrineSeep, GlassFlat]);
        meet(g, &fogged, &salted, Reaction::FogSabkha, &mut out)?;
    }
    Ok(out)
}
/// What a basin's brine makes of the ground under the climate there: a pan while the
/// crust holds, glass where the driest rain falls, dust blown off it, and the seep below.
fn salted(
    g: &Ground<'_>,
    basin: &Basin,
    wind: &dyn Fn(Point) -> Option<Point>,
    c: &CraftControls,
) -> Result<Vec<Landscape>, String> {
    let mut formed = vec![];
    let rain = rain_at(g, &basin.ground)?;
    let held = basin.brine * dry(rain, DISSOLVING_RAIN_MM);
    if held >= PAN {
        formed.push(salt(
            basin,
            LandscapeKind::SaltPan,
            basin.ground.clone(),
            held,
        ));
        if held >= GLASS && rain < GLASS_RAIN_MM {
            formed.push(salt(
                basin,
                LandscapeKind::GlassFlat,
                basin.ground.clone(),
                held,
            ));
        }
        let lift = DUST_LIFT * held * dry(rain, DUSTING_RAIN_MM);
        if let Some(dust) = dust(g, &basin.ground, lift, wind)? {
            formed.push(salt(basin, LandscapeKind::BrineDust, dust, lift.min(1.)));
        }
    }
    if let Some(seeped) = seep(g, &basin.ground, held, rain, PAN_SEEP, c)? {
        let seeped = areal_overlay(g.k(), &seeped, &basin.ground, Overlay::Difference)?;
        formed.extend(seeped.map(|s| salt(basin, LandscapeKind::BrineSeep, s, held)));
    }
    Ok(formed)
}
/// Fire's warm ground burns the salt out of the ground it holds: each salt landscape
/// forms on the ground Fire leaves it, and the burning is a meeting where it happened.
fn burn(
    g: &Ground<'_>,
    fire: Option<&CraftProduct>,
    formed: Vec<Landscape>,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let warm: Vec<&Landscape> = fire.map_or(vec![], |f| {
        use LandscapeKind::*;
        of_kinds(&f.landscapes, &[ActiveVein, EmberGround])
    });
    if !warm.is_empty() {
        let salted: Vec<&Landscape> = formed.iter().collect();
        meet(g, &warm, &salted, Reaction::BurntClean, out)?;
    }
    let burnt: Vec<Geometry> = warm.iter().map(|s| s.geometry.clone()).collect();
    let burnt = union(g.k(), &burnt)?;
    for mut s in formed {
        if let Some(burnt) = &burnt {
            let Some(kept) = areal_overlay(g.k(), &s.geometry, burnt, Overlay::Difference)? else {
                continue;
            };
            s.geometry = kept;
        }
        if matches!(s.kind, LandscapeKind::SaltPan | LandscapeKind::GlassFlat) {
            out.changes.push(WorldChange::Rock {
                cause: s.id,
                geometry: s.geometry.clone(),
                alteration: GroundAlteration::BrineCrust,
            });
        }
        out.landscapes.push(s);
    }
    Ok(())
}
/// A Salt landscape of `kind` from `basin`, on `ground`, holding `brine`.
fn salt(basin: &Basin, kind: LandscapeKind, ground: Geometry, brine: f64) -> Landscape {
    let id = Id::v5(basin.cause, format!("{kind:?}").as_bytes());
    Landscape {
        id,
        source: Id::v5(basin.cause, b"brine"),
        carrier: basin.cause,
        kind,
        geometry: ground,
        strength: brine.clamp(0.05, 1.),
        reach_m: FLUSH_REACH_M,
    }
}
/// The share of its brine ground keeps under `rain`, nought where `dissolving` falls.
fn dry(rain: f64, dissolving: f64) -> f64 {
    (1. - rain / dissolving).clamp(0., 1.)
}
/// The rain over the heart of `ground`.
fn rain_at(g: &Ground<'_>, ground: &Geometry) -> Result<f64, String> {
    let heart = crate::spatial::xy(g.k().interior_position(ground)?);
    Ok(g.site(heart)?.climate.rainfall_mm_year)
}

/// Brine where the water left a basin dry: the pans, the margins of closed saline
/// lakes, and the ends of rivers that withered on the way.
fn basins(g: &Ground<'_>, water: &WaterNetwork, c: &CraftControls) -> Result<Vec<Basin>, String> {
    let k = g.k();
    let mut out = vec![];
    for f in water.landforms.iter().filter(|f| f.kind == "salt-pan") {
        out.push(Basin {
            cause: f.id,
            ground: f.geometry.clone(),
            brine: PAN_BRINE * c.strength,
        });
    }
    for lake in water
        .lakes
        .iter()
        .filter(|w| w.saline && w.outlet.kind == OutletKind::ClosedBasin)
    {
        let fringe = shore(
            k,
            &lake.geometry,
            &|_, _| SALINE_SHORE_M,
            false,
            &g.edge("saline shores"),
        )?;
        if let Some(ground) = fringe.map(|f| g.ashore(&f)).transpose()?.flatten() {
            out.push(Basin {
                cause: lake.id,
                ground,
                brine: SALINE_SHORE_BRINE * c.strength,
            });
        }
    }
    let lakes: std::collections::BTreeSet<Id> = water.lakes.iter().map(|w| w.outlet.id).collect();
    for r in water
        .reaches
        .iter()
        .filter(|r| r.outlet.kind == OutletKind::ClosedBasin && !lakes.contains(&r.outlet.id))
    {
        // A river that withers leaves a terminal salt flat scaled by physical discharge/width
        // rather than collapsing with grid resolution.
        let end = r.outlet.position;
        let reach = (r.width_m * 35.).max(g.mesh_m() * 0.8).max(800.);
        if let Some(ground) = halo(k, end, &|_| reach, &g.edge("dry river ends"))? {
            out.push(Basin {
                cause: r.id,
                ground,
                brine: DRY_END_BRINE * c.strength,
            });
        }
    }
    Ok(out)
}
/// Brine seeping downhill from `from`, holding `brine` there under `rain`: carried as far
/// as rain lets it last before it falls to the seep mark, further through permeable
/// ground, on land.
fn seep(
    g: &Ground<'_>,
    from: &Geometry,
    brine: f64,
    rain: f64,
    profile: SeepProfile,
    c: &CraftControls,
) -> Result<Option<Geometry>, String> {
    if brine <= profile.min_brine {
        return Ok(None);
    }
    let fade_m = profile.flush_reach_m * profile.flushing_rain_mm / rain.max(1.);
    let heart = crate::spatial::xy(g.k().interior_position(from)?);
    let permeable = (g.site(heart)?.permeability / PERMEABLE).min(2.);
    let reach_m =
        (fade_m * (brine / profile.min_brine).ln()).min(profile.reach_m) * permeable * c.extent;
    if reach_m <= 0. {
        return Ok(None);
    }
    let valley_scale = (reach_m * 0.08).min(8_000.).max(g.mesh_m());
    let carry = Carry {
        reach_m,
        step_m: g.mesh_m() / 2.,
        width_m: (2. * g.mesh_m()).max(reach_m * 0.12),
        spread: 0.3,
    };
    let starts = g.rim(from)?;
    let downhill = |p: Point| g.valley_downhill(p, valley_scale);
    let seeped = plume(g.k(), &starts, &downhill, carry, &g.edge("brine seep"))?;
    Ok(seeped.map(|s| g.ashore(&s)).transpose()?.flatten())
}
/// Crust dust lifted off `from` and carried downwind, spreading as the grains wander off
/// the wind, as far as `lift` stays above the dust mark.
fn dust(
    g: &Ground<'_>,
    from: &Geometry,
    lift: f64,
    wind: &dyn Fn(Point) -> Option<Point>,
) -> Result<Option<Geometry>, String> {
    if lift <= DUST {
        return Ok(None);
    }
    let dust_reach = (DUST_FADE_M * (lift / DUST).ln()).min(DUST_REACH_M);
    let carry = Carry {
        reach_m: dust_reach,
        step_m: g.mesh_m() / 2.,
        width_m: (2. * g.mesh_m()).max(dust_reach * 0.14),
        spread: DUST_SPREAD,
    };
    let starts = g.rim(from)?;
    let blown = |p: Point| Ok(downwind(wind, p));
    let carried = plume(g.k(), &starts, &blown, carry, &g.edge("salt dust"))?;
    let Some(carried) = carried.map(|s| g.ashore(&s)).transpose()?.flatten() else {
        return Ok(None);
    };
    areal_overlay(g.k(), &carried, from, Overlay::Difference)
}
/// Low dry coast behind Pressure's still water dries to a sabkha: a dead lagoon, and so a
/// pan of its own.
fn sabkha(
    g: &Ground<'_>,
    pressure: Option<&CraftProduct>,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let Some(pressure) = pressure else {
        return Ok(());
    };
    let k = g.k();
    for wake in of_kinds(&pressure.landscapes, &[LandscapeKind::ShelteredWake]) {
        let near = around(k, &wake.geometry, &|_, _| SABKHA_REACH_M, &g.edge("sabkha"))?;
        let Some(coast) = near.map(|n| g.ashore(&n)).transpose()?.flatten() else {
            continue;
        };
        let height = |p: Point| Ok(g.site(p)?.height);
        let rain = |p: Point| Ok(g.site(p)?.climate.rainfall_mm_year);
        let below = |at: f64| Contour {
            level: at,
            above: false,
            mesh_m: g.mesh_m(),
        };
        let Some(low) = level(
            k,
            &coast,
            &height,
            below(SABKHA_HEIGHT_M),
            &g.edge("sabkha"),
        )?
        else {
            continue;
        };
        let Some(geometry) = level(k, &low, &rain, below(SABKHA_RAIN_MM), &g.edge("sabkha"))?
        else {
            continue;
        };
        let id = Id::v5(wake.id, b"sabkha");
        out.landscapes.push(Landscape {
            id,
            source: id,
            carrier: wake.id,
            kind: LandscapeKind::Sabkha,
            geometry,
            strength: 0.6,
            reach_m: SABKHA_REACH_M,
        });
    }
    Ok(())
}

/// Salt of the dead: where many lives ended, brine seeps out of the ground and down the
/// slopes below, and the old killing ground and what lies downstream of it become barrow
/// heath. Where Aurora's charge holds a heath, the dead it preserves do not rest.
pub(super) fn barrows(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let places = up.get::<crate::civilization::RegionalPlaces>()?;
    let settlements = up.get::<crate::civilization::Settlements>()?;
    let deaths: Vec<Practice> = places
        .practices(g.k(), settlements, up.get()?)?
        .into_iter()
        .filter(|p| p.kind == PracticeKind::DeathSite)
        .collect();
    let aurora = up.optional::<AuroraCraft>()?.map(|a| &a.0);
    heath(g, &deaths, aurora, c)
}
/// Barrow heath from `deaths`: the killing ground as far about it as its dead lie, and
/// the ground its brine seeps into below; met by `aurora` where it holds the same ground.
pub(super) fn heath(
    g: &Ground<'_>,
    deaths: &[Practice],
    aurora: Option<&CraftProduct>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let k = g.k();
    let mut out = CraftProduct::default();
    for death in deaths {
        let origin = crate::spatial::xy(k.interior_position(&death.geometry)?);
        out.bindings.push(crate::magic_foundations::Source {
            id: death.id,
            evidence: death.evidence,
            origin,
            geometry: death.geometry.clone(),
            radius_m: death.reach_m,
            body: crate::magic_foundations::SourceBody::BrineDeposit {
                basin_or_burial: death.evidence,
            },
            pinned: true,
        });
        let rain = rain_at(g, &death.geometry)?;
        let brine = death.strength * c.strength * dry(rain, BARROW_DISSOLVING_RAIN_MM);
        if brine < BARROW_MIN_BRINE {
            continue;
        }
        let edge = g.edge("barrow heath");
        let about = match &death.geometry {
            Geometry::Point { .. } | Geometry::MultiPoint { .. } => {
                halo(k, origin, &|_| death.reach_m, &edge)?
            }
            area => around(k, area, &|_, _| death.reach_m, &edge)?,
        };
        let Some(ground) = about else {
            continue;
        };
        let mut shapes = vec![ground.clone()];
        shapes.extend(seep(g, &ground, brine, rain, BARROW_SEEP, c)?);
        let Some(heath) = k
            .union_all(&shapes)?
            .map(|h| g.ashore(&h))
            .transpose()?
            .flatten()
        else {
            continue;
        };
        let id = Id::v5(death.id, b"barrow heath");
        out.landscapes.push(Landscape {
            id,
            source: death.id,
            carrier: death.evidence,
            kind: LandscapeKind::BarrowHeath,
            geometry: heath,
            strength: brine.clamp(0.05, 1.),
            reach_m: death.reach_m,
        });
    }
    if let Some(aurora) = aurora {
        use LandscapeKind::*;
        let cold = of_kinds(
            &aurora.landscapes,
            &[ChargedIce, RimeGround, RelictColdValley],
        );
        let own = out.landscapes.clone();
        let heaths = of_kinds(&own, &[BarrowHeath]);
        meet(g, &cold, &heaths, Reaction::PreservedDead, &mut out)?;
    }
    Ok(out)
}
