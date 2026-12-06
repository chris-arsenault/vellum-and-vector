//! Unified, extensible [`FolkKind`] catalogue shared by `world-chronicle` and `cultures`.
//!
//! All generation algorithms read [`FolkKind`] fields directly (physical tolerances,
//! living/craft leanings, openness, urbanism, pace) with zero `match ancestry` switches,
//! so familiar folklore rows and niche-synthesized emergent folks run through the exact
//! same code path.
use super::PointGround;
use crate::{
    chance::Chance,
    civilization::{
        ancestries::Ancestry,
        chronicle::{CandidateLocus, LocusKind},
        country::{craft_slot, CRAFTS},
        peoples::Governance,
    },
    crafts::Craft,
    ecology::{Habitat, NaturalRegion, Relief, Warmth},
};
use serde::{Deserialize, Serialize};

/// Fitness floor below which an unseated peopled niche synthesizes an emergent folk even
/// when `familiar` is high.
pub const EMERGENT_NICHE_FIT: f64 = 0.55;

/// Physical living medium of a folk kind (extensible to aquatic or subterranean rows
/// without changing generation algorithms).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Medium {
    Land,
    Subterranean,
    Coastal,
}

/// Whether a [`FolkKind`] came from the standard folklore catalogue or emerged natively
/// from a world's geographic/magical niche.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FolkOrigin {
    Catalog {
        ancestry: Ancestry,
    },
    Emergent {
        niche: String,
        dominant_craft: Option<Craft>,
    },
}

/// Declarative physical tolerances and cultural priors for one folk kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolkKind {
    pub origin: FolkOrigin,
    pub label: String,
    pub medium: Medium,
    pub presence: f64,
    /// Preferred mean annual temperature range (°C).
    pub warmth_c: [f64; 2],
    /// Preferred moisture index range (`0..=1.5`).
    pub moisture: [f64; 2],
    /// Preferred elevation band (m).
    pub height_m: [f64; 2],
    pub tolerates_polar: bool,
    pub tolerates_arid: bool,
    pub tolerates_alpine: bool,
    /// `-1.0` = open steppe/barrens, `0.0` = neutral, `+1.0` = deep canopy woodland.
    pub woodland_bias: f64,
    /// Relative leanings for `[Cultivation, Herding, Fishing, Foraging, Fungal]`.
    pub living: [f64; 5],
    /// Relative leanings for `CRAFTS` (`[Fire, Aurora, Pressure, Salt, Greenwood, Veil, Hallowed]`).
    pub crafts: [f64; 7],
    pub urbanism: f64,
    pub pace: f64,
    /// Openness to mixing and outside trade (`0` = isolationist, `1` = cosmopolitan).
    pub openness: f64,
    pub default_governance: Governance,
}

impl FolkKind {
    /// The seven standard folklore catalogue rows.
    pub fn catalog() -> Vec<Self> {
        Ancestry::ALL.into_iter().map(Self::of_ancestry).collect()
    }

    pub fn of_ancestry(ancestry: Ancestry) -> Self {
        let l = ancestry.leaning();
        match ancestry {
            Ancestry::Human => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Human".into(),
                medium: Medium::Land,
                presence: l.presence,
                warmth_c: [4., 26.],
                moisture: [0.30, 1.20],
                height_m: [0., 900.],
                tolerates_polar: false,
                tolerates_arid: false,
                tolerates_alpine: false,
                woodland_bias: 0.0,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.58,
                pace: l.pace,
                openness: 0.65,
                default_governance: Governance::Kingship,
            },
            Ancestry::Dwarf => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Dwarf".into(),
                medium: Medium::Subterranean,
                presence: l.presence,
                warmth_c: [-4., 18.],
                moisture: [0.20, 1.00],
                height_m: [600., 3_200.],
                tolerates_polar: false,
                tolerates_arid: false,
                tolerates_alpine: true,
                woodland_bias: -0.2,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.80,
                pace: l.pace,
                openness: 0.15,
                default_governance: Governance::Kingship,
            },
            Ancestry::Elf => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Elf".into(),
                medium: Medium::Land,
                presence: l.presence,
                warmth_c: [2., 20.],
                moisture: [0.55, 1.40],
                height_m: [0., 1_200.],
                tolerates_polar: false,
                tolerates_arid: false,
                tolerates_alpine: false,
                woodland_bias: 0.90,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.32,
                pace: l.pace,
                openness: 0.20,
                default_governance: Governance::Council,
            },
            Ancestry::Halfling => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Halfling".into(),
                medium: Medium::Land,
                presence: l.presence,
                warmth_c: [8., 22.],
                moisture: [0.45, 1.15],
                height_m: [0., 600.],
                tolerates_polar: false,
                tolerates_arid: false,
                tolerates_alpine: false,
                woodland_bias: 0.15,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.28,
                pace: l.pace,
                openness: 0.70,
                default_governance: Governance::Council,
            },
            Ancestry::Orc => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Orc".into(),
                medium: Medium::Land,
                presence: l.presence,
                warmth_c: [-2., 28.],
                moisture: [0.10, 0.70],
                height_m: [150., 2_200.],
                tolerates_polar: false,
                tolerates_arid: true,
                tolerates_alpine: false,
                woodland_bias: -0.65,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.34,
                pace: l.pace,
                openness: 0.30,
                default_governance: Governance::Khanate,
            },
            Ancestry::Gnome => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Gnome".into(),
                medium: Medium::Land,
                presence: l.presence,
                warmth_c: [-4., 18.],
                moisture: [0.30, 1.10],
                height_m: [300., 2_400.],
                tolerates_polar: false,
                tolerates_arid: false,
                tolerates_alpine: true,
                woodland_bias: 0.35,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.55,
                pace: l.pace,
                openness: 0.55,
                default_governance: Governance::Merchants,
            },
            Ancestry::Goblin => Self {
                origin: FolkOrigin::Catalog { ancestry },
                label: "Goblin".into(),
                medium: Medium::Subterranean,
                presence: l.presence,
                warmth_c: [0., 28.],
                moisture: [0.15, 1.35],
                height_m: [0., 2_000.],
                tolerates_polar: false,
                tolerates_arid: true,
                tolerates_alpine: false,
                woodland_bias: -0.15,
                living: l.living,
                crafts: l.crafts,
                urbanism: 0.42,
                pace: l.pace,
                openness: 0.25,
                default_governance: Governance::Clans,
            },
        }
    }

    /// Underlying catalogue ancestry if this folk is a standard row, else `Ancestry::Human`
    /// fallback for legacy consumers that still store an `Ancestry` enum.
    pub fn legacy_ancestry(&self) -> Ancestry {
        match self.origin {
            FolkOrigin::Catalog { ancestry } => ancestry,
            FolkOrigin::Emergent { .. } => Ancestry::Human,
        }
    }

    /// Whether `self` can inhabit `g` at all, and how strongly (`0.0` bars entry in
    /// `forming::form_by_seed`, `> 0.` scales front pace).
    pub fn ground_favour(&self, g: &PointGround) -> f64 {
        if g.hard_unpeopled {
            return 0.;
        }
        if (g.relief == Relief::Ice || g.warmth == Warmth::Polar) && !self.tolerates_polar {
            return 0.;
        }
        if g.height_m > 3_400. && !self.tolerates_alpine {
            return 0.;
        }
        if g.moisture < 0.08
            && g.river_access < 0.1
            && g.crafts[craft_slot(Craft::Salt)] < 0.2
            && !self.tolerates_arid
        {
            return 0.;
        }
        let w = band_fit(g.mean_c, self.warmth_c, 12.);
        let m = band_fit(g.moisture, self.moisture, 0.5);
        let h = band_fit(g.height_m, self.height_m, 1_200.);
        let wood =
            (1. - ((g.woodland * 2. - 1.) - self.woodland_bias).abs() * 0.4).clamp(0.35, 1.25);
        let craft_boost = 1. + best_craft_fit(self, &g.crafts) * 0.65;
        let coast_boost = if self.medium == Medium::Coastal {
            1. + 0.45 * g.shore
        } else {
            1.
        };
        (0.15 + 0.85 * (w * m * h).cbrt() * wood * craft_boost * coast_boost) * self.pace
    }

    /// Region-level homeland suitability reading only `FolkKind` fields (zero ancestry switch).
    pub fn region_affinity(&self, r: &NaturalRegion) -> f64 {
        let g = PointGround::from_region(r);
        if (g.relief == Relief::Ice || g.warmth == Warmth::Polar) && !self.tolerates_polar {
            return 0.;
        }
        self.ground_favour(&g)
    }

    /// Locus-level homeland seat attraction reading only `FolkKind` fields.
    pub fn locus_affinity(&self, locus: &CandidateLocus, region: Option<&NaturalRegion>) -> f64 {
        let base = region.map_or(0.5, |r| self.region_affinity(r));
        if base <= 0. {
            return 0.;
        }
        let mut bonus = 0.2;
        for &c in &locus.crafts {
            let w = self.crafts[craft_slot(c)];
            if w > 1.0 {
                bonus += (w - 0.7) * 0.85;
            }
        }
        if locus.tags.contains(&LocusKind::MineralProvince) && self.tolerates_alpine {
            bonus += 1.2;
        }
        if locus.tags.iter().any(|t| t.coastal()) && self.living[2] >= 0.8 {
            bonus += 0.7 * self.living[2];
        }
        if locus.tags.contains(&LocusKind::OasisSpring) && self.tolerates_arid {
            bonus += 1.0;
        }
        if locus.tags.contains(&LocusKind::GreenwoodHeart) && self.woodland_bias > 0.3 {
            bonus += 1.1;
        }
        if locus.tags.contains(&LocusKind::VeilDoor) && self.crafts[craft_slot(Craft::Veil)] > 1.1 {
            bonus += 0.9;
        }
        base * (0.4 + bonus) * (0.7 + 0.3 * locus.quality)
    }

    /// Synthesize an emergent [`FolkKind`] natively adapted to `g`'s physical/magical niche.
    pub fn synthesize_emergent(g: &PointGround, draw: Chance, tag: f64) -> Self {
        let dom_craft = CRAFTS
            .into_iter()
            .filter(|&c| c != Craft::Hallowed)
            .map(|c| (c, g.crafts[craft_slot(c)]))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|&(_, s)| s >= 0.15)
            .map(|(c, _)| c);
        let (niche, medium) = describe_niche(g, dom_craft);
        let mut crafts = [0.8; 7];
        if let Some(c) = dom_craft {
            crafts[craft_slot(c)] = 2.2;
        }
        let living = niche_living(g, dom_craft);
        let openness = draw.between([tag, 61.], [0.18, 0.75]);
        let urbanism = draw.between([tag, 62.], [0.25, 0.72]);
        let pace = draw.between([tag, 63.], [0.70, 1.25]);
        let default_governance = match (urbanism > 0.55, g.shore > 0.4, living[1] > 1.3) {
            (_, _, true) => Governance::Khanate,
            (true, true, _) => Governance::Merchants,
            (true, false, _) => Governance::Kingship,
            (false, _, false) => Governance::Council,
        };
        Self {
            origin: FolkOrigin::Emergent {
                niche: niche.clone(),
                dominant_craft: dom_craft,
            },
            label: niche,
            medium,
            presence: 0.5,
            warmth_c: [g.mean_c - 8., g.mean_c + 8.],
            moisture: [(g.moisture - 0.30).max(0.), g.moisture + 0.35],
            height_m: [(g.height_m - 600.).max(0.), g.height_m + 900.],
            tolerates_polar: g.warmth == Warmth::Polar
                || g.relief == Relief::Ice
                || dom_craft == Some(Craft::Aurora),
            tolerates_arid: g.moisture < 0.25 || dom_craft == Some(Craft::Salt),
            tolerates_alpine: g.height_m > 1_400. || g.relief == Relief::Mountain,
            woodland_bias: (g.woodland * 2. - 1.).clamp(-0.9, 0.9),
            living,
            crafts,
            urbanism,
            pace,
            openness,
            default_governance,
        }
    }
}

fn band_fit(v: f64, band: [f64; 2], falloff: f64) -> f64 {
    if v >= band[0] && v <= band[1] {
        1.0
    } else {
        let gap = if v < band[0] {
            band[0] - v
        } else {
            v - band[1]
        };
        (-gap / falloff.max(1e-6)).exp().max(0.05)
    }
}

fn best_craft_fit(folk: &FolkKind, present: &[f64; 7]) -> f64 {
    present
        .iter()
        .zip(folk.crafts.iter())
        .map(|(&p, &a)| p * (a - 0.8).max(0.))
        .fold(0.0_f64, f64::max)
}

fn describe_niche(g: &PointGround, craft: Option<Craft>) -> (String, Medium) {
    if let Some(c) = craft {
        return match c {
            Craft::Salt => (
                "Salt-basin folk adapted to arid brine flats".into(),
                Medium::Land,
            ),
            Craft::Aurora => (
                "Aurora-rim folk adapted to charged ice margins".into(),
                Medium::Land,
            ),
            Craft::Pressure => (
                "Tide-crag folk adapted to crushed coasts".into(),
                Medium::Coastal,
            ),
            Craft::Fire => (
                "Ash-vein folk adapted to volcanic highlands".into(),
                Medium::Subterranean,
            ),
            Craft::Greenwood => (
                "Canopy folk adapted to living deepwoods".into(),
                Medium::Land,
            ),
            Craft::Veil => (
                "Threshold folk adapted to Veil-touched borders".into(),
                Medium::Land,
            ),
            Craft::Hallowed => ("Sanctuary folk".into(), Medium::Land),
        };
    }
    if matches!(
        g.habitat,
        Some(Habitat::FungalForest | Habitat::FungalMire | Habitat::Bog | Habitat::Fen)
    ) {
        return (
            "Mire-dwelling folk adapted to fungal wetlands".into(),
            Medium::Subterranean,
        );
    }
    if g.shore > 0.45 {
        return (
            "Archipelago folk adapted to coastal waters".into(),
            Medium::Coastal,
        );
    }
    if g.relief == Relief::Mountain {
        return (
            "High-crag folk adapted to alpine ranges".into(),
            Medium::Subterranean,
        );
    }
    if g.moisture < 0.25 {
        return ("Dryland folk adapted to arid steppes".into(), Medium::Land);
    }
    (
        "Borderland folk adapted to local wilds".into(),
        Medium::Land,
    )
}

fn niche_living(g: &PointGround, craft: Option<Craft>) -> [f64; 5] {
    let cult = if g.moisture >= 0.35 && g.mean_c >= 6. {
        1.2
    } else {
        0.5
    };
    let herd = if g.woodland < 0.35 { 1.4 } else { 0.6 };
    let fish = if g.shore > 0.35 || g.river_access > 0.4 {
        1.5
    } else {
        0.6
    };
    let fora = if g.woodland > 0.45 || craft == Some(Craft::Greenwood) {
        1.5
    } else {
        0.8
    };
    let fung = if matches!(
        g.habitat,
        Some(Habitat::FungalForest | Habitat::FungalMire | Habitat::Bog | Habitat::Fen)
    ) || matches!(craft, Some(Craft::Salt | Craft::Fire))
    {
        1.6
    } else {
        0.6
    };
    [cult, herd, fish, fora, fung]
}
