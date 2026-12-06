//! Declarative catalogue of faith devotions and tenets.
//!
//! Each row declares what upstream craft or terrain gives rise to a devotion and how its
//! faiths behave (spreading propensity, vow tendency, exclusiveness vs. syncretism, and
//! funerary rite affinity). No flat coin flips live outside this table.
use super::PointGround;
use crate::{
    chance::Chance,
    civilization::{
        country::{craft_slot, CRAFTS},
        peoples::{Devotion, Rite},
    },
    crafts::Craft,
};

/// Declarative facts for one [`Devotion`] row.
#[derive(Clone, Copy, Debug)]
pub struct DevotionFacts {
    pub devotion: Devotion,
    /// Craft whose landscape gives rise to this devotion, if any.
    pub source_craft: Option<Craft>,
    /// Propensity for a faith of this devotion to spread across cultural borders (0..=1).
    pub spreading_propensity: f64,
    /// Propensity for its faithful to keep the vow that raises hallowed wards (0..=1).
    /// `Devotion::Walk` is always 1.0 (invariant consumed by `magic-hallowed`).
    pub vow_propensity: f64,
    /// Exclusiveness (0 = highly syncretic, 1 = exclusive): governs whether an overlapping
    /// spreading faith blends into a syncretic faith or displaces local ancestral worship.
    pub exclusiveness: f64,
    /// Funerary rite naturally aligned with this devotion.
    pub rite_affinity: Rite,
}

impl DevotionFacts {
    pub const ALL: [Self; 10] = [
        Self {
            devotion: Devotion::Hearth,
            source_craft: Some(Craft::Fire),
            spreading_propensity: 0.65,
            vow_propensity: 0.45,
            exclusiveness: 0.65,
            rite_affinity: Rite::Pyre,
        },
        Self {
            devotion: Devotion::Memory,
            source_craft: Some(Craft::Aurora),
            spreading_propensity: 0.55,
            vow_propensity: 0.35,
            exclusiveness: 0.50,
            rite_affinity: Rite::Ice,
        },
        Self {
            devotion: Devotion::Deep,
            source_craft: Some(Craft::Pressure),
            spreading_propensity: 0.45,
            vow_propensity: 0.25,
            exclusiveness: 0.45,
            rite_affinity: Rite::Burial,
        },
        Self {
            devotion: Devotion::Witness,
            source_craft: Some(Craft::Salt),
            spreading_propensity: 0.60,
            vow_propensity: 0.50,
            exclusiveness: 0.70,
            rite_affinity: Rite::Salt,
        },
        Self {
            devotion: Devotion::Grove,
            source_craft: Some(Craft::Greenwood),
            spreading_propensity: 0.40,
            vow_propensity: 0.30,
            exclusiveness: 0.35,
            rite_affinity: Rite::Burial,
        },
        Self {
            devotion: Devotion::Threshold,
            source_craft: Some(Craft::Veil),
            spreading_propensity: 0.70,
            vow_propensity: 0.30,
            exclusiveness: 0.40,
            rite_affinity: Rite::Exposure,
        },
        Self {
            devotion: Devotion::Walk,
            source_craft: Some(Craft::Hallowed),
            spreading_propensity: 0.85,
            vow_propensity: 1.0,
            exclusiveness: 0.80,
            rite_affinity: Rite::Burial,
        },
        Self {
            devotion: Devotion::Ancestors,
            source_craft: None,
            spreading_propensity: 0.25,
            vow_propensity: 0.15,
            exclusiveness: 0.30,
            rite_affinity: Rite::Burial,
        },
        Self {
            devotion: Devotion::Sky,
            source_craft: None,
            spreading_propensity: 0.75,
            vow_propensity: 0.40,
            exclusiveness: 0.65,
            rite_affinity: Rite::Exposure,
        },
        Self {
            devotion: Devotion::Land,
            source_craft: None,
            spreading_propensity: 0.35,
            vow_propensity: 0.20,
            exclusiveness: 0.25,
            rite_affinity: Rite::Burial,
        },
    ];

    pub fn of(devotion: Devotion) -> Self {
        Self::ALL
            .into_iter()
            .find(|f| f.devotion == devotion)
            .unwrap_or(Self::ALL[7])
    }

    pub fn for_craft(craft: Craft) -> Self {
        Self::of(Devotion::of(craft))
    }

    /// Choose the devotion grounded in `ground` (strongest local craft above threshold,
    /// otherwise terrain/climate-weighted non-craft devotion with keyed `Chance`).
    pub fn choose_for_ground(ground: &PointGround, draw: Chance, key: f64) -> Self {
        let best_craft = CRAFTS
            .into_iter()
            .filter(|&c| c != Craft::Hallowed)
            .map(|c| (c, ground.crafts[craft_slot(c)]))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((craft, strength)) = best_craft.filter(|&(_, s)| s >= 0.20) {
            let _ = strength;
            return Self::for_craft(craft);
        }
        let open_sky = (1. - ground.woodland) * (ground.height_m / 1_200.).clamp(0.2, 1.);
        let fertile_land = (ground.moisture * 0.7 + ground.floodplain * 2.).clamp(0.2, 1.2);
        let weights = [
            (Devotion::Ancestors, 0.55 + ground.woodland * 0.35),
            (Devotion::Sky, 0.35 + open_sky * 0.65),
            (Devotion::Land, 0.40 + fertile_land * 0.55),
        ];
        let total: f64 = weights.iter().map(|(_, w)| *w).sum();
        let mut pick = draw.unit([key, 17.]) * total;
        for (dev, w) in weights {
            pick -= w;
            if pick <= 0. {
                return Self::of(dev);
            }
        }
        Self::of(Devotion::Ancestors)
    }

    /// Whether a faith of this devotion keeps the vow that raises hallowed wards.
    /// `Devotion::Walk` is always vowed (`vow_propensity == 1.0`).
    pub fn draws_vow(self, draw: Chance, key: f64) -> bool {
        self.vow_propensity >= 1.0 || draw.unit([key, 23.]) < self.vow_propensity
    }
}
