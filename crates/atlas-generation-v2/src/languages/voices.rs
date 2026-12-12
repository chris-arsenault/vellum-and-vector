//! The base voices a language family's speech starts from, and the homeland ground each
//! is drawn toward, so families tend to sound like their homeland.
//!
//! A base voice's id is the id of the atlas naming culture that speaks it; the host's
//! namer reads it as that culture.
use super::HomelandSeed;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Weighed};
use serde::{Deserialize, Serialize};

/// A base voice: the naming culture a family's speech starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BaseVoice {
    Marches,
    Costa,
    Fjords,
    Wadis,
    Isles,
}

/// Homeland ground a voice leans toward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Lean {
    Cold,
    Warm,
    Dry,
    /// Not dry.
    Watered,
    /// Warm and not dry.
    WarmAndWatered,
    /// Neither cold nor dry.
    Temperate,
    Coastal,
    CoastalOrHigh,
    River,
}
/// Homeland mean temperature below which it is cold, and above which warm, in °C.
const COLD_C: f64 = 7.;
const WARM_C: f64 = 18.;
/// Yearly rain below which a homeland is dry, in millimetres.
const DRY_MM: f64 = 450.;
/// How near the sea a coastal homeland lies, and how high a high one stands, in metres.
const COASTAL_M: f64 = 80_000.;
const HIGH_M: f64 = 600.;
impl Lean {
    fn holds(self, home: &HomelandSeed) -> bool {
        let ground = &home.homeground;
        let cold = ground.temperature_c < COLD_C;
        let warm = ground.temperature_c > WARM_C;
        let dry = ground.rainfall_mm < DRY_MM;
        let coastal = home.coast >= 0. && home.coast < COASTAL_M;
        match self {
            Self::Cold => cold,
            Self::Warm => warm,
            Self::Dry => dry,
            Self::Watered => !dry,
            Self::WarmAndWatered => warm && !dry,
            Self::Temperate => !cold && !dry,
            Self::Coastal => coastal,
            Self::CoastalOrHigh => coastal || ground.height_m > HIGH_M,
            Self::River => ground.river,
        }
    }
}

#[derive(Serialize)]
pub struct BaseVoiceFacts {
    #[serde(flatten)]
    pub entry: Entry<BaseVoice>,
    /// How strongly the voice is drawn anywhere.
    pub weight: f64,
    /// What each kind of homeland ground adds to its weight.
    pub leans: &'static [(Lean, f64)],
}
impl CatalogueItem for BaseVoiceFacts {
    type Key = BaseVoice;
    fn entry(&self) -> &Entry<BaseVoice> {
        &self.entry
    }
}
impl CatalogueKey for BaseVoice {
    type Item = BaseVoiceFacts;
    fn catalogue() -> &'static Catalogue<BaseVoiceFacts> {
        &BASE_VOICES
    }
}
impl Closed for BaseVoice {
    const KEYS: &'static [Self] = &[
        Self::Marches,
        Self::Costa,
        Self::Fjords,
        Self::Wadis,
        Self::Isles,
    ];
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// A homeland a voice is drawn for, and the voices its neighbours already speak.
pub(super) struct VoiceGround<'a> {
    pub home: &'a HomelandSeed,
    pub taken: &'a [BaseVoice],
}
/// The share of its weight a voice keeps where a neighbouring family already speaks it,
/// so adjacent families still diverge.
const NEIGHBOUR_SHARE: f64 = 0.05;
impl Weighed<VoiceGround<'_>> for BaseVoiceFacts {
    fn weight(&self, ground: &VoiceGround<'_>) -> f64 {
        let leaning: f64 = self
            .leans
            .iter()
            .filter(|(lean, _)| lean.holds(ground.home))
            .map(|(_, add)| add)
            .sum();
        let kept = if ground.taken.contains(&self.entry.key) {
            NEIGHBOUR_SHARE
        } else {
            1.
        };
        (self.weight + leaning) * kept
    }
}

const fn voice(
    key: BaseVoice,
    name: &'static str,
    weight: f64,
    leans: &'static [(Lean, f64)],
) -> BaseVoiceFacts {
    BaseVoiceFacts {
        entry: Entry::new(key, name),
        weight,
        leans,
    }
}
pub static BASE_VOICES: Catalogue<BaseVoiceFacts> = Catalogue {
    id: "base-voice",
    name: "Base voices",
    about: "The naming cultures a language family's speech starts from, each drawn toward \
            the homeland ground its speakers know.",
    items: &[
        voice(
            BaseVoice::Marches,
            "Marcher",
            0.8,
            &[(Lean::Temperate, 0.6), (Lean::River, 0.5)],
        ),
        voice(
            BaseVoice::Costa,
            "Costan",
            0.7,
            &[(Lean::WarmAndWatered, 0.8), (Lean::Coastal, 0.6)],
        ),
        voice(
            BaseVoice::Fjords,
            "Fjordic",
            0.6,
            &[(Lean::Cold, 1.1), (Lean::CoastalOrHigh, 0.5)],
        ),
        voice(
            BaseVoice::Wadis,
            "Wadic",
            0.5,
            &[(Lean::Dry, 1.3), (Lean::Warm, 0.6)],
        ),
        voice(
            BaseVoice::Isles,
            "Islander",
            0.6,
            &[(Lean::Coastal, 1.0), (Lean::Watered, 0.4)],
        ),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::Homeground;

    fn home(temperature_c: f64, rainfall_mm: f64, coast: f64) -> HomelandSeed {
        HomelandSeed {
            at: [0., 0.],
            homeground: Homeground {
                temperature_c,
                rainfall_mm,
                height_m: 100.,
                river: false,
            },
            coast,
        }
    }
    fn share(ground: &VoiceGround<'_>, voice: BaseVoice) -> f64 {
        BASE_VOICES
            .odds(ground)
            .iter()
            .find(|(v, _)| v.entry.key == voice)
            .map_or(0., |(_, s)| *s)
    }

    #[test]
    fn a_voice_leans_to_its_ground_and_away_from_its_neighbours() {
        assert_eq!(atlas_catalogue::check_closed::<BaseVoice>(), Ok(()));
        let cold_shore = home(2., 900., 10_000.);
        let hot_waste = home(26., 120., -1.);
        let open = |home| VoiceGround { home, taken: &[] };
        assert!(
            share(&open(&cold_shore), BaseVoice::Fjords)
                > 2. * share(&open(&hot_waste), BaseVoice::Fjords)
        );
        assert!(
            share(&open(&hot_waste), BaseVoice::Wadis)
                > 2. * share(&open(&cold_shore), BaseVoice::Wadis)
        );
        let beside_fjords = VoiceGround {
            home: &cold_shore,
            taken: &[BaseVoice::Fjords],
        };
        assert!(
            share(&beside_fjords, BaseVoice::Fjords)
                < 0.2 * share(&open(&cold_shore), BaseVoice::Fjords)
        );
    }
}
