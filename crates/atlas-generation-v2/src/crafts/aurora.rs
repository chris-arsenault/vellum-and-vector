//! Aurora: a charge that falls from the sky toward cold ground and gathers in ice. Thick,
//! old ice holds it; thin ice lets it drain toward colder ground, and warm ground loses
//! it. Ground the old ice sheets covered keeps some of it long after the ice has gone.
//! Where it holds, ice outlasts its climate, the ground cools and the rock weakens; where
//! it falls away at the ice's edge, the preserved ground thaws into a fertile strip.
//!
//! Each landscape is the shape of what holds it. Charged ice is the ice body itself;
//! rime ground is the plume of what thin ice lets go, carried down the cold; the melt line
//! is the shore just outside charged ice; a cold valley is the old ice field that still
//! holds charge.
use super::{
    meeting::{meet, of_kinds},
    *,
};
use crate::{
    climate::Wind,
    forming::{plume, shore, Carry},
    geography::Upstream,
    hydrology::{HydroFeature, IceGeography},
    magic_foundations::{MagicSources, SourceBody},
};
use atlas_map::spatial::Overlay;
#[cfg(test)]
#[path = "aurora_tests.rs"]
mod tests;

/// How firmly ice of each kind holds charge, from nought (lets it all drain) to one.
const HOLD_ICE_CAP: f64 = 1.;
const HOLD_GLACIER: f64 = 0.75;
const HOLD_SNOWFIELD: f64 = 0.35;
const HOLD_RELICT: f64 = 0.3;
/// The share of the sky's charge ground catches without holding any, and how much more
/// it catches the more firmly it holds.
const CATCH: [f64; 2] = [0.3, 0.7];
/// The share of its charge ground loses at its warmest, and the mean warmth at which it
/// is warmest.
const WARM_LOSS: f64 = 0.3;
const WARMEST_C: f64 = 15.;
/// Metres drained charge runs toward the cold before it falls to a third, and the most it
/// runs.
const DRAIN_FADE_M: f64 = 100_000.;
const DRAIN_REACH_M: f64 = 300_000.;
/// Charge that makes charged ice, rime ground off the ice, and a cold valley on the
/// ground old ice left.
const CHARGED_ICE: f64 = 0.15;
const RIME: f64 = 0.08;
const RELICT_COLD: f64 = 0.06;
/// The fall in charge across an ice edge that marks a melt line, and the metres beyond
/// the edge its meltwater thaws.
const MELT_LINE_FALL: f64 = 0.1;
const MELT_STRIP_M: f64 = 6_000.;
/// Degrees full charge cools the air, and the most of its melt charged ice keeps.
const COOLING_C: f64 = 3.;
const MOST_KEPT: f64 = 0.6;

/// Degrees warmer and millimetres wetter an Aurora landscape makes the air over it: its
/// charge cools it.
pub(super) fn air(kind: LandscapeKind, strength: f64) -> (f64, f64) {
    match kind {
        LandscapeKind::ChargedIce | LandscapeKind::RimeGround | LandscapeKind::RelictColdValley => {
            (-COOLING_C * strength, 0.)
        }
        _ => (0., 0.),
    }
}

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let wind = up.optional::<Wind>()?;
    let wind_fn = |p: Point| wind.and_then(|w| w.sample(p)).map(|w| w.vector);
    gather(
        g,
        &Inputs {
            sources: &up.get::<MagicSources>()?.records,
            ice: up.get()?,
            fire: up.optional::<FireCraft>()?.map(|f| &f.0),
            wind: Some(&wind_fn),
        },
        c,
    )
}
type WindFn<'a> = &'a dyn Fn(Point) -> Option<Point>;

/// What Aurora reads of the world: the sources whose charge it binds, the ice that holds
/// it, the Fire it meets, and optional prevailing wind for alpine rime transport.
pub(super) struct Inputs<'a> {
    pub sources: &'a [crate::magic_foundations::Source],
    pub ice: &'a IceGeography,
    pub fire: Option<&'a CraftProduct>,
    pub wind: Option<WindFn<'a>>,
}
pub(super) fn gather(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let mut out = CraftProduct::default();
    let bodies: Vec<(&HydroFeature, f64)> = i
        .ice
        .records
        .iter()
        .filter_map(|r| hold(&r.kind).map(|h| (r, h)))
        .collect();
    let living: Vec<Geometry> = bodies
        .iter()
        .filter(|(r, _)| r.kind != "relict-icefield")
        .map(|(r, _)| r.geometry.clone())
        .collect();
    let iced = union(g.k(), &living)?;
    for &(body, hold) in &bodies {
        let charge = Charge::of(g, body, hold, i.wind, c)?;
        if body.kind == "relict-icefield" {
            relict(g, body, charge, iced.as_ref(), &mut out)?;
        } else {
            charged(g, body, charge, &mut out)?;
            rime(g, body, charge, (i.wind, iced.as_ref()), c, &mut out)?;
        }
    }
    if let Some(fire) = i.fire {
        rims(g, fire, &mut out)?;
    }
    bind(i, &mut out);
    Ok(out)
}
/// How firmly ice of a kind holds charge, if it is ice Aurora gathers in.
fn hold(kind: &str) -> Option<f64> {
    Some(match kind {
        "ice-cap" => HOLD_ICE_CAP,
        "glacier" => HOLD_GLACIER,
        "snowfield" => HOLD_SNOWFIELD,
        "relict-icefield" => HOLD_RELICT,
        _ => return None,
    })
}
/// What an ice body does with the charge that falls on it: what it keeps, and what it
/// lets drain toward colder ground.
#[derive(Clone, Copy)]
struct Charge {
    kept: f64,
    drained: f64,
}
impl Charge {
    /// The sky's charge over the body's heart, caught the more the more firmly the body
    /// holds; it keeps its hold's share, less what its warmth loses, and lets the rest go.
    fn of(
        g: &Ground<'_>,
        body: &HydroFeature,
        hold: f64,
        wind: Option<WindFn<'_>>,
        c: &CraftControls,
    ) -> Result<Self, String> {
        let heart = crate::spatial::xy(g.k().interior_position(&body.geometry)?);
        let site = g.site(heart)?;
        let air = site.climate;
        // High-altitude glaciers and snowfields catch additional sky-charge from thin alpine air
        // and ridge winds even at mid-latitudes; active ice persisting at high elevation always
        // carries a non-zero alpine cold factor.
        let wind_speed = wind
            .and_then(|w| w(heart))
            .map_or(0., |v| v[0].hypot(v[1]));
        let cold_factor = ((13. - air.temperature_c) / 18.).clamp(0.25, 1.);
        let alpine_boost = ((site.height - 1_100.) / 1_800.).clamp(0., 0.75) * cold_factor
            + ((wind_speed - 5.) / 12.).clamp(0., 0.4) * cold_factor;
        let sky = (air.aurora_potential + alpine_boost).clamp(0., 1.4);
        let caught = sky * c.strength * (CATCH[0] + CATCH[1] * hold);
        let warm = (air.temperature_c / WARMEST_C).clamp(0., 1.);
        Ok(Self {
            kept: caught * hold * (1. - WARM_LOSS * warm),
            drained: caught * (1. - hold),
        })
    }
}
/// A body that keeps enough charge is charged ice: it outlasts its climate, keeping a
/// share of its melt; past the fall at its edge, a melt line thaws the ground beside it.
fn charged(
    g: &Ground<'_>,
    body: &HydroFeature,
    charge: Charge,
    out: &mut CraftProduct,
) -> Result<(), String> {
    if charge.kept < CHARGED_ICE {
        return Ok(());
    }
    let id = Id::v5(body.id, b"charged ice");
    out.changes.push(WorldChange::PreserveIce {
        cause: id,
        ice: body.id,
        geometry: body.geometry.clone(),
        fraction: (charge.kept * 1.2).clamp(0., MOST_KEPT),
    });
    out.landscapes.push(Landscape {
        id,
        source: id,
        carrier: body.id,
        kind: LandscapeKind::ChargedIce,
        geometry: body.geometry.clone(),
        strength: charge.kept.min(1.),
        reach_m: g.mesh_m(),
    });
    if charge.kept < MELT_LINE_FALL {
        return Ok(());
    }
    let k = g.k();
    let body_scale = k.area(&body.geometry)?.sqrt();
    let strip_m = (body_scale * 0.14)
        .min(MELT_STRIP_M)
        .max(g.mesh_m() * 1.2);
    let strip = shore(
        k,
        &body.geometry,
        &|_, _| strip_m,
        false,
        &g.edge("melt lines"),
    )?;
    if let Some(geometry) = strip.map(|s| g.ashore(&s)).transpose()?.flatten() {
        out.landscapes.push(Landscape {
            id: Id::v5(body.id, b"melt line"),
            source: id,
            carrier: body.id,
            kind: LandscapeKind::MeltLine,
            geometry,
            strength: charge.kept.min(1.),
            reach_m: strip_m,
        });
    }
    Ok(())
}
/// What thin ice lets go runs down the cold from its edge over the land beside it, as far
/// as it stays enough to rime the ground.
fn rime(
    g: &Ground<'_>,
    body: &HydroFeature,
    charge: Charge,
    env: (Option<WindFn<'_>>, Option<&Geometry>),
    c: &CraftControls,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let (wind, iced) = env;
    if charge.drained <= RIME {
        return Ok(());
    }
    let k = g.k();
    let body_scale = k.area(&body.geometry)?.sqrt().max(g.mesh_m() * 2.);
    let physical_reach = (DRAIN_FADE_M * (charge.drained / RIME).ln() * c.extent)
        .min(DRAIN_REACH_M)
        .min(body_scale * 2.5);
    let reach_m = physical_reach.max(g.mesh_m() * 2.5);
    let edge = g.rim(&body.geometry)?;
    let carry = Carry {
        reach_m,
        step_m: g.mesh_m() / 2.,
        width_m: (2. * g.mesh_m()).max(reach_m * 0.14),
        spread: 0.3,
    };
    let colder = |p: Point| {
        let cold = down_the_cold(g, p)?;
        let blown = wind.and_then(|w| downwind(w, p));
        Ok(match (cold, blown) {
            (Some(a), Some(b)) => unit([a[0] * 0.55 + b[0] * 0.45, a[1] * 0.55 + b[1] * 0.45]),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        })
    };
    let Some(run) = plume(k, &edge, &colder, carry, &g.edge("rime ground"))? else {
        return Ok(());
    };
    let off_ice = match iced {
        Some(ice) => areal_overlay(k, &run, ice, Overlay::Difference)?,
        None => atlas_map::regions::polygon(run),
    };
    let Some(geometry) = off_ice.map(|r| g.ashore(&r)).transpose()?.flatten() else {
        return Ok(());
    };
    let id = Id::v5(body.id, b"rime ground");
    out.landscapes.push(Landscape {
        id,
        source: Id::v5(body.id, b"charged ice"),
        carrier: body.id,
        kind: LandscapeKind::RimeGround,
        geometry,
        strength: charge.drained.min(1.),
        reach_m,
    });
    Ok(())
}
/// The way the air grows colder at `p`, as a unit heading; none where it is level.
fn down_the_cold(g: &Ground<'_>, p: Point) -> Result<Option<Point>, String> {
    g.falling(p, &|s| s.climate.temperature_c)
}
/// Ground old ice left that still holds charge stays cold, its rock weakened.
fn relict(
    g: &Ground<'_>,
    body: &HydroFeature,
    charge: Charge,
    iced: Option<&Geometry>,
    out: &mut CraftProduct,
) -> Result<(), String> {
    if charge.kept < RELICT_COLD {
        return Ok(());
    }
    let k = g.k();
    let bare = match iced {
        Some(ice) => areal_overlay(k, &body.geometry, ice, Overlay::Difference)?,
        None => atlas_map::regions::polygon(body.geometry.clone()),
    };
    let Some(geometry) = bare.map(|b| g.ashore(&b)).transpose()?.flatten() else {
        return Ok(());
    };
    let id = Id::v5(body.id, b"cold valley");
    out.changes.push(WorldChange::Rock {
        cause: id,
        geometry: geometry.clone(),
        alteration: GroundAlteration::WeakenedRock,
    });
    out.landscapes.push(Landscape {
        id,
        source: id,
        carrier: body.id,
        kind: LandscapeKind::RelictColdValley,
        geometry,
        strength: charge.kept.min(1.),
        reach_m: g.mesh_m(),
    });
    Ok(())
}
/// Where Fire's warm ground and Aurora's charged ground overlap, they strain against each
/// other, and the ground between cracks: a thermal rim of cracked ground.
fn rims(g: &Ground<'_>, fire: &CraftProduct, out: &mut CraftProduct) -> Result<(), String> {
    use LandscapeKind::*;
    let warm = of_kinds(&fire.landscapes, &[ActiveVein, EmberGround, ThawBelt]);
    let own = out.landscapes.clone();
    let cold = of_kinds(&own, &[ChargedIce, RimeGround, RelictColdValley]);
    for (cause, geometry) in meet(g, &warm, &cold, Reaction::CrackedRim, out)? {
        out.changes.push(WorldChange::Rock {
            cause,
            geometry,
            alteration: GroundAlteration::SteamFractures,
        });
    }
    Ok(())
}

/// A sky source whose charge the ice now holds is bound to that ice.
fn bind(i: &Inputs<'_>, out: &mut CraftProduct) {
    for b in &i.ice.aurora {
        let Some(src) = i.sources.iter().find(|s| s.id == b.source) else {
            continue;
        };
        let Some(ice) = i.ice.records.iter().find(|r| r.id == b.ice) else {
            continue;
        };
        let charged = out
            .landscapes
            .iter()
            .any(|s| s.kind == LandscapeKind::ChargedIce && s.carrier == b.ice);
        if charged && !out.bindings.iter().any(|s| s.id == src.id) {
            out.bindings.push(crate::magic_foundations::Source {
                body: SourceBody::ChargedIce { ice: b.ice },
                origin: b.point,
                geometry: ice.geometry.clone(),
                ..src.clone()
            });
        }
    }
}
