//! The world's past as its ground records it. No history is run: a few past episodes are
//! drawn once, each with how much colder its summers were, how much wetter, and where the
//! sea stood, and every process reads the same episodes to leave the evidence they would
//! have left. One past for every process, so a sea lowered for the coasts is lowered for
//! the rivers too.
use crate::chance::Chance;
use serde::{Deserialize, Serialize};

/// What kind of time a past episode was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EpisodeKind {
    /// The last great cold: ice reached far toward the equator and the sea fell.
    GlacialMaximum,
    /// A wet time after it, when lakes filled in what are now dry basins.
    Pluvial,
    /// An older warm time when the sea stood above today's shore.
    HighStand,
}
/// One past episode.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub kind: EpisodeKind,
    /// Years before the present.
    pub age_years: f64,
    /// Degrees colder its summers were; below nought, warmer.
    pub summer_cooling_c: f64,
    /// Its rain as a share of today's.
    pub rain: f64,
    /// Metres the sea stood above today's level; below nought, beneath it.
    pub sea_level_m: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PastControls {
    /// How severe the last great cold was, from nought (none) to one.
    pub glaciation: f64,
    /// How wet the pluvial was, from nought (no wetter than today) to one.
    pub pluvial: f64,
    /// How high the old warm sea stood, from nought (today's level) to one.
    pub high_stand: f64,
}
impl Default for PastControls {
    fn default() -> Self {
        Self {
            glaciation: 0.35,
            pluvial: 0.5,
            high_stand: 0.5,
        }
    }
}
/// Degrees of summer cooling at full glaciation: how far past today's warmest ice-holding
/// ground the great cold's ice reached.
const GLACIAL_COOLING_C: f64 = 60.;
/// Metres the sea fell at full glaciation, at most.
const GLACIAL_FALL_M: f64 = 380.;
/// The most rain the pluvial brought, as a share of today's, at full pluvial.
const PLUVIAL_RAIN: f64 = 1.8;
/// Metres the old warm sea stood above today's at full high stand.
const HIGH_STAND_M: f64 = 16.;

impl PastControls {
    /// Degrees colder the last great cold's summers were. It is the authored severity
    /// alone, so processes that run before the past is drawn read the same cold.
    pub fn glacial_cooling_c(&self) -> f64 {
        GLACIAL_COOLING_C * self.glaciation
    }
}

/// The cold of the world's last great cold at sea level: what shaped its coasts before
/// its climate and ice are drawn. Ice reads the same cooling for its relict glaciation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GreatCold {
    pub past: PastControls,
    pub thermal: crate::climate::ThermalControls,
}
impl GreatCold {
    /// Mean sea-level air of the great cold at a latitude in degrees.
    pub fn air_c(&self, latitude: f64) -> f64 {
        crate::climate::thermal::sea_level_air(latitude, &self.thermal)
            - self.past.glacial_cooling_c()
    }
}

/// The past episodes of a world, oldest first.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorldPast {
    pub episodes: Vec<Episode>,
}
impl WorldPast {
    /// Draw a world's past from its seed; a refined region keeps its parent's.
    pub fn draw(seed: u64, c: &PastControls, parent: Option<&Self>) -> Result<Self, String> {
        if [c.glaciation, c.pluvial, c.high_stand]
            .iter()
            .any(|v| !(0. ..=1.).contains(v))
        {
            return Err("Past controls must lie between nought and one".into());
        }
        if let Some(parent) = parent {
            return Ok(parent.clone());
        }
        let draw = Chance::for_seed(seed, "world past");
        let between = |n: f64, range: [f64; 2]| draw.between([n, 0.], range);
        Ok(Self {
            episodes: vec![
                Episode {
                    kind: EpisodeKind::HighStand,
                    age_years: between(1., [115_000., 130_000.]),
                    summer_cooling_c: -between(2., [0.5, 2.]) * c.high_stand,
                    rain: 1.,
                    sea_level_m: HIGH_STAND_M * c.high_stand * between(3., [0.5, 1.]),
                },
                Episode {
                    kind: EpisodeKind::GlacialMaximum,
                    age_years: between(4., [18_000., 26_000.]),
                    summer_cooling_c: c.glacial_cooling_c(),
                    rain: 1. - 0.5 * c.glaciation,
                    sea_level_m: -GLACIAL_FALL_M * c.glaciation * between(5., [0.85, 1.15]),
                },
                Episode {
                    kind: EpisodeKind::Pluvial,
                    age_years: between(6., [8_000., 13_000.]),
                    summer_cooling_c: 2. * c.pluvial,
                    rain: 1. + (PLUVIAL_RAIN - 1.) * c.pluvial,
                    sea_level_m: -between(7., [10., 40.]) * c.glaciation,
                },
            ],
        })
    }
    /// The episode of `kind`, if the world had one.
    pub fn episode(&self, kind: EpisodeKind) -> Option<&Episode> {
        self.episodes.iter().find(|e| e.kind == kind)
    }
    /// Degrees colder the last great cold's summers were.
    pub fn glacial_cooling_c(&self) -> f64 {
        self.episode(EpisodeKind::GlacialMaximum)
            .map_or(0., |e| e.summer_cooling_c)
    }
    /// The past default controls draw from seed nought.
    pub fn typical() -> Self {
        Self::draw(0, &PastControls::default(), None).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The great cold lowers the sea and cools the summers; the old warm time raises the
    /// sea; a severer cold lowers it further; a region keeps its world's past.
    #[test]
    fn the_past_lowers_the_sea_in_the_cold_and_regions_keep_their_worlds() {
        let past = WorldPast::draw(7, &PastControls::default(), None).unwrap();
        let cold = past.episode(EpisodeKind::GlacialMaximum).unwrap();
        let warm = past.episode(EpisodeKind::HighStand).unwrap();
        assert!(cold.sea_level_m < -60. && cold.summer_cooling_c > 10.);
        assert!(warm.sea_level_m > 0. && warm.age_years > cold.age_years);
        let severe = WorldPast::draw(
            7,
            &PastControls {
                glaciation: 0.8,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(
            severe
                .episode(EpisodeKind::GlacialMaximum)
                .unwrap()
                .sea_level_m
                < cold.sea_level_m
        );
        let region = WorldPast::draw(99, &PastControls::default(), Some(&past)).unwrap();
        assert_eq!(region.episodes, past.episodes);
        assert!(WorldPast::draw(
            7,
            &PastControls {
                pluvial: 2.,
                ..Default::default()
            },
            None
        )
        .is_err());
    }
}
