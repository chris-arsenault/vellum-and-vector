//! The atlas's NameForge profiles: Markov, compound and qualified geographic names.
//! Ported from packages/name-forge and the atlas-owned namingCultures configuration.
//! The atlas has no phonotactic domains; this crate implements its configured grammar forms.
mod markov;
pub mod random;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use markov::Model;
use random::Random;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    sync::{LazyLock, OnceLock},
};

/// The naming vocabulary for a street or building added by a creator.
pub fn work_name(culture: Option<&str>, work: &str, seed: &str) -> io::Result<String> {
    let chosen = culture
        .and_then(Culture::from_id)
        .unwrap_or_else(|| Culture::KEYS[Random::new(seed).index(Culture::KEYS.len())]);
    Names::atlas().generate(
        chosen,
        Request {
            seed,
            kind: "societyWork",
            subkind: Some(work),
            term: work,
        },
    )
}

/// A naming culture: a speech whose place names the atlas samples.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum Culture {
    Marches,
    Costa,
    Fjords,
    Wadis,
    Isles,
}
/// A naming culture's corpus: the names its models learn from, and the roots, endings and
/// qualifiers its compounds are made of.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct CultureFacts {
    #[serde(flatten)]
    pub entry: Entry<Culture>,
    /// Whether a root and an ending are written as two words.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spaced: bool,
    #[serde(deserialize_with = "atlas_catalogue::text")]
    pub samples: &'static str,
    #[serde(deserialize_with = "atlas_catalogue::text")]
    pub roots: &'static str,
    #[serde(deserialize_with = "atlas_catalogue::text")]
    pub endings: &'static str,
    #[serde(deserialize_with = "atlas_catalogue::text")]
    pub qualifiers: &'static str,
}
impl CatalogueItem for CultureFacts {
    type Key = Culture;
    fn entry(&self) -> &Entry<Culture> {
        &self.entry
    }
}
impl CatalogueKey for Culture {
    type Item = CultureFacts;
    fn catalogue() -> &'static Catalogue<CultureFacts> {
        &CULTURES
    }
}
impl Closed for Culture {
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
/// The atlas's naming cultures, read from the embedded vocabulary.
pub static CULTURES: LazyLock<Catalogue<CultureFacts>> = LazyLock::new(|| Catalogue {
    id: "name-culture",
    name: "Naming cultures",
    about: "The speeches whose place names the atlas samples to name what it makes.",
    items: &LazyLock::force(&VOCABULARY).cultures,
});
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound(deserialize = "'de: 'static"))]
struct Vocabulary {
    cultures: Vec<CultureFacts>,
    /// The words a kind of work is named with, `|`-separated, keyed by the work. Each
    /// row is naming vocabulary for a kind another catalogue owns, not a kind of its own.
    work_terms: BTreeMap<String, String>,
}
static VOCABULARY: LazyLock<Vocabulary> = LazyLock::new(|| {
    serde_json::from_str(include_str!("vocabulary.json")).expect("Embedded atlas vocabulary")
});
/// A culture's corpus made ready to name with: its words and its trained models.
struct Speech {
    culture: &'static CultureFacts,
    roots: Vec<&'static str>,
    endings: Vec<&'static str>,
    qualifiers: Vec<&'static str>,
    markov2: Model,
    markov3: Model,
}
pub struct Names {
    /// Each culture's speech, in the culture's order.
    speech: Vec<Speech>,
    work_terms: BTreeMap<&'static str, Vec<&'static str>>,
}
fn words(value: &'static str) -> Vec<&'static str> {
    value.split_whitespace().collect()
}
fn choose<'a>(random: &mut Random, words: &[&'a str]) -> &'a str {
    words[random.index(words.len())]
}
fn title_words(value: &str) -> String {
    value
        .split_whitespace()
        .map(|word| {
            let word = word.to_lowercase();
            let mut characters = word.chars();
            characters
                .next()
                .map(|first| first.to_uppercase().chain(characters).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
/// The space between a root and an ending, where either culture writes them apart.
fn separator(a: &CultureFacts, b: &CultureFacts) -> &'static str {
    if a.spaced || b.spaced {
        " "
    } else {
        ""
    }
}
impl Speech {
    fn of(culture: &'static CultureFacts) -> io::Result<Self> {
        Ok(Self {
            culture,
            roots: words(culture.roots),
            endings: words(culture.endings),
            qualifiers: words(culture.qualifiers),
            markov2: Model::train(culture.samples, 2)?,
            markov3: Model::train(culture.samples, 3)?,
        })
    }
    fn form(&self, random: &mut Random) -> io::Result<String> {
        match random.weighted(&[45.0, 30.0, 15.0, 10.0]).unwrap() {
            0 => self.markov3.generate(random, 5, 14),
            1 => self.markov2.generate(random, 5, 14),
            2 => Ok(format!(
                "{}{}{}",
                choose(random, &self.roots),
                separator(self.culture, self.culture),
                choose(random, &self.endings)
            )),
            _ => Ok(format!(
                "{} {}",
                choose(random, &self.qualifiers),
                self.markov2.generate(random, 5, 14)?
            )),
        }
    }
}
impl Names {
    pub fn atlas() -> &'static Self {
        static NAMES: OnceLock<Names> = OnceLock::new();
        NAMES.get_or_init(|| Self {
            speech: CULTURES
                .iter()
                .map(Speech::of)
                .collect::<io::Result<_>>()
                .expect("Atlas corpora train usable name models"),
            work_terms: VOCABULARY
                .work_terms
                .iter()
                .map(|(kind, words)| (kind.as_str(), words.split('|').collect()))
                .collect(),
        })
    }
    fn speech(&self, culture: Culture) -> &Speech {
        &self.speech[culture.ordinal()]
    }
    pub fn generate(&self, culture: Culture, request: Request<'_>) -> io::Result<String> {
        let mut random = Random::new(request.seed);
        let name = self.speech(culture).form(&mut random)?;
        self.finish_name(&name, &mut random, request)
    }

    /// Generate a place name using a structured [`VoiceSpec`]:
    /// - Weighted normalized Markov interpolation when `blend` has 2+ valid cultures.
    /// - Substrate-root + superstrate-ending compounding when `substrate` is present.
    /// - Bounded 1-step curated orthographic/phonological `drift` with legibility guard.
    pub fn generate_voice(
        &self,
        voice: &VoiceSpec<'_>,
        request: Request<'_>,
    ) -> io::Result<String> {
        let mut random = Random::new(request.seed);
        let raw = self.form_voice(self.speech(voice.culture), voice, &mut random)?;
        let final_name = match voice.drift {
            Some(drift) => drift_phrase(&raw, drift),
            None => raw,
        };
        self.finish_name(&final_name, &mut random, request)
    }

    fn form_voice(
        &self,
        base: &Speech,
        voice: &VoiceSpec<'_>,
        random: &mut Random,
    ) -> io::Result<String> {
        let partners: Vec<(&Speech, f64)> = voice
            .blend
            .iter()
            .filter(|&&(_, w)| w > 0.0)
            .map(|&(culture, w)| (self.speech(culture), w))
            .collect();
        if partners.len() >= 2 {
            return form_blended(&partners, random);
        }
        if let Some(sub) = voice
            .substrate
            .filter(|&culture| culture != voice.culture)
            .map(|culture| self.speech(culture))
        {
            if random.weighted(&[45.0, 55.0]).unwrap() == 0 {
                return Ok(format!(
                    "{}{}{}",
                    choose(random, &sub.roots),
                    separator(base.culture, sub.culture),
                    choose(random, &base.endings)
                ));
            }
        }
        base.form(random)
    }

    fn finish_name(
        &self,
        name: &str,
        random: &mut Random,
        request: Request<'_>,
    ) -> io::Result<String> {
        let suffix = match request.kind {
            "settlement" | "culture" => "",
            "societyWork" => self
                .work_terms
                .get(request.subkind.unwrap_or_default())
                .map(|terms| choose(random, terms))
                .unwrap_or(request.term),
            "biome" | "ocean" | "polity" | "river" | "lake" | "landform" | "magic" => request.term,
            _ => {
                return Err(io::Error::other(format!(
                    "No atlas naming profile for {}",
                    request.kind
                )))
            }
        };
        Ok(title_words(&format!("{name} {suffix}")))
    }
}

fn form_blended(partners: &[(&Speech, f64)], random: &mut Random) -> io::Result<String> {
    let weights: Vec<f64> = partners.iter().map(|(_, w)| *w).collect();
    match random.weighted(&[45.0, 35.0, 20.0]).unwrap() {
        0 => {
            let m3: Vec<(&Model, f64)> = partners.iter().map(|(c, w)| (&c.markov3, *w)).collect();
            Model::blend(&m3)?.generate(random, 5, 14)
        }
        1 => {
            let m2: Vec<(&Model, f64)> = partners.iter().map(|(c, w)| (&c.markov2, *w)).collect();
            Model::blend(&m2)?.generate(random, 5, 14)
        }
        _ => {
            let r_idx = random.weighted(&weights).unwrap_or(0);
            let e_idx = random.weighted(&weights).unwrap_or(1 % partners.len());
            let rc = partners[r_idx].0;
            let ec = partners[e_idx].0;
            Ok(format!(
                "{}{}{}",
                choose(random, &rc.roots),
                separator(rc.culture, ec.culture),
                choose(random, &ec.endings)
            ))
        }
    }
}

fn drift_phrase(phrase: &str, drift: Drift) -> String {
    phrase
        .split_whitespace()
        .map(|w| drift_word(w, drift))
        .collect::<Vec<_>>()
        .join(" ")
}

fn drift_word(word: &str, drift: Drift) -> String {
    let lower = word.to_lowercase();
    let shifted = match drift {
        Drift::Lenition => apply_rules(&lower, &[("p", "b"), ("t", "d"), ("k", "g")]),
        Drift::Fortition => apply_rules(&lower, &[("v", "f"), ("b", "p"), ("d", "t")]),
        Drift::VowelRaise => apply_rules(&lower, &[("e", "i"), ("o", "u")]),
        Drift::VowelOpen => apply_rules(&lower, &[("i", "e"), ("u", "o")]),
        Drift::Palatalize => apply_rules(&lower, &[("ke", "che"), ("ki", "chi"), ("ge", "je")]),
        Drift::Apocope => drop_final_vowel(&lower),
    };
    if is_legible(&shifted) {
        shifted
    } else {
        lower
    }
}

fn apply_rules(word: &str, rules: &[(&str, &str)]) -> String {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() < 3 {
        return word.to_owned();
    }
    // Leave the initial character untouched for medial/final phonetic readability.
    let head: String = chars[..1].iter().collect();
    let mut tail: String = chars[1..].iter().collect();
    for &(from, to) in rules {
        if tail.contains(from) {
            tail = tail.replacen(from, to, 1);
            break;
        }
    }
    format!("{head}{tail}")
}

fn drop_final_vowel(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() <= 4 {
        return word.to_owned();
    }
    if let Some(&last) = chars.last() {
        if matches!(last, 'a' | 'e' | 'i' | 'o' | 'u') {
            return chars[..chars.len() - 1].iter().collect();
        }
    }
    word.to_owned()
}

fn is_legible(word: &str) -> bool {
    let chars: Vec<char> = word.chars().collect();
    if chars.len() < 3 {
        return false;
    }
    let is_vowel = |c: char| {
        matches!(
            c,
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'á' | 'é' | 'í' | 'ó' | 'ú' | 'ä' | 'ö' | 'ü'
        )
    };
    let (mut vowels, mut v_run, mut c_run) = (0usize, 0usize, 0usize);
    for ch in chars {
        if !ch.is_alphabetic() {
            v_run = 0;
            c_run = 0;
            continue;
        }
        if is_vowel(ch) {
            vowels += 1;
            v_run += 1;
            c_run = 0;
            if v_run >= 3 {
                return false;
            }
        } else {
            c_run += 1;
            v_run = 0;
            if c_run >= 4 {
                return false;
            }
        }
    }
    vowels >= 1
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drift {
    Lenition,
    Fortition,
    VowelRaise,
    VowelOpen,
    Palatalize,
    Apocope,
}

/// Structured linguistic voice for Tier 1 evolution: base culture, optional 1-step branch
/// drift, weighted Markov blend shares for creoles/common tongues, and substrate culture
/// for layered conquered/ancient toponymy.
pub struct VoiceSpec<'a> {
    pub culture: Culture,
    pub drift: Option<Drift>,
    pub blend: &'a [(Culture, f64)],
    pub substrate: Option<Culture>,
}

pub struct Request<'a> {
    pub seed: &'a str,
    pub kind: &'a str,
    pub subkind: Option<&'a str>,
    pub term: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_cultures_keep_the_catalogue_contract_and_wadic_compounds_are_spaced() {
        assert_eq!(atlas_catalogue::check_closed::<Culture>(), Ok(()));
        assert_eq!(Culture::from_id("fjords"), Some(Culture::Fjords));
        let spaced: Vec<Culture> = CULTURES
            .iter()
            .filter(|c| c.spaced)
            .map(|c| c.key())
            .collect();
        assert_eq!(spaced, [Culture::Wadis]);
        assert!(CULTURES.iter().all(|c| !c.entry.about.is_empty()));
    }
    #[test]
    fn atlas_profiles_keep_geographic_terms_and_work_vocabulary() {
        let names = Names::atlas();
        for &culture in Culture::KEYS {
            let name = names
                .generate(
                    culture,
                    Request {
                        seed: "forest",
                        kind: "biome",
                        subkind: Some("Boreal forest"),
                        term: "Boreal forest",
                    },
                )
                .unwrap();
            assert!(name.ends_with(" Boreal Forest"));
            assert!(!name.contains("slot:"));
            for (work, terms) in &names.work_terms {
                let name = names
                    .generate(
                        culture,
                        Request {
                            seed: work,
                            kind: "societyWork",
                            subkind: Some(work),
                            term: work,
                        },
                    )
                    .unwrap();
                assert!(terms
                    .iter()
                    .any(|term| name.ends_with(&format!(" {}", title_words(term)))));
            }
        }
    }

    #[test]
    fn voice_evolution_blends_compounds_and_drifts_legibly() {
        let names = Names::atlas();
        let ids = [Culture::Marches, Culture::Costa];

        // 1. Blended voice is deterministic and legible.
        let blend_spec = VoiceSpec {
            culture: ids[0],
            drift: None,
            blend: &[(ids[0], 0.5), (ids[1], 0.5)],
            substrate: None,
        };
        let req = Request {
            seed: "hub-42",
            kind: "settlement",
            subkind: None,
            term: "",
        };
        let a = names.generate_voice(&blend_spec, req).unwrap();
        let b = names
            .generate_voice(
                &blend_spec,
                Request {
                    seed: "hub-42",
                    kind: "settlement",
                    subkind: None,
                    term: "",
                },
            )
            .unwrap();
        assert_eq!(a, b);
        assert!(a.chars().count() >= 3);

        // 2. Substrate + superstrate voice produces deterministic layered names.
        let sub_spec = VoiceSpec {
            culture: ids[0],
            drift: None,
            blend: &[],
            substrate: Some(ids[1]),
        };
        let mut saw_distinct = false;
        for i in 0..16 {
            let s = format!("conquered-{i}");
            let plain = names
                .generate(
                    ids[0],
                    Request {
                        seed: &s,
                        kind: "settlement",
                        subkind: None,
                        term: "",
                    },
                )
                .unwrap();
            let layered = names
                .generate_voice(
                    &sub_spec,
                    Request {
                        seed: &s,
                        kind: "settlement",
                        subkind: None,
                        term: "",
                    },
                )
                .unwrap();
            if layered != plain {
                saw_distinct = true;
            }
        }
        assert!(
            saw_distinct,
            "substrate voice must produce layered compounds"
        );
    }

    #[test]
    fn branch_drifts_preserve_legibility() {
        let names = Names::atlas();
        let culture = Culture::Marches;
        for drift in [
            Drift::Lenition,
            Drift::Fortition,
            Drift::VowelRaise,
            Drift::VowelOpen,
            Drift::Palatalize,
            Drift::Apocope,
        ] {
            let spec = VoiceSpec {
                culture,
                drift: Some(drift),
                blend: &[],
                substrate: None,
            };
            let out = names
                .generate_voice(
                    &spec,
                    Request {
                        seed: "branch-7",
                        kind: "settlement",
                        subkind: None,
                        term: "",
                    },
                )
                .unwrap();
            assert!(
                out.chars().count() >= 3,
                "{drift:?} produced short name '{out}'"
            );
        }
        assert!(!is_legible("strkpl"));
        assert!(!is_legible("aaai"));
        assert!(is_legible("valen"));
    }
}
