//! The base voices a language family's speech starts from, and the homeland ground each
//! is drawn toward, so families tend to sound like their homeland.
//!
//! A base voice's id is the id of the atlas naming culture that speaks it; the host's
//! namer reads it as that culture.
use super::HomelandSeed;
use atlas_catalogue::{
    Added, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A base voice: the naming culture a family's speech starts from.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum BaseVoice {
    Marches,
    Costa,
    Fjords,
    Wadis,
    Isles,
}

/// Homeland ground a voice leans toward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Lean {
    /// Colder than [`COLD_C`].
    Cold,
    /// Warmer than [`WARM_C`].
    Warm,
    /// Drier than [`DRY_MM`] of rain a year.
    Dry,
    /// Not dry.
    Watered,
    /// Warm and not dry.
    WarmAndWatered,
    /// Neither cold nor dry.
    Temperate,
    /// On land within [`COASTAL_M`] of the coast.
    Coastal,
    /// Coastal, or higher than [`HIGH_M`].
    CoastalOrHigh,
    /// On a river.
    River,
}
/// Homeland mean temperature below which it is cold, in °C.
const COLD_C: f64 = 7.;
/// Homeland mean temperature above which it is warm, in °C.
const WARM_C: f64 = 18.;
/// Yearly rain below which a homeland is dry, in millimetres.
const DRY_MM: f64 = 450.;
/// How near the coast a coastal homeland lies, in metres.
const COASTAL_M: f64 = 80_000.;
/// How high above the sea a high homeland stands, in metres.
const HIGH_M: f64 = 600.;
impl Lean {
    fn holds(self, ground: &VoiceGround) -> bool {
        let cold = ground.temperature_c < COLD_C;
        let warm = ground.temperature_c > WARM_C;
        let dry = ground.rainfall_mm < DRY_MM;
        let coastal = ground.coast_m >= 0. && ground.coast_m < COASTAL_M;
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

/// One [`BaseVoice`] of [`BASE_VOICES`], and what draws a homeland to it.
#[derive(Serialize, JsonSchema)]
pub struct BaseVoiceFacts {
    #[serde(flatten)]
    pub entry: Entry<BaseVoice>,
    /// What the voice weighs on any homeland.
    pub weight: f64,
    /// What each kind of homeland ground adds to its weight where the homeland is so.
    pub leans: &'static [Added<Lean>],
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
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VoiceGround {
    /// Mean temperature of the homeland, in °C.
    pub temperature_c: f64,
    /// Yearly rain on the homeland, in millimetres.
    pub rainfall_mm: f64,
    /// Height of the homeland above the sea, in metres.
    pub height_m: f64,
    /// Whether the homeland lies on a river.
    pub river: bool,
    /// Signed distance from the homeland to the coast, in metres: nought or more on land,
    /// below nought where the homeland has none (it is then not coastal).
    pub coast_m: f64,
    /// The voices neighbouring families already speak.
    pub taken: Vec<BaseVoice>,
}
impl VoiceGround {
    pub(super) fn new(home: &HomelandSeed, taken: Vec<BaseVoice>) -> Self {
        let ground = &home.homeground;
        Self {
            temperature_c: ground.temperature_c,
            rainfall_mm: ground.rainfall_mm,
            height_m: ground.height_m,
            river: ground.river,
            coast_m: home.coast,
            taken,
        }
    }
}
impl Inputs for VoiceGround {
    fn typical() -> Self {
        Self {
            temperature_c: 12.,
            rainfall_mm: 800.,
            height_m: 200.,
            river: true,
            coast_m: 150_000.,
            taken: Vec::new(),
        }
    }
}
/// The share of its weight a voice keeps where a neighbouring family already speaks it,
/// so adjacent families still diverge.
const NEIGHBOUR_SHARE: f64 = 0.05;
impl Weighed<VoiceGround> for BaseVoiceFacts {
    fn weight(&self, ground: &VoiceGround) -> f64 {
        let leaning: f64 = self
            .leans
            .iter()
            .filter(|lean| lean.key.holds(ground))
            .map(|lean| lean.add)
            .sum();
        let kept = if ground.taken.contains(&self.entry.key) {
            NEIGHBOUR_SHARE
        } else {
            1.
        };
        (self.weight + leaning) * kept
    }
}

pub static BASE_VOICES: Catalogue<BaseVoiceFacts> = Catalogue {
    id: "base-voice",
    name: "Base voices",
    about: "The naming cultures a language family's speech starts from, each drawn toward \
            the homeland ground its speakers know.",
    items: &[
        BaseVoiceFacts {
            entry: Entry::new(BaseVoice::Marches, "Marcher"),
            weight: 0.8,
            leans: &[
                Added::new(Lean::Temperate, 0.6),
                Added::new(Lean::River, 0.5),
            ],
        },
        BaseVoiceFacts {
            entry: Entry::new(BaseVoice::Costa, "Costan"),
            weight: 0.7,
            leans: &[
                Added::new(Lean::WarmAndWatered, 0.8),
                Added::new(Lean::Coastal, 0.6),
            ],
        },
        BaseVoiceFacts {
            entry: Entry::new(BaseVoice::Fjords, "Fjordic"),
            weight: 0.6,
            leans: &[
                Added::new(Lean::Cold, 1.1),
                Added::new(Lean::CoastalOrHigh, 0.5),
            ],
        },
        BaseVoiceFacts {
            entry: Entry::new(BaseVoice::Wadis, "Wadic"),
            weight: 0.5,
            leans: &[Added::new(Lean::Dry, 1.3), Added::new(Lean::Warm, 0.6)],
        },
        BaseVoiceFacts {
            entry: Entry::new(BaseVoice::Isles, "Islander"),
            weight: 0.6,
            leans: &[
                Added::new(Lean::Coastal, 1.0),
                Added::new(Lean::Watered, 0.4),
            ],
        },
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
    fn share(ground: &VoiceGround, voice: BaseVoice) -> f64 {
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
        let open = |home: &HomelandSeed| VoiceGround::new(home, Vec::new());
        assert!(
            share(&open(&cold_shore), BaseVoice::Fjords)
                > 2. * share(&open(&hot_waste), BaseVoice::Fjords)
        );
        assert!(
            share(&open(&hot_waste), BaseVoice::Wadis)
                > 2. * share(&open(&cold_shore), BaseVoice::Wadis)
        );
        let beside_fjords = VoiceGround::new(&cold_shore, vec![BaseVoice::Fjords]);
        assert!(
            share(&beside_fjords, BaseVoice::Fjords)
                < 0.2 * share(&open(&cold_shore), BaseVoice::Fjords)
        );
    }
}
