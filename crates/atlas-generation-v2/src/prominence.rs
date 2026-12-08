//! Prominence: how a kind of thing stands in the world, beside how publication shows it
//! ([ADR 0022](../../../docs/adr/0022-prominence-everyday-rare-and-individuals.md)).
//!
//! Declarative catalogue [`PROMINENCE_CATALOGUE`] separates prominence tiers and standing
//! rules from [`standing_out`]. Everyday kinds fill the world as distributions; rare kinds
//! exist as instances whose number their process sets; singular kinds are individuals by
//! nature. An instance of any kind that declares a standing becomes a named individual when
//! it stands out from its kind around it.
use crate::spatial::Point;
use atlas_map::Id;
use serde::{Deserialize, Serialize};

/// How common a kind of thing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    /// Fills the world: shown joined or listed, never counted out.
    Everyday,
    /// Discrete instances, as many as their process makes.
    Rare,
    /// Each instance is one of a kind.
    Singular,
}

/// When an instance of a kind stands out from its kind around it: it exceeds every other
/// within `within_m` by the share `margin`, and where none is that near, it is at least
/// as great as the kind's middle instance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    pub within_m: f64,
    pub margin: f64,
    /// When true, peers within [`SAME_SEAT_M`] belong to the same city/seat: the foremost
    /// peer represents that seat against rival seats instead of mutually cancelling.
    pub per_seat: bool,
}

/// A kind's place in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prominence {
    pub tier: Tier,
    /// Whether and how its instances become individuals; none for kinds that never do.
    pub standing: Option<Standing>,
}

/// One row of [`PROMINENCE_CATALOGUE`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProminenceSpec {
    pub layer: &'static str,
    pub kind: &'static str,
    pub prominence: Prominence,
}

/// One discrete thing a process made: its identity, the kind it belongs to, the class
/// it is compared within (a creature's lineage), where it is and its salience, the
/// magnitude its process owns (a peak's height, a settlement's census).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub id: Id,
    pub layer: String,
    pub kind: String,
    pub class: Option<Id>,
    pub at: Point,
    pub salience: f64,
}

/// Metres within which two landmarks of the same kind belong to the same city/seat.
const SAME_SEAT_M: f64 = 5_000.;

const EVERYDAY: Prominence = Prominence {
    tier: Tier::Everyday,
    standing: None,
};
const RARE: Prominence = Prominence {
    tier: Tier::Rare,
    standing: None,
};
const fn standing(tier: Tier, within_m: f64, margin: f64) -> Prominence {
    Prominence {
        tier,
        standing: Some(Standing {
            within_m,
            margin,
            per_seat: false,
        }),
    }
}
const fn seat_standing(tier: Tier, within_m: f64, margin: f64) -> Prominence {
    Prominence {
        tier,
        standing: Some(Standing {
            within_m,
            margin,
            per_seat: true,
        }),
    }
}
const fn spec(layer: &'static str, kind: &'static str, prominence: Prominence) -> ProminenceSpec {
    ProminenceSpec {
        layer,
        kind,
        prominence,
    }
}

/// Declarative catalogue of prominence tiers and standing rules by `(layer, kind)`.
/// Anything not listed defaults to [`EVERYDAY`].
pub const PROMINENCE_CATALOGUE: &[ProminenceSpec] = &[
    // Physical & geological features.
    // The great mountain of its country stands a ninth above every summit near it.
    spec("geology", "summit", standing(Tier::Everyday, 400_000., 1.1)),
    spec("geology", "volcano", RARE),
    spec("geology", "shield-volcano", RARE),
    spec("geology", "caldera", RARE),
    spec("geology", "cinder-cone", RARE),
    spec("geology", "crater", RARE),
    spec("geology", "steam-fractures", RARE),
    spec("rivers", "waterfall", RARE),
    spec("ice", "relict-icefield", RARE),
    // Settlements & fallen seats.
    spec(
        "settlements",
        "settlement",
        standing(Tier::Everyday, 800_000., 2.0),
    ),
    spec(
        "settlements",
        "ruin",
        standing(Tier::Rare, 1_200_000., 1.30),
    ),
    // Landmarks & civic/magical works.
    spec(
        "landmarks",
        "temple",
        seat_standing(Tier::Rare, 1_200_000., 1.5),
    ),
    spec(
        "landmarks",
        "palace",
        seat_standing(Tier::Rare, 1_200_000., 1.5),
    ),
    spec(
        "landmarks",
        "great-work",
        seat_standing(Tier::Rare, 900_000., 1.3),
    ),
    spec(
        "landmarks",
        "academy",
        seat_standing(Tier::Rare, 1_000_000., 1.35),
    ),
    spec(
        "landmarks",
        "fortress",
        seat_standing(Tier::Rare, 1_000_000., 1.35),
    ),
    spec(
        "landmarks",
        "battlefield",
        standing(Tier::Rare, 1_200_000., 1.25),
    ),
    spec("landmarks", "sanctuary", RARE),
    spec("landmarks", "dam", RARE),
    spec("landmarks", "forge-hall", RARE),
    spec("landmarks", "ice-archive", RARE),
    spec("landmarks", "sounding-station", RARE),
    spec("landmarks", "oath-court", RARE),
    spec("landmarks", "healing-spring", RARE),
    spec("landmarks", "door-house", RARE),
    // Wildlife & magic.
    spec("wildlife", "lair", standing(Tier::Rare, 1_500_000., 1.15)),
    spec("wildlife", "grove", standing(Tier::Rare, 1_500_000., 1.15)),
    spec("magic", "door", RARE),
    spec("magic", "wild-zone", RARE),
    spec("magic", "ward-interior", RARE),
];

/// The prominence of each kind publication shows, by its layer and kind.
pub fn prominence(layer: &str, kind: &str) -> Prominence {
    PROMINENCE_CATALOGUE
        .iter()
        .find(|row| row.layer == layer && row.kind == kind)
        .map_or(EVERYDAY, |row| row.prominence)
}

/// How far a standing reaches on a map of this scale: a refined map compares things
/// with their nearer neighbours.
pub fn reach_at(world: bool, region: bool) -> f64 {
    if world {
        1.
    } else if region {
        0.25
    } else {
        0.05
    }
}

/// The instances an instance is compared with: those of its kind and class.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Peers<'a> {
    layer: &'a str,
    kind: &'a str,
    class: Option<Id>,
}

/// Whether `other` strictly outranks `candidate` (higher salience, or equal salience with
/// smaller deterministic ID) within the same seat.
fn outranks(other: &Instance, candidate: &Instance) -> bool {
    other.salience > candidate.salience
        || (other.salience == candidate.salience && other.id < candidate.id)
}

/// The instances among `all` that stand out from their kind around them, at `scale` of
/// each kind's reach.
pub fn standing_out(all: &[Instance], scale: f64) -> Vec<&Instance> {
    let mut out = vec![];
    let mut groups: std::collections::BTreeMap<Peers<'_>, Vec<&Instance>> = Default::default();
    for i in all {
        let peers = Peers {
            layer: &i.layer,
            kind: &i.kind,
            class: i.class,
        };
        groups.entry(peers).or_default().push(i);
    }
    for (peers, members) in groups {
        let Some(s) = prominence(peers.layer, peers.kind).standing else {
            continue;
        };
        let within = s.within_m * scale;
        let same_seat = if s.per_seat {
            SAME_SEAT_M.min(within * 0.5)
        } else {
            0.
        };
        let mut sizes: Vec<f64> = members.iter().map(|m| m.salience).collect();
        sizes.sort_by(f64::total_cmp);
        let middle = sizes[sizes.len() / 2];
        for m in &members {
            if m.salience <= 0. {
                continue;
            }
            if s.per_seat
                && members
                    .iter()
                    .any(|o| o.id != m.id && distance(o.at, m.at) <= same_seat && outranks(o, m))
            {
                continue;
            }
            let near = members
                .iter()
                .filter(|o| o.id != m.id)
                .filter(|o| {
                    let d = distance(o.at, m.at);
                    d <= within && (!s.per_seat || d > same_seat)
                })
                .map(|o| o.salience)
                .fold(f64::NEG_INFINITY, f64::max);
            let stands = if near.is_finite() {
                m.salience >= s.margin * near
            } else {
                m.salience >= middle
            };
            if stands {
                out.push(*m);
            }
        }
    }
    out
}

fn distance(a: Point, b: Point) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(n: u8, at: Point, height: f64) -> Instance {
        Instance {
            id: Id::v5(Id::NIL, &[n]),
            layer: "geology".into(),
            kind: "summit".into(),
            class: None,
            at,
            salience: height,
        }
    }

    fn landmark(n: u8, kind: &str, at: Point, salience: f64) -> Instance {
        Instance {
            id: Id::v5(Id::NIL, &[n]),
            layer: "landmarks".into(),
            kind: kind.into(),
            class: None,
            at,
            salience,
        }
    }

    /// A mountain far above every summit near it stands out; its lesser neighbours and
    /// a near rival of the same height do not; a lone summit as high as most stands out.
    #[test]
    fn an_instance_stands_out_only_far_above_its_kind_around_it() {
        let all = [
            peak(1, [0., 0.], 5_900.),
            peak(2, [50_000., 0.], 3_800.),
            peak(3, [90_000., 0.], 4_200.),
            peak(4, [2_000_000., 0.], 3_000.),
            peak(5, [2_030_000., 0.], 3_100.),
            peak(6, [5_000_000., 0.], 4_000.),
        ];
        let ids: Vec<u8> = standing_out(&all, 1.)
            .iter()
            .map(|i| all.iter().position(|a| a.id == i.id).unwrap() as u8 + 1)
            .collect();
        assert_eq!(ids, [1, 6]);
        // At a region's reach the second country's summits are too far apart to compare.
        let near: Vec<Id> = standing_out(&all[3..5], 0.001)
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(near, [Id::v5(Id::NIL, &[5])]);
    }

    /// Everyday kinds without a standing never yield individuals.
    #[test]
    fn kinds_without_a_standing_never_stand_out() {
        let mut v = peak(1, [0., 0.], 1.);
        v.kind = "volcano".into();
        assert!(standing_out(&[v], 1.).is_empty());
        assert_eq!(prominence("geology", "volcano").tier, Tier::Rare);
        assert_eq!(prominence("biomes", "swamp").tier, Tier::Everyday);
    }

    /// Two great works in the same metropolis do not mutually annihilate: the foremost
    /// wonder represents its city against rival cities.
    #[test]
    fn two_great_works_in_one_metropolis_yield_the_foremost_notable() {
        let metropolis_palace = landmark(1, "great-work", [100_000., 100_000.], 250_000.);
        let metropolis_walls = landmark(2, "great-work", [100_800., 100_200.], 220_000.);
        let smaller_rival = landmark(3, "great-work", [400_000., 100_000.], 120_000.);
        let winners: Vec<Id> = standing_out(
            &[metropolis_palace.clone(), metropolis_walls, smaller_rival],
            1.,
        )
        .into_iter()
        .map(|i| i.id)
        .collect();
        assert_eq!(winners, vec![metropolis_palace.id]);
    }

    /// Equal-salience great works in the same city still break ties deterministically so one
    /// stands out instead of zero.
    #[test]
    fn equal_salience_works_in_same_city_break_ties_cleanly() {
        let a = landmark(10, "great-work", [100_000., 100_000.], 200_000.);
        let b = landmark(11, "great-work", [100_500., 100_000.], 200_000.);
        let all = [a, b];
        let winners = standing_out(&all, 1.);
        assert_eq!(winners.len(), 1);
    }

    /// Academies, fortresses, battlefields, and ruins declare Rare standing in the catalogue.
    #[test]
    fn catalogue_grants_standing_to_academies_fortresses_battlefields_and_ruins() {
        for (layer, kind) in [
            ("landmarks", "academy"),
            ("landmarks", "fortress"),
            ("landmarks", "battlefield"),
            ("settlements", "ruin"),
        ] {
            let p = prominence(layer, kind);
            assert_eq!(p.tier, Tier::Rare, "{layer}/{kind}");
            assert!(
                p.standing.is_some(),
                "{layer}/{kind} should declare standing"
            );
        }
        let grand = landmark(1, "academy", [100_000., 100_000.], 180_000.);
        let minor = landmark(2, "academy", [300_000., 100_000.], 60_000.);
        let winners: Vec<Id> = standing_out(&[grand.clone(), minor], 1.)
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(winners, vec![grand.id]);
    }
}
