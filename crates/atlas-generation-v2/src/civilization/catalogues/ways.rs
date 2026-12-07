//! Declarative catalogues for cultural axes: [`Living`], [`Governance`], [`Building`],
//! [`Rite`], and [`Ways`] composition off the station lattice.
//!
//! Every rule uses commensurable `[0..2]` scores grounded in [`PointGround`] and
//! [`FolkKind`], with bounded keyed [`Chance`] tie-breaks (`±TIE_JITTER`).
use super::{folk::FolkKind, PointGround};
use crate::{
    chance::Chance,
    civilization::{
        country::{craft_slot, Living, CRAFTS},
        peoples::{Building, Governance, Kinship, Pattern, Practice, Rite, Ways},
    },
    crafts::Craft,
    ecology::{Habitat, Relief},
};

/// Bounded keyed chance tie-break on `[0..2]` building and rite scores so near-ties vary
/// across seeds without overturning strong geographic/craft signals.
const TIE_JITTER: [f64; 2] = [-0.08, 0.08];

/// Declarative facts for one [`Living`] way.
#[derive(Clone, Copy, Debug)]
pub struct LivingFacts {
    pub living: Living,
    /// People a square kilometre of ideal ground for this living supports.
    pub density_km2: f64,
    pub mobile_weight: f64,
}

impl LivingFacts {
    pub const ALL: [Self; 5] = [
        Self {
            living: Living::Cultivation,
            density_km2: 70.,
            mobile_weight: 0.,
        },
        Self {
            living: Living::Herding,
            density_km2: 8.,
            mobile_weight: 1.0,
        },
        Self {
            living: Living::Fishing,
            density_km2: 15.,
            mobile_weight: 0.,
        },
        Self {
            living: Living::Foraging,
            density_km2: 1.,
            mobile_weight: 0.75,
        },
        Self {
            living: Living::Fungal,
            density_km2: 45.,
            mobile_weight: 0.,
        },
    ];

    /// Off-lattice suitability (0..=1) of `ground` for this way of living.
    pub fn support(self, g: &PointGround) -> f64 {
        if g.hard_unpeopled {
            return 0.;
        }
        match self.living {
            Living::Cultivation => cultivation_support(g),
            Living::Herding => herding_support(g),
            Living::Fishing => fishing_support(g),
            Living::Foraging => foraging_support(g),
            Living::Fungal => fungal_support(g),
        }
    }
}

fn cultivation_support(g: &PointGround) -> f64 {
    if g.relief == Relief::Ice || g.mean_c < 2. || g.moisture < 0.22 {
        return 0.;
    }
    let warmth = ((g.mean_c - 2.) / 14.).clamp(0., 1.);
    let wet = ((g.moisture - 0.22) / 0.55).clamp(0., 1.);
    let level = (1. - (g.slope / 0.20).clamp(0., 1.))
        * (1. - ((g.height_m - 1_200.) / 1_400.).clamp(0., 1.));
    let bonus = 1. + 0.45 * g.floodplain.min(0.4) + 0.25 * g.soil_fertility;
    (warmth * wet * level * bonus).clamp(0., 1.)
}

fn herding_support(g: &PointGround) -> f64 {
    if g.relief == Relief::Ice || g.mean_c < -8. {
        return 0.;
    }
    let open = (1. - 0.75 * g.woodland).clamp(0.1, 1.);
    let wet = if g.moisture < 0.08 {
        0.
    } else if g.moisture < 0.55 {
        ((g.moisture - 0.08) / 0.30).clamp(0., 1.)
    } else {
        (1. - (g.moisture - 0.55) * 0.6).clamp(0.3, 1.)
    };
    let elev = (1. - ((g.height_m - 2_400.) / 1_200.).clamp(0., 1.)).max(0.);
    (open * wet * elev).clamp(0., 1.)
}

fn fishing_support(g: &PointGround) -> f64 {
    let water_access = (g.shore * 1.1 + g.river_access * 0.8 + g.lake * 1.2).clamp(0., 1.);
    if water_access <= 0.02 || g.relief == Relief::Ice {
        return 0.;
    }
    let mild = ((g.mean_c + 8.) / 16.).clamp(0.15, 1.);
    (water_access * mild).clamp(0., 1.)
}

fn foraging_support(g: &PointGround) -> f64 {
    if g.relief == Relief::Ice || g.moisture < 0.12 {
        return 0.;
    }
    let green = g.crafts[craft_slot(Craft::Greenwood)];
    let bio = (0.25 + 0.65 * g.woodland + 0.45 * green).clamp(0., 1.);
    let wet = (g.moisture / 0.45).clamp(0.15, 1.);
    (bio * wet).clamp(0., 1.)
}

fn fungal_support(g: &PointGround) -> f64 {
    let mire = matches!(
        g.habitat,
        Some(
            Habitat::FungalForest
                | Habitat::FungalMire
                | Habitat::Bog
                | Habitat::Fen
                | Habitat::Swamp
        )
    );
    let moist = (g.moisture / 0.6).clamp(0., 1.);
    let salt_fire = (g.crafts[craft_slot(Craft::Fire)] * 0.4
        + g.crafts[craft_slot(Craft::Salt)] * 0.3)
        .min(0.4);
    let base = if mire {
        0.85
    } else {
        0.12 * moist * g.woodland + salt_fire
    };
    base.clamp(0., 1.)
}

/// Declarative facts for one [`Governance`] form.
#[derive(Clone, Copy, Debug)]
pub struct GovernanceFacts {
    pub governance: Governance,
    pub openness_mod: f64,
    pub reach_mod: f64,
    /// Shift on settlement prosperity inequality (negative compresses toward communal parity).
    pub inequality_mod: f64,
    /// Workshop / manufactured-wares output multiplier.
    pub ware_mod: f64,
    /// Demand multiplier on arms and military gear.
    pub martial_demand: f64,
}

impl GovernanceFacts {
    pub const ALL: [Self; 6] = [
        Self {
            governance: Governance::Kingship,
            openness_mod: 0.0,
            reach_mod: 1.0,
            inequality_mod: 0.15,
            ware_mod: 1.0,
            martial_demand: 1.35,
        },
        Self {
            governance: Governance::Council,
            openness_mod: 0.08,
            reach_mod: 0.85,
            inequality_mod: -0.18,
            ware_mod: 1.10,
            martial_demand: 0.80,
        },
        Self {
            governance: Governance::Merchants,
            openness_mod: 0.15,
            reach_mod: 0.75,
            inequality_mod: 0.10,
            ware_mod: 1.30,
            martial_demand: 0.85,
        },
        Self {
            governance: Governance::Temple,
            openness_mod: -0.08,
            reach_mod: 0.90,
            inequality_mod: 0.0,
            ware_mod: 0.95,
            martial_demand: 0.95,
        },
        Self {
            governance: Governance::Clans,
            openness_mod: -0.05,
            reach_mod: 0.70,
            inequality_mod: -0.08,
            ware_mod: 0.80,
            martial_demand: 1.15,
        },
        Self {
            governance: Governance::Khanate,
            openness_mod: -0.05,
            reach_mod: 1.25,
            inequality_mod: 0.05,
            ware_mod: 0.65,
            martial_demand: 1.45,
        },
    ];

    pub fn of(g: Governance) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.governance == g)
            .unwrap_or(Self::ALL[0])
    }

    pub fn choose(
        pattern: Pattern,
        urbanism: f64,
        seafaring: f64,
        folk: &FolkKind,
        draw: Chance,
    ) -> Governance {
        let scores = [
            (
                Governance::Khanate,
                if pattern == Pattern::Mobile {
                    1.3
                } else {
                    0.15
                },
            ),
            (
                Governance::Clans,
                if matches!(pattern, Pattern::Mobile | Pattern::Dispersed) {
                    1.05
                } else {
                    0.25
                },
            ),
            (
                Governance::Merchants,
                0.25 + urbanism * 0.9 + seafaring * 0.75,
            ),
            (
                Governance::Council,
                0.45 + (1. - folk.openness) * 0.35
                    + if pattern == Pattern::Nucleated {
                        0.35
                    } else {
                        0.
                    },
            ),
            (Governance::Kingship, 0.50 + urbanism * 0.65),
            (Governance::Temple, 0.35 + (1. - folk.openness) * 0.3),
        ];
        scores
            .into_iter()
            .enumerate()
            .max_by(|(ia, (ga, sa)), (ib, (gb, sb))| {
                let fa =
                    sa + if *ga == folk.default_governance {
                        0.45
                    } else {
                        0.
                    } + draw.between([*ia as f64, 31.], [-0.15, 0.15]);
                let fb =
                    sb + if *gb == folk.default_governance {
                        0.45
                    } else {
                        0.
                    } + draw.between([*ib as f64, 31.], [-0.15, 0.15]);
                fa.total_cmp(&fb)
            })
            .map_or(folk.default_governance, |(_, (g, _))| g)
    }
}

/// Choose building tradition using commensurable `[0..2]` scores grounded in materials,
/// climate, craft, and settlement pattern (zero coin flips).
pub fn choose_building(
    g: &PointGround,
    pattern: Pattern,
    greenwood_depth: f64,
    folk: &FolkKind,
    draw: Chance,
) -> Building {
    let stone_bias = if folk.tolerates_alpine { 0.45 } else { 0. };
    let candidates = [
        (
            Building::Hide,
            if pattern == Pattern::Mobile { 1.95 } else { 0. },
        ),
        (
            Building::Living,
            if greenwood_depth >= 0.35 {
                0.55 + 1.3 * greenwood_depth
            } else {
                0.
            },
        ),
        (
            Building::Stone,
            0.30 + 0.95 * ((g.height_m - 350.) / 1_000.).clamp(0., 1.) + stone_bias,
        ),
        (
            Building::Earth,
            0.30 + 1.05 * ((0.60 - g.moisture) / 0.60).clamp(0., 1.),
        ),
        (Building::Timber, 0.30 + 1.15 * g.woodland.clamp(0., 1.)),
    ];
    candidates
        .into_iter()
        .enumerate()
        .max_by(|(ia, (_, sa)), (ib, (_, sb))| {
            let a = sa + draw.between([*ia as f64, 41.], TIE_JITTER);
            let b = sb + draw.between([*ib as f64, 41.], TIE_JITTER);
            a.total_cmp(&b)
        })
        .map_or(Building::Timber, |(_, (b, _))| b)
}

/// Choose funerary rite using commensurable `[0..2]` scores grounded in practised crafts,
/// climate, and mobility (zero coin flips).
pub fn choose_rite(
    g: &PointGround,
    pattern: Pattern,
    practised: &dyn Fn(Craft) -> f64,
    draw: Chance,
) -> Rite {
    let salt = practised(Craft::Salt);
    let aurora = practised(Craft::Aurora);
    let fire = practised(Craft::Fire);
    let candidates = [
        (
            Rite::Salt,
            if salt >= 0.25 { 0.55 + 1.35 * salt } else { 0. },
        ),
        (
            Rite::Ice,
            if aurora >= 0.30 || g.winter_c < -12. {
                0.50 + 1.30 * aurora.max(0.3)
            } else {
                0.
            },
        ),
        (
            Rite::Pyre,
            if fire >= 0.25 {
                0.45 + 1.30 * fire
            } else {
                0.20 + 0.45 * g.woodland
            },
        ),
        (
            Rite::Exposure,
            if pattern == Pattern::Mobile && (g.winter_c < -5. || g.moisture < 0.35) {
                1.25
            } else {
                0.15
            },
        ),
        (
            Rite::Burial,
            if pattern == Pattern::Mobile {
                0.35
            } else {
                0.70 + 0.30 * g.soil_fertility
            },
        ),
    ];
    candidates
        .into_iter()
        .enumerate()
        .max_by(|(ia, (_, sa)), (ib, (_, sb))| {
            let a = sa + draw.between([*ia as f64, 51.], TIE_JITTER);
            let b = sb + draw.between([*ib as f64, 51.], TIE_JITTER);
            a.total_cmp(&b)
        })
        .map_or(Rite::Burial, |(_, (r, _))| r)
}

/// Compose a complete [`Ways`] profile from a land's average [`PointGround`], its
/// [`FolkKind`], and keyed [`Chance`].
pub fn compose_ways(g: &PointGround, folk: &FolkKind, draw: Chance) -> Ways {
    let livings = compute_livings(g, folk, draw);
    let fishing = livings[Living::Fishing as usize];
    let (pattern, urbanism) = compute_settling(&livings, g.slope, folk, draw);
    let crafts = compute_practices(g, folk, draw);
    let practised = |c: Craft| crafts.iter().find(|p| p.craft == c).map_or(0., |p| p.depth);
    let seafaring = (g.shore * 1.8).min(1.) * (0.35 + fishing);
    let governance = GovernanceFacts::choose(pattern, urbanism, seafaring, folk, draw);
    let building = choose_building(g, pattern, practised(Craft::Greenwood), folk, draw);
    let rite = choose_rite(g, pattern, &practised, draw);
    Ways {
        livings,
        pattern,
        urbanism,
        governance,
        kinship: compute_kinship(pattern, draw),
        building,
        rite,
        terraces: g.slope > 0.06 && livings[Living::Cultivation as usize] > 0.30,
        irrigation: g.moisture < 0.75 && livings[Living::Cultivation as usize] > 0.30,
        seafaring,
        crafts,
    }
}

fn compute_livings(g: &PointGround, folk: &FolkKind, draw: Chance) -> [f64; 5] {
    let mut raw = [0.; 5];
    for (k, facts) in LivingFacts::ALL.into_iter().enumerate() {
        let lean = folk.living[k] * (0.4 * draw.signed([k as f64, 11.])).exp();
        let sup = facts.support(g);
        raw[k] = (sup * facts.density_km2 * lean + 0.02 * lean).max(0.);
    }
    let total: f64 = raw.iter().sum::<f64>().max(1e-9);
    raw.map(|v| v / total)
}

fn compute_settling(
    livings: &[f64; 5],
    slope: f64,
    folk: &FolkKind,
    draw: Chance,
) -> (Pattern, f64) {
    let mobile_share =
        livings[Living::Herding as usize] + 0.75 * livings[Living::Foraging as usize];
    let pattern = if mobile_share > 0.55 || (mobile_share > 0.35 && folk.urbanism < 0.45) {
        Pattern::Mobile
    } else if livings[Living::Fishing as usize] > 0.28 || slope < 0.10 {
        Pattern::Nucleated
    } else {
        Pattern::Dispersed
    };
    let base = match pattern {
        Pattern::Mobile => 0.04,
        Pattern::Dispersed => 0.10,
        _ => 0.18,
    };
    let urbanism =
        (base * (0.5 + folk.urbanism) * (0.35 * draw.signed([2., 13.])).exp()).clamp(0.02, 0.48);
    let final_pattern = if urbanism > 0.24 && pattern == Pattern::Nucleated {
        Pattern::Urban
    } else {
        pattern
    };
    (final_pattern, urbanism)
}

fn compute_practices(g: &PointGround, folk: &FolkKind, draw: Chance) -> Vec<Practice> {
    let mut out = vec![];
    for (slot, &craft) in CRAFTS.iter().enumerate() {
        if craft == Craft::Hallowed {
            continue;
        }
        let presence = g.crafts[slot];
        if presence < 0.08 {
            continue;
        }
        let affinity = folk.crafts[slot];
        let odds = ((0.25 + 2.2 * presence) * affinity).min(0.95);
        if draw.unit([6., slot as f64]) < odds {
            out.push(Practice {
                craft,
                depth: (presence.sqrt() * 1.4 * affinity).clamp(0.10, 1.0),
            });
        }
    }
    out
}

fn compute_kinship(pattern: Pattern, draw: Chance) -> Kinship {
    match pattern {
        Pattern::Mobile => Kinship::Clan,
        Pattern::Dispersed => Kinship::Lineage,
        Pattern::Urban => {
            if draw.unit([7., 1.]) < 0.55 {
                Kinship::Guild
            } else {
                Kinship::Household
            }
        }
        Pattern::Nucleated => {
            if draw.unit([7., 2.]) < 0.65 {
                Kinship::Household
            } else {
                Kinship::Lineage
            }
        }
    }
}
