//! Prominence: how a kind of thing stands in the world, beside how publication shows it
//! ([ADR 0022](../../../docs/adr/0022-prominence-everyday-rare-and-individuals.md)).
//!
//! The [`PROMINENCE`] catalogue holds the tier and standing of the published kinds that are
//! not everyday; [`standing_out`] applies the standings. Everyday kinds fill the world as
//! distributions; rare kinds exist as instances whose number their process sets; singular
//! kinds are individuals by nature. An instance of any kind that declares a standing
//! becomes a named individual when it stands out from its kind around it.
use crate::spatial::Point;
use atlas_catalogue::{Catalogue, CatalogueItem, Entry};
use atlas_map::Id;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How common a kind of thing is.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Standing {
    pub within_m: f64,
    pub margin: f64,
    /// When true, peers within [`SAME_SEAT_M`] belong to the same city/seat: the foremost
    /// peer represents that seat against rival seats instead of mutually cancelling.
    pub per_seat: bool,
}

/// A published kind by its layer and kind, as records carry them.
pub type KindKey = (&'static str, &'static str);

/// The place in the world of one published kind of [`PROMINENCE`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProminenceFacts {
    #[serde(flatten)]
    pub entry: Entry<KindKey>,
    pub tier: Tier,
    /// Whether and how its instances become individuals; none for kinds that never do.
    pub standing: Option<Standing>,
}
impl ProminenceFacts {
    /// The tier of a kind the catalogue does not list: everyday. An unlisted kind has no
    /// standing, so its instances never become individuals.
    pub const UNLISTED: Tier = Tier::Everyday;
}
impl CatalogueItem for ProminenceFacts {
    type Key = KindKey;
    fn entry(&self) -> &Entry<KindKey> {
        &self.entry
    }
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

/// A rare kind whose instances never become individuals.
const fn rare(key: KindKey, name: &'static str) -> ProminenceFacts {
    ProminenceFacts {
        entry: Entry::new(key, name),
        tier: Tier::Rare,
        standing: None,
    }
}
/// A kind whose instances become individuals when they exceed every other within
/// `within_m` by the share `margin`.
const fn standing(
    key: KindKey,
    name: &'static str,
    tier: Tier,
    [within_m, margin]: [f64; 2],
) -> ProminenceFacts {
    ProminenceFacts {
        entry: Entry::new(key, name),
        tier,
        standing: Some(Standing {
            within_m,
            margin,
            per_seat: false,
        }),
    }
}
/// A standing in which the works of one seat stand together against rival seats.
const fn seat_standing(
    key: KindKey,
    name: &'static str,
    tier: Tier,
    within_margin: [f64; 2],
) -> ProminenceFacts {
    let mut facts = standing(key, name, tier, within_margin);
    if let Some(s) = &mut facts.standing {
        s.per_seat = true;
    }
    facts
}

/// The tier and standing of every published kind that is not everyday, by layer and
/// kind. A kind it does not list is [`ProminenceFacts::UNLISTED`].
pub static PROMINENCE: Catalogue<ProminenceFacts> = Catalogue {
    id: "prominence",
    name: "Prominence",
    about: "How each published kind stands in the world: everyday kinds fill it, rare \
            kinds are counted one by one, and a kind with a standing names the instances \
            that stand out from their kind around them.",
    items: &[
        rare(("geology", "caldera"), "Caldera"),
        rare(("geology", "cinder-cone"), "Cinder cone"),
        rare(("geology", "crater"), "Crater"),
        rare(("geology", "shield-volcano"), "Shield volcano"),
        rare(("geology", "steam-fractures"), "Steam fractures"),
        // The great mountain of its country stands a ninth above every summit near it.
        standing(
            ("geology", "summit"),
            "Summit",
            Tier::Everyday,
            [400_000., 1.1],
        ),
        rare(("geology", "volcano"), "Volcano"),
        rare(("ice", "relict-icefield"), "Relict icefield"),
        seat_standing(
            ("landmarks", "academy"),
            "Academy",
            Tier::Rare,
            [1_000_000., 1.35],
        ),
        standing(
            ("landmarks", "battlefield"),
            "Battlefield",
            Tier::Rare,
            [1_200_000., 1.25],
        ),
        rare(("landmarks", "dam"), "Dam"),
        rare(("landmarks", "door-house"), "Door house"),
        rare(("landmarks", "forge-hall"), "Forge hall"),
        seat_standing(
            ("landmarks", "fortress"),
            "Fortress",
            Tier::Rare,
            [1_000_000., 1.35],
        ),
        seat_standing(
            ("landmarks", "great-work"),
            "Great work",
            Tier::Rare,
            [900_000., 1.3],
        ),
        rare(("landmarks", "healing-spring"), "Healing spring"),
        rare(("landmarks", "ice-archive"), "Ice archive"),
        rare(("landmarks", "oath-court"), "Oath court"),
        seat_standing(
            ("landmarks", "palace"),
            "Palace",
            Tier::Rare,
            [1_200_000., 1.5],
        ),
        rare(("landmarks", "sanctuary"), "Sanctuary"),
        rare(("landmarks", "sounding-station"), "Sounding station"),
        seat_standing(
            ("landmarks", "temple"),
            "Temple",
            Tier::Rare,
            [1_200_000., 1.5],
        ),
        rare(("magic", "door"), "Door"),
        rare(("magic", "ward-interior"), "Ward interior"),
        rare(("magic", "wild-zone"), "Wild zone"),
        rare(("rivers", "cataract"), "Cataract"),
        rare(("rivers", "rapids"), "Rapids"),
        rare(("rivers", "waterfall"), "Waterfall"),
        standing(
            ("settlements", "ruin"),
            "Ruin",
            Tier::Rare,
            [1_200_000., 1.30],
        ),
        standing(
            ("settlements", "settlement"),
            "Settlement",
            Tier::Everyday,
            [800_000., 2.0],
        ),
        standing(
            ("wildlife", "grove"),
            "Grove",
            Tier::Rare,
            [1_500_000., 1.15],
        ),
        standing(("wildlife", "lair"), "Lair", Tier::Rare, [1_500_000., 1.15]),
    ],
};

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
        let listed = PROMINENCE.find(|&(l, k)| (l, k).cmp(&(peers.layer, peers.kind)));
        let Some(s) = listed.and_then(|p| p.standing) else {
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

    fn listed(layer: &str, kind: &str) -> Option<&'static ProminenceFacts> {
        PROMINENCE.find(|&(l, k)| (l, k).cmp(&(layer, kind)))
    }

    #[test]
    fn the_catalogue_keeps_the_contract() {
        assert_eq!(PROMINENCE.check(), Ok(()));
        assert_eq!(
            listed("geology", "summit").map(|p| p.id()),
            Some("geology:summit".into())
        );
    }

    /// Everyday kinds without a standing never yield individuals.
    #[test]
    fn kinds_without_a_standing_never_stand_out() {
        let mut v = peak(1, [0., 0.], 1.);
        v.kind = "volcano".into();
        assert!(standing_out(&[v], 1.).is_empty());
        assert_eq!(
            listed("geology", "volcano").map(|p| p.tier),
            Some(Tier::Rare)
        );
        assert!(listed("biomes", "swamp").is_none());
        let mut swamp = peak(2, [0., 0.], 1.);
        (swamp.layer, swamp.kind) = ("biomes".into(), "swamp".into());
        assert!(standing_out(&[swamp], 1.).is_empty());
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
            let p = listed(layer, kind).unwrap();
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
