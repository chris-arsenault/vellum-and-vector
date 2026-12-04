//! Prominence: how a kind of thing stands in the world, beside how publication shows it
//! ([ADR 0022](../../../docs/adr/0022-prominence-everyday-rare-and-individuals.md)).
//! Everyday kinds fill the world as distributions; rare kinds exist as instances whose
//! number their process sets; singular kinds are individuals by nature. An instance of
//! any kind that declares a standing becomes a named individual when it stands out from
//! its kind around it.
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
}
/// A kind's place in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prominence {
    pub tier: Tier,
    /// Whether and how its instances become individuals; none for kinds that never do.
    pub standing: Option<Standing>,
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
        standing: Some(Standing { within_m, margin }),
    }
}

/// The prominence of each kind publication shows, by its layer and kind.
pub fn prominence(layer: &str, kind: &str) -> Prominence {
    use Tier::*;
    match (layer, kind) {
        // The great mountain of its country stands far above every summit near it, as
        // Kilimanjaro stands a ninth above Mount Kenya.
        ("geology", "summit") => standing(Everyday, 400_000., 1.1),
        ("geology", "volcano" | "shield-volcano" | "caldera" | "cinder-cone") => RARE,
        ("geology", "crater" | "steam-fractures") | ("rivers", "waterfall") => RARE,
        ("ice", "relict-icefield") => RARE,
        // The first city of a wide country is far larger than any near it.
        ("settlements", "settlement") => standing(Everyday, 800_000., 2.),
        (
            "landmarks",
            "sanctuary" | "dam" | "academy" | "fortress" | "battlefield" | "forge-hall"
            | "ice-archive" | "sounding-station" | "oath-court" | "healing-spring" | "door-house",
        )
        | ("settlements", "ruin") => RARE,
        // A faith's first temple and a power's seat: the greatest of a wide country is an
        // individual.
        ("landmarks", "temple" | "palace") => standing(Rare, 1_200_000., 1.5),
        // A great work stands for the place that built it; the greatest are wonders.
        ("landmarks", "great-work") => standing(Rare, 900_000., 1.3),
        // A haven is a rare landscape; the greatest of a wide country stands out.
        ("wildlife", "haven") => standing(Rare, 1_500_000., 1.5),
        // Each creature of rare standing holds its lair; the greatest of its kind in a
        // wide country is a named individual.
        ("wildlife", "lair" | "grove") => standing(Rare, 1_500_000., 1.15),
        ("magic", "door" | "wild-zone" | "ward-interior") => RARE,
        _ => EVERYDAY,
    }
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
        let mut sizes: Vec<f64> = members.iter().map(|m| m.salience).collect();
        sizes.sort_by(f64::total_cmp);
        let middle = sizes[sizes.len() / 2];
        for m in &members {
            let near = members
                .iter()
                .filter(|o| o.id != m.id)
                .filter(|o| distance(o.at, m.at) <= within)
                .map(|o| o.salience)
                .fold(f64::NEG_INFINITY, f64::max);
            let stands = if near.is_finite() {
                m.salience >= s.margin * near
            } else {
                m.salience >= middle
            };
            if stands && m.salience > 0. {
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
}
