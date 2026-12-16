//! Forms of individual offshore islands and their placement preferences.
use super::chain_form::ChainForm;
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Morphological habit of an offshore shelf island, volcanic island, coral reef island, or
/// outer shelf islet.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum IslandForm {
    ContinentalIsle,
    SoundForelandIsle,
    PeninsulaKeyChain,
    VolcanicIsle,
    CoralAtollIsle,
    OuterIslet,
}

/// Catalogue properties of one [`IslandForm`] in [`ISLAND_FORMS`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IslandFormFacts {
    #[serde(flatten)]
    pub entry: Entry<IslandForm>,
    pub stands_alone: bool,
    pub landmark: bool,
    pub oceanic_margin: bool,
    pub satellite_chain: Option<ChainForm>,
    pub elongation: f64,
    pub offshore_multiples: Span,
}

impl IslandForm {
    pub const ALL: [Self; 6] = [
        Self::ContinentalIsle,
        Self::SoundForelandIsle,
        Self::PeninsulaKeyChain,
        Self::VolcanicIsle,
        Self::CoralAtollIsle,
        Self::OuterIslet,
    ];
}

impl CatalogueKey for IslandForm {
    type Item = IslandFormFacts;
    fn catalogue() -> &'static Catalogue<IslandFormFacts> {
        &ISLAND_FORMS
    }
}
impl Closed for IslandForm {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for IslandFormFacts {
    type Key = IslandForm;
    fn entry(&self) -> &Entry<IslandForm> {
        &self.entry
    }
}

/// Physical coastal, thermal, and bathymetric readings weighed when drawing an [`IslandForm`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IslandSetting {
    /// Local coastal ruggedness in `[0, 1]` from shore forms and coastal noise.
    pub ruggedness: f64,
    /// Normalized offshore distance across the outer shelf in `[0, 1]`.
    pub offshore_share: f64,
    /// Volcanic hotspot or back-arc affinity in `[0, 1]`.
    pub volcanic_track: f64,
    /// Warm-water reef suitability in `[0, 1]` derived from sea-level air temperature.
    pub warmth: f64,
    /// Normalized island size share `area / (area + GREAT_ISLAND_KM2)` in `[0, 1]`.
    pub great: f64,
    /// Convexity of the adjacent mainland cape or peninsula tip in `[0, 1]`.
    #[serde(default)]
    pub cape_curvature: f64,
}

impl Inputs for IslandSetting {
    fn typical() -> Self {
        Self {
            ruggedness: 0.5,
            offshore_share: 0.55,
            volcanic_track: 0.15,
            warmth: 0.4,
            great: 0.45,
            cape_curvature: 0.25,
        }
    }
}

impl Weighed<IslandSetting> for IslandFormFacts {
    fn weight(&self, at: &IslandSetting) -> f64 {
        match self.entry.key {
            IslandForm::ContinentalIsle => {
                at.great
                    * (0.35 + 0.65 * at.offshore_share)
                    * (0.45 + 0.95 * at.ruggedness)
                    * (1. - 0.55 * at.volcanic_track)
            }
            IslandForm::SoundForelandIsle => {
                let near_sound = (1. - at.offshore_share * 1.15).clamp(0., 1.);
                at.great
                    * near_sound
                    * (0.55 + 0.65 * (1. - at.cape_curvature))
                    * (1. - 0.50 * at.volcanic_track)
            }
            IslandForm::PeninsulaKeyChain => {
                let cape = ((at.cape_curvature - 0.18) / 0.82).clamp(0., 1.);
                cape * (0.40 + 0.85 * at.great) * (0.45 + 0.85 * at.warmth + 0.35 * at.ruggedness)
            }
            IslandForm::VolcanicIsle => {
                (0.12 * at.offshore_share + 0.88 * at.volcanic_track) * (0.35 + 1.15 * at.great)
            }
            IslandForm::CoralAtollIsle => {
                let reef_warmth = ((at.warmth - 0.55) / 0.45).clamp(0., 1.);
                reef_warmth
                    * (0.35 + 0.65 * at.offshore_share)
                    * (0.30 + 0.85 * at.great)
                    * (1.1 - 0.5 * at.ruggedness)
            }
            IslandForm::OuterIslet => {
                (1. - at.great) * (0.40 + 0.85 * at.ruggedness + 0.35 * at.offshore_share)
            }
        }
    }
}

pub static ISLAND_FORMS: Catalogue<IslandFormFacts> = Catalogue {
    id: "islandForms",
    name: "Island forms",
    about: "Offshore continental shelf islands, sound-enclosing foreland islands, peninsula-tip \
        key chains, volcanic islands, warm-water coral islands, and outer shelf islets.",
    items: &[
        IslandFormFacts {
            entry: Entry::new(IslandForm::ContinentalIsle, "Continental shelf island").about(
                "A detached crustal block or drowned ridge summit standing out on the \
                 continental shelf beyond the mainland surf and skerry belt.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: false,
            satellite_chain: Some(ChainForm::DrownedArchipelago),
            elongation: 1.72,
            offshore_multiples: Span::new(2.4, 5.0),
        },
        IslandFormFacts {
            entry: Entry::new(
                IslandForm::SoundForelandIsle,
                "Sound-enclosing foreland island",
            )
            .about(
                "An elongated shore-parallel moraine or cordilleran island hugging close off a \
                 mainland bight to enclose a broad inland sound, with forked tail spits or \
                 inner gulf islets and outer barrier bars.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: false,
            satellite_chain: Some(ChainForm::BarrierChain),
            elongation: 4.85,
            offshore_multiples: Span::new(0.28, 0.82),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::PeninsulaKeyChain, "Peninsula-tip key chain").about(
                "A sweeping bowed arc of stepping-stone coral keys, moraine shoal islands, or \
                 plunging ridge peaks trailing seaward off a mainland cape or peninsula tip.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: false,
            satellite_chain: Some(ChainForm::BarrierChain),
            elongation: 3.60,
            offshore_multiples: Span::new(0.45, 1.45),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::VolcanicIsle, "Volcanic island").about(
                "A steep oceanic or back-arc volcanic island emerging from deep water, \
                 flanked by satellite vents along its trend.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: true,
            satellite_chain: Some(ChainForm::VolcanicArc),
            elongation: 1.25,
            offshore_multiples: Span::new(3.0, 6.0),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::CoralAtollIsle, "Coral reef island").about(
                "A low carbonate island or reef-rimmed cay in warm seas, surrounded by a \
                 ring of reef motus and passes.",
            ),
            stands_alone: true,
            landmark: true,
            oceanic_margin: true,
            satellite_chain: Some(ChainForm::AtollRing),
            elongation: 1.85,
            offshore_multiples: Span::new(2.8, 5.8),
        },
        IslandFormFacts {
            entry: Entry::new(IslandForm::OuterIslet, "Outer shelf islet").about(
                "A solitary offshore rocky islet, outer bank cay, or satellite island \
                 flanking a larger offshore island group.",
            ),
            stands_alone: true,
            landmark: false,
            oceanic_margin: false,
            satellite_chain: None,
            elongation: 1.52,
            offshore_multiples: Span::new(2.4, 5.0),
        },
    ],
};
