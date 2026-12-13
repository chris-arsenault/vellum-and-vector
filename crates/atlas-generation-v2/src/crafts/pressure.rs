//! Pressure: force from a source in the deep ocean, travelling out along rays that bend
//! over the shelves, reflect from coasts and reinforce where they cross. A coast with deep
//! water before it takes the force whole and is crushed; shelves, reefs and islands break
//! it, and the broken force drives cold water up, fogging the facing coast. Fronts leave
//! warm still wakes behind them, and storms carry the force inland.
//!
//! A ray's force is a beam: a corridor at sea along the ray, as wide as the force stays
//! above a mark across it, narrowing as the force fades along the ray; where two beams
//! cross, each counts from half the mark. Where a beam reaches the water off a coast, the
//! coast takes it: crushed and worn back as far as the excess carries where the water is
//! deep, fogged by a plume carried inland on the wind where a shelf lies before it.
use super::{
    meeting::{meet, of_kinds},
    *,
};
use crate::{
    climate::{CurrentRoute, Ocean, StormTrack, Wind},
    forming::{around, corridor, level, plume, shore, Carry, Contour},
    geography::Upstream,
    magic_foundations::{MagicSources, SourceBody},
};
use atlas_map::spatial::Overlay;
#[cfg(test)]
#[path = "pressure_tests.rs"]
mod tests;

/// Metres a ray carries its force before it falls to a third.
const RAY_REACH_M: f64 = 900_000.;
/// Metres from its ray at which a beam's force falls to a third of its height, by the
/// square: rays are swathes of sea, not lines.
const SWATHE_M: f64 = 50_000.;
/// Depth of water, in metres, past which a coast stands open to the deep; shallower
/// water before it is shelf that breaks the force.
const OPEN_DEPTH_M: f64 = 600.;
/// Metres off a coast from which the water before it decides how it takes the force.
const OFFSHORE_M: f64 = 30_000.;
/// Force a coast must take whole to be a crush shore, and force broken into upwelling
/// that fogs the shore.
const CRUSH: f64 = 0.25;
const UPWELLING: f64 = 0.12;
/// Metres of coast worn back per unit of force beyond the crush mark.
const WORN_M_PER_FORCE: f64 = 9_000.;
/// Metres the wind carries fog inland at most, the metres over which it thins to a third,
/// and the height of ground that stops it.
const FOG_REACH_M: f64 = 200_000.;
const FOG_FADE_M: f64 = 60_000.;
const FOG_RISE_M: f64 = 600.;
/// Fog that makes a fog coast, the millimetres a year full fog adds, and the degrees it
/// cools the air.
const FOG: f64 = 0.08;
const FOG_MM: f64 = 350.;
const FOG_COOLING_C: f64 = 1.5;
/// Wake and storm strength that mark their ground, and the elevation scale over which
/// inland terrain weakens a marine pressure storm.
const WAKE: f64 = 0.15;
const STORM: f64 = 0.15;
const STORM_RISE_M: f64 = 1_200.;

/// Degrees warmer and millimetres wetter a Pressure landscape makes the air over it: fog
/// cools it and wets it.
pub(super) fn air(kind: LandscapeKind, strength: f64) -> (f64, f64) {
    match kind {
        LandscapeKind::FogCoast => (-FOG_COOLING_C * strength, FOG_MM * strength),
        _ => (0., 0.),
    }
}

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let ocean = up.get::<Ocean>()?;
    let wind = up.get::<Wind>()?;
    let wind = |p: Point| wind.sample(p).map(|w| w.vector);
    press(
        g,
        &Inputs {
            sources: &up.get::<MagicSources>()?.records,
            routes: &ocean.routes,
            storms: &ocean.storms,
            wind: &wind,
            fire: up.optional::<FireCraft>()?.map(|f| &f.0),
            aurora: up.optional::<AuroraCraft>()?.map(|a| &a.0),
        },
        c,
    )
}
/// What Pressure reads of the world: its sources and their rays, the currents and storms
/// their fronts drive, the wind that carries fog, and the crafts it meets at the coast.
pub(super) struct Inputs<'a> {
    pub sources: &'a [crate::magic_foundations::Source],
    pub routes: &'a [CurrentRoute],
    pub storms: &'a [StormTrack],
    pub wind: &'a dyn Fn(Point) -> Option<Point>,
    pub fire: Option<&'a CraftProduct>,
    pub aurora: Option<&'a CraftProduct>,
}
pub(super) fn press(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let mut out = CraftProduct::default();
    let Some(land) = g.land() else {
        return Ok(out);
    };
    let sea = Sea::of(g, land)?;
    for src in i.sources {
        let SourceBody::DeepWater { pressure, .. } = src.body else {
            continue;
        };
        let pressure = pressure * c.strength;
        let rays: Vec<Course> = crate::spatial::trace_paths(&src.geometry)
            .into_iter()
            .map(|r| Course {
                line: Geometry::LineString { coordinates: r },
                force: pressure,
                fade_m: RAY_REACH_M * c.extent,
            })
            .collect();
        coasts(g, &sea, src.id, &rays, i.wind, &mut out)?;
        let mut storm_starts = std::collections::BTreeMap::new();
        for route in i
            .routes
            .iter()
            .filter(|r| r.pressure_source == Some(src.id))
        {
            let wake = Course {
                fade_m: RAY_REACH_M * c.extent,
                ..Course::along(&route.points, route.strength * c.strength)
            };
            let route_len = g.k().length(&wake.line)?;
            storm_starts.insert(Id::v5(route.id, b"pressure storm"), wake.at(route_len));
            if let Some(ground) = wake
                .beam(g, WAKE)?
                .map(|b| g.at_sea(&b))
                .transpose()?
                .flatten()
            {
                push(
                    &mut out,
                    route.id,
                    LandscapeKind::ShelteredWake,
                    ground,
                    route.strength,
                );
            }
        }
        for track in i.storms.iter().filter(|s| s.source == src.id) {
            let arriving = storm_starts
                .get(&track.id)
                .copied()
                .unwrap_or(pressure)
                .min(pressure);
            let course = Course {
                fade_m: RAY_REACH_M * c.extent,
                ..Course::along(&track.points, arriving)
            };
            if let Some(ground) = course.storm_beam(g, STORM)? {
                push(
                    &mut out,
                    track.id,
                    LandscapeKind::StormTrack,
                    ground,
                    arriving,
                );
            }
        }
    }
    if let Some(fire) = i.fire {
        use LandscapeKind::*;
        let warm = of_kinds(&fire.landscapes, &[ActiveVein, EmberGround, ThawBelt]);
        meet_coast(g, land, &warm, Reaction::SteamShore, &mut out)?;
    }
    if let Some(aurora) = i.aurora {
        use LandscapeKind::*;
        let cold = of_kinds(
            &aurora.landscapes,
            &[ChargedIce, RimeGround, RelictColdValley, MeltLine],
        );
        meet_coast(g, land, &cold, Reaction::BreachedCoast, &mut out)?;
    }
    Ok(out)
}
/// A landscape of `kind` caused by `cause`, as strong as `force`.
fn push(out: &mut CraftProduct, cause: Id, kind: LandscapeKind, geometry: Geometry, force: f64) {
    let id = Id::v5(cause, format!("{kind:?}").as_bytes());
    out.landscapes.push(Landscape {
        id,
        source: id,
        carrier: cause,
        kind,
        geometry,
        strength: force.clamp(0.05, 1.),
        reach_m: SWATHE_M,
    });
}

/// A course force travels along: its line, its force where it sets out, and the metres
/// over which it fades to a third.
struct Course {
    line: Geometry,
    force: f64,
    fade_m: f64,
}
impl Course {
    fn along(points: &[Point], force: f64) -> Self {
        Self {
            line: Geometry::LineString {
                coordinates: points
                    .iter()
                    .copied()
                    .map(atlas_map::Position::XY)
                    .collect(),
            },
            force,
            fade_m: RAY_REACH_M,
        }
    }
    /// The force `along` metres out.
    fn at(&self, along: f64) -> f64 {
        self.force * (-along / self.fade_m).exp()
    }
    /// The sea and land where the course's force stands at least `mark`: at each point
    /// along it, out to where the beam's force across it falls to the mark.
    fn beam(&self, g: &Ground<'_>, mark: f64) -> Result<Option<Geometry>, String> {
        let width = |_: Point, along: f64| {
            let here = self.at(along);
            if here <= mark {
                0.
            } else {
                SWATHE_M * (here / mark).ln().sqrt()
            }
        };
        corridor(g.k(), &self.line, &width, &g.edge("pressure beams"))
    }
    /// Storm swathe attenuated both by distance along the track and by rising land relief.
    fn storm_beam(&self, g: &Ground<'_>, mark: f64) -> Result<Option<Geometry>, String> {
        let width = |p: Point, along: f64| {
            let rise = g.site(p).map_or(0., |s| s.height.max(0.));
            let here = self.at(along) * (-rise / STORM_RISE_M).exp();
            if here <= mark {
                0.
            } else {
                SWATHE_M * (here / mark).ln().sqrt()
            }
        };
        corridor(g.k(), &self.line, &width, &g.edge("pressure beams"))
    }
    /// The force where the course passes nearest `g`.
    fn reaching(
        &self,
        k: &dyn atlas_map::spatial::SpatialKernel,
        g: &Geometry,
    ) -> Result<f64, String> {
        let [on, _] = k.nearest_points(&self.line, g)?;
        let along = k.line_fraction(&self.line, on)? * k.length(&self.line)?;
        Ok(self.at(along))
    }
}
/// The sea a coast faces: the water within `OFFSHORE_M` of the land, split where it
/// stands open to the deep and where a shelf lies before the coast.
struct Sea {
    open: Option<Geometry>,
    shelf: Option<Geometry>,
}
impl Sea {
    fn of(g: &Ground<'_>, land: &Geometry) -> Result<Self, String> {
        let k = g.k();
        let edge = g.edge("offshore water");
        // The water off the coast the map holds: the land meets the map's own edge too.
        let off = shore(k, land, &|_, _| OFFSHORE_M, false, &edge)?;
        let on_map = off.map(|o| g.d.clip(&o)).transpose()?.flatten();
        let Some(offshore) = on_map.and_then(atlas_map::regions::polygon) else {
            return Ok(Self {
                open: None,
                shelf: None,
            });
        };
        let height = |p: Point| Ok(g.site(p)?.height);
        let deep = Contour {
            level: -OPEN_DEPTH_M,
            above: false,
            mesh_m: g.mesh_m(),
        };
        let open = level(k, &offshore, &height, deep, &edge)?;
        let shelf = match &open {
            Some(open) => areal_overlay(k, &offshore, open, Overlay::Difference)?,
            None => Some(offshore),
        };
        Ok(Self { open, shelf })
    }
}
/// The coasts the rays of a source reach: crushed and worn back where deep water lies
/// before them, fogged where a shelf breaks the force.
fn coasts(
    g: &Ground<'_>,
    sea: &Sea,
    source: Id,
    rays: &[Course],
    wind: &dyn Fn(Point) -> Option<Point>,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let k = g.k();
    let Some(land) = g.land() else {
        return Ok(());
    };
    if let Some(open) = &sea.open {
        for landing in landings(g, rays, open, CRUSH)? {
            let force = strongest(k, rays, &landing)?;
            let worn_m = (WORN_M_PER_FORCE * (force - CRUSH).max(0.) + g.mesh_m()).max(1_200.);
            let Some(crushed) = reached(g, land, &landing, worn_m)? else {
                continue;
            };
            let heart = crate::spatial::xy(k.interior_position(&landing)?);
            let id = Id::v5(
                source,
                format!(
                    "crush shore {} {}",
                    (heart[0] / 5_000.).round() as i64,
                    (heart[1] / 5_000.).round() as i64
                )
                .as_bytes(),
            );
            out.changes.push(WorldChange::Coast {
                cause: id,
                geometry: crushed.clone(),
            });
            out.landscapes.push(Landscape {
                id,
                source,
                carrier: source,
                kind: LandscapeKind::CrushShore,
                geometry: crushed,
                strength: force.clamp(0.05, 1.),
                reach_m: worn_m,
            });
        }
    }
    if let Some(shelf) = &sea.shelf {
        for landing in landings(g, rays, shelf, UPWELLING)? {
            let welling = strongest(k, rays, &landing)?;
            let Some(fogged) = fog(g, land, &landing, welling, wind)? else {
                continue;
            };
            let heart = crate::spatial::xy(k.interior_position(&landing)?);
            let id = Id::v5(
                source,
                format!(
                    "fog coast {} {}",
                    (heart[0] / 5_000.).round() as i64,
                    (heart[1] / 5_000.).round() as i64
                )
                .as_bytes(),
            );
            out.landscapes.push(Landscape {
                id,
                source,
                carrier: source,
                kind: LandscapeKind::FogCoast,
                geometry: fogged,
                strength: welling.min(1.),
                reach_m: FOG_FADE_M,
            });
        }
    }
    Ok(())
}
/// The pieces of `water` the rays' beams reach with at least `mark` of force: each beam
/// above the mark, and where two cross, the ground both hold above half of it.
fn landings(
    g: &Ground<'_>,
    rays: &[Course],
    water: &Geometry,
    mark: f64,
) -> Result<Vec<Geometry>, String> {
    let k = g.k();
    let mut shapes: Vec<Geometry> = vec![];
    let mut halves = vec![];
    for ray in rays {
        shapes.extend(ray.beam(g, mark)?);
        halves.extend(ray.beam(g, 0.5 * mark)?);
    }
    for (a, first) in halves.iter().enumerate() {
        for second in &halves[a + 1..] {
            shapes.extend(areal_overlay(k, first, second, Overlay::Intersection)?);
        }
    }
    let Some(all) = union(k, &shapes)? else {
        return Ok(vec![]);
    };
    Ok(areal_overlay(k, &all, water, Overlay::Intersection)?
        .map(pieces)
        .unwrap_or_default())
}
/// The strongest force any ray brings to `landing`.
fn strongest(
    k: &dyn atlas_map::spatial::SpatialKernel,
    rays: &[Course],
    landing: &Geometry,
) -> Result<f64, String> {
    let mut best: f64 = 0.;
    for ray in rays {
        best = best.max(ray.reaching(k, landing)?);
    }
    Ok(best)
}
/// The land within `inland_m` of where force lands off its coast.
fn reached(
    g: &Ground<'_>,
    land: &Geometry,
    landing: &Geometry,
    inland_m: f64,
) -> Result<Option<Geometry>, String> {
    let k = g.k();
    let reach = OFFSHORE_M + inland_m;
    let Some(near) = around(k, landing, &|_, _| reach, &g.edge("worn coast"))? else {
        return Ok(None);
    };
    let Some(coast) = shore(k, land, &|_, _| inland_m, true, &g.edge("worn coast"))? else {
        return Ok(None);
    };
    areal_overlay(k, &near, &coast, Overlay::Intersection)
}
/// Fog off the cold water welling up where a shelf breaks the force, carried inland on
/// the wind, thinning as it goes, until the ground rises out of it.
fn fog(
    g: &Ground<'_>,
    land: &Geometry,
    landing: &Geometry,
    welling: f64,
    wind: &dyn Fn(Point) -> Option<Point>,
) -> Result<Option<Geometry>, String> {
    if welling <= FOG {
        return Ok(None);
    }
    let k = g.k();
    let starts = g.rim(landing)?;
    let downwind = |p: Point| Ok(downwind(wind, p));
    let reach_m = (OFFSHORE_M + FOG_FADE_M * (welling / FOG).ln()).min(FOG_REACH_M);
    let carry = Carry {
        reach_m,
        step_m: g.mesh_m() / 2.,
        width_m: (2. * g.mesh_m()).max(reach_m * 0.16),
        spread: 0.3,
    };
    let Some(carried) = plume(k, &starts, &downwind, carry, &g.edge("fog"))? else {
        return Ok(None);
    };
    let Some(ashore) = areal_overlay(k, &carried, land, Overlay::Intersection)? else {
        return Ok(None);
    };
    let height = |p: Point| Ok(g.site(p)?.height);
    let low = Contour {
        level: FOG_RISE_M,
        above: false,
        mesh_m: g.mesh_m(),
    };
    level(k, &ashore, &height, low, &g.edge("fog"))
}
/// Where a pressed coast meets ground another craft holds: Fire boils it into a steam
/// shore, Aurora's charge holds against it until it breaches. The weakened coast gives
/// way to all the force it takes, worn twice as far inland.
fn meet_coast(
    g: &Ground<'_>,
    land: &Geometry,
    other: &[&Landscape],
    reaction: Reaction,
    out: &mut CraftProduct,
) -> Result<(), String> {
    use LandscapeKind::*;
    let own = out.landscapes.clone();
    let pressed = of_kinds(&own, &[CrushShore, FogCoast]);
    for (cause, geometry) in meet(g, other, &pressed, reaction, out)? {
        if reaction == Reaction::SteamShore {
            out.changes.push(WorldChange::Rock {
                cause,
                geometry: geometry.clone(),
                alteration: GroundAlteration::SteamFractures,
            });
        }
        let deeper = 2. * WORN_M_PER_FORCE;
        if let Some(worn) = reached(g, land, &geometry, deeper)? {
            out.changes.push(WorldChange::Coast {
                cause,
                geometry: worn,
            });
        }
    }
    Ok(())
}
