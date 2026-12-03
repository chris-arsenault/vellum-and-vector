//! Aurora: a charge that falls from the sky toward cold ground and gathers in ice. Thick,
//! old ice holds it; thin ice and warm ground let it drain toward colder ground, and warm
//! ground loses it. Ground the old ice sheets covered keeps some of it long after the ice
//! has gone. Where it holds, ice outlasts its climate, the ground cools and the rock
//! weakens; where it falls away at the ice's edge, the preserved ground thaws into a
//! fertile strip.
use super::{
    lattice::{Lattice, Region},
    meeting::meet,
    *,
};
use crate::{
    chance::{seep, Chance, Noise},
    geography::Upstream,
    hydrology::IceGeography,
    magic_foundations::{MagicSources, SourceBody},
};
use atlas_map::Position;
#[cfg(test)]
#[path = "aurora_tests.rs"]
mod tests;

/// How firmly ice of each kind holds charge, from nought (lets it all drain) to one.
const HOLD_ICE_CAP: f64 = 1.;
const HOLD_GLACIER: f64 = 0.75;
const HOLD_SNOWFIELD: f64 = 0.35;
const HOLD_RELICT: f64 = 0.3;
/// How firmly bare ground holds charge at its coldest.
const HOLD_COLD_GROUND: f64 = 0.15;
/// Metres charge can drain toward the cold, a station a round, and the share of what thin
/// ground does not hold that moves toward colder ground in a round.
const DRAIN_REACH_M: f64 = 300_000.;
const DRAIN_SHARE: f64 = 0.5;
/// The share warm ground loses each round at its warmest.
const WARM_LOSS: f64 = 0.3;
/// Charge that makes charged ice, rime ground off the ice, and a cold valley on the
/// ground old ice left.
const CHARGED_ICE: f64 = 0.15;
const RIME: f64 = 0.08;
const RELICT_COLD: f64 = 0.06;
/// The fall in charge across an ice edge that marks a melt line.
const MELT_LINE_FALL: f64 = 0.1;
/// Degrees full charge cools the air, and the most of its melt charged ice keeps.
const COOLING_C: f64 = 3.;
const MOST_KEPT: f64 = 0.6;
/// The least Fire warmth and Aurora charge that strain against each other into a
/// cracked rim where they meet.
const RIM_WARMTH_C: f64 = 0.5;
const RIM_CHARGE: f64 = 0.08;

pub(super) fn realize(
    g: &Ground<'_>,
    up: &Upstream<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    gather(
        g,
        &Inputs {
            sources: &up.get::<MagicSources>()?.records,
            ice: up.get()?,
            fire: up.optional::<FireCraft>()?.map(|f| &f.0),
        },
        c,
    )
}
/// What Aurora reads of the world: the sources whose charge it binds, the ice that holds
/// it, and the Fire it meets.
pub(super) struct Inputs<'a> {
    pub sources: &'a [crate::magic_foundations::Source],
    pub ice: &'a IceGeography,
    pub fire: Option<&'a CraftProduct>,
}
pub(super) fn gather(
    g: &Ground<'_>,
    i: &Inputs<'_>,
    c: &CraftControls,
) -> Result<CraftProduct, String> {
    let l = Lattice::new(g);
    let held = Holding::new(g, &l, i.ice)?;
    let charge = drain(&l, &held, c);
    let mut out = CraftProduct::default();
    landscapes(&l, &held, &charge, &mut out)?;
    if let Some(fire) = i.fire {
        rims(&l, &charge, fire, &mut out)?;
    }
    bind(i, &mut out);
    let cooling: Vec<f64> = charge.iter().map(|q| -COOLING_C * q.min(1.)).collect();
    out.air = Some(l.air(&cooling, &vec![0.; l.len()]));
    out.field = Some(l.field(&charge));
    Ok(out)
}

/// How firmly each station holds charge, the ice over it, and whether old ice covered it.
struct Holding {
    hold: Vec<f64>,
    ice: Vec<Option<Id>>,
    relict: Vec<bool>,
}
impl Holding {
    fn new(g: &Ground<'_>, l: &Lattice<'_, '_>, ice: &IceGeography) -> Result<Self, String> {
        let k = g.d.kernel;
        let points: Vec<_> = g.m.points.iter().copied().map(Position::XY).collect();
        let grain = Noise::new(
            Chance::for_seed(g.seed, "aurora ice grain"),
            l.spacing() * 2.,
            4,
        );
        let mut hold: Vec<f64> = (0..l.len())
            .map(|i| {
                let t = g.m.sites[i].climate.temperature_c;
                if l.land(i) {
                    HOLD_COLD_GROUND * (-t / 10.).clamp(0., 1.)
                } else {
                    0.
                }
            })
            .collect();
        let mut under = vec![None; l.len()];
        let mut relict = vec![false; l.len()];
        for r in &ice.records {
            let kind = match r.kind.as_str() {
                "ice-cap" => HOLD_ICE_CAP,
                "glacier" => HOLD_GLACIER,
                "snowfield" => HOLD_SNOWFIELD,
                "relict-icefield" => HOLD_RELICT,
                _ => continue,
            };
            let Some(area) = k
                .buffer(&r.geometry, 0.)?
                .and_then(atlas_map::regions::polygon)
            else {
                continue;
            };
            for (n, inside) in k.covers_points(&area, &points)?.into_iter().enumerate() {
                if !inside || !g.m.active.has(n) {
                    continue;
                }
                // Ice is uneven: its grain varies how firmly each part of it holds.
                let firm = kind * (0.7 + 0.6 * grain.unit(g.m.points[n]));
                if r.kind == "relict-icefield" {
                    relict[n] = true;
                } else if under[n].is_none() || firm > hold[n] {
                    under[n] = Some(r.id);
                }
                hold[n] = hold[n].max(firm.min(1.));
            }
        }
        Ok(Self {
            hold,
            ice: under,
            relict,
        })
    }
}

/// Charge falls from the sky by each station's supply onto ground that can hold it,
/// then drains round by round toward colder ground through what does not hold it, warm
/// ground losing some each round; it gathers where it is held.
fn drain(l: &Lattice<'_, '_>, held: &Holding, c: &CraftControls) -> Vec<f64> {
    let sites = &l.g.m.sites;
    let mut charge: Vec<f64> = (0..l.len())
        .map(|i| {
            if l.land(i) {
                sites[i].climate.aurora_potential * c.strength * (0.3 + 0.7 * held.hold[i])
            } else {
                0.
            }
        })
        .collect();
    // Each station drains toward its coldest neighbour that is colder than itself.
    let colder: Vec<Option<usize>> = (0..l.len())
        .map(|i| {
            let t = |j: usize| sites[j].climate.temperature_c;
            l.neighbors(i)
                .filter(|&(j, _)| l.land(j) && t(j) < t(i))
                .min_by(|a, b| t(a.0).total_cmp(&t(b.0)))
                .map(|(j, _)| j)
        })
        .collect();
    let spread = DRAIN_SHARE * c.extent.min(2.) * 0.5;
    for _ in 0..l.rounds(DRAIN_REACH_M) {
        let mut next = charge.clone();
        for i in (0..l.len()).filter(|&i| l.land(i)) {
            let warm = (sites[i].climate.temperature_c / 15.).clamp(0., 1.);
            next[i] -= charge[i] * WARM_LOSS * warm;
            if let Some(j) = colder[i] {
                let moving = charge[i] * (1. - held.hold[i]) * DRAIN_SHARE;
                next[i] -= moving;
                next[j] += moving;
            }
        }
        charge = next;
        seep(l, &mut charge, spread, |i| {
            if l.land(i) {
                1. - held.hold[i]
            } else {
                0.
            }
        });
    }
    charge.iter().map(|q| q.max(0.)).collect()
}

/// The ground the charge gathered on: charged ice, rime ground about it, cold valleys on
/// ground old ice left, and the melt line where charge falls away at the ice's edge.
fn landscapes(
    l: &Lattice<'_, '_>,
    held: &Holding,
    charge: &[f64],
    out: &mut CraftProduct,
) -> Result<(), String> {
    let where_ = |keep: &dyn Fn(usize) -> bool, least: f64| -> Vec<f64> {
        (0..l.len())
            .map(|i| {
                if l.land(i) && keep(i) {
                    charge[i] - least
                } else {
                    -1.
                }
            })
            .collect()
    };
    let iced = |i: usize| held.ice[i].is_some();
    let melt: Vec<f64> = (0..l.len())
        .map(|i| {
            if !l.land(i) || iced(i) {
                return -1.;
            }
            l.neighbors(i)
                .filter(|&(j, _)| iced(j))
                .map(|(j, _)| charge[j] - charge[i] - MELT_LINE_FALL)
                .reduce(f64::max)
                .unwrap_or(-1.)
        })
        .collect();
    let kinds = [
        (
            LandscapeKind::ChargedIce,
            where_(&iced, CHARGED_ICE),
            CHARGED_ICE,
        ),
        (
            LandscapeKind::RimeGround,
            where_(&|i| !iced(i) && !held.relict[i], RIME),
            RIME,
        ),
        (
            LandscapeKind::RelictColdValley,
            where_(&|i| !iced(i) && held.relict[i], RELICT_COLD),
            RELICT_COLD,
        ),
        (LandscapeKind::MeltLine, melt, MELT_LINE_FALL),
    ];
    for (kind, values, floor) in kinds {
        for Region { cells, geometry } in l.regions(&values, true)? {
            let mean = cells.iter().map(|&i| charge[i]).sum::<f64>() / cells.len() as f64;
            let id = Id::v5(l.g.d.id("aurora", cells[0]), format!("{kind:?}").as_bytes());
            match kind {
                LandscapeKind::ChargedIce => {
                    if let Some(ice) = cells.iter().find_map(|&i| held.ice[i]) {
                        out.changes.push(WorldChange::PreserveIce {
                            cause: id,
                            ice,
                            geometry: geometry.clone(),
                            fraction: (mean * 1.2).clamp(0., MOST_KEPT),
                        });
                    }
                }
                LandscapeKind::RelictColdValley => out.changes.push(WorldChange::Rock {
                    cause: id,
                    geometry: geometry.clone(),
                    alteration: GroundAlteration::WeakenedRock,
                }),
                _ => {}
            }
            out.landscapes.push(Landscape {
                id,
                source: id,
                carrier: cells.iter().find_map(|&i| held.ice[i]).unwrap_or(id),
                kind,
                geometry,
                strength: (mean / (floor * 4.)).clamp(0.05, 1.),
                reach_m: l.spacing(),
            });
        }
    }
    Ok(())
}

/// Where Fire's warmth and Aurora's charge both hold ground, they strain against each
/// other, and the ground between cracks: a thermal rim of cracked ground.
fn rims(
    l: &Lattice<'_, '_>,
    charge: &[f64],
    fire: &CraftProduct,
    out: &mut CraftProduct,
) -> Result<(), String> {
    let Some(warmth) = &fire.field else {
        return Ok(());
    };
    let strain: Vec<f64> = (0..l.len())
        .map(|i| {
            if !l.land(i) {
                return -1.;
            }
            let w = warmth.at(l.g.m.points[i]);
            (w / RIM_WARMTH_C).min(charge[i] / RIM_CHARGE) - 1.
        })
        .collect();
    for (cause, geometry) in meet(l, &strain, &fire.landscapes, Reaction::CrackedRim, out)? {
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
