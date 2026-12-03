//! Names for the places a published map shows, in the languages of their ground. Rivers,
//! ranges, seas and the other places of the land keep the names of the language family
//! whose speech first reached them; settlements, realms and peoples take the living
//! language whose region holds them, a descendant of its family. Each language speaks
//! with one of the atlas naming cultures. A name follows from the place's identity and its
//! language, so the same map always names a place the same way.
use atlas_generation_v2::{
    civilization::{Affiliation, Cultures},
    gazetteer::Offer,
    geography::Owned as _,
    geology::Geology,
    languages::{Family, LanguageFamilies},
};
use atlas_map::{
    spatial::{Predicate, SpatialKernel},
    Geometry, Position,
};
use atlas_names::{Names, Request};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Draws of a name tried before a place keeps one another place has.
const RETRIES: usize = 6;

pub(super) struct Namer<'a> {
    k: &'a dyn SpatialKernel,
    families: Option<&'a LanguageFamilies>,
    cultures: Option<&'a Cultures>,
    taken: BTreeSet<String>,
}
impl<'a> Namer<'a> {
    /// A namer for the map `g`, in the languages it holds.
    pub fn of(k: &'a dyn SpatialKernel, g: &'a Geology) -> Self {
        Self {
            k,
            families: LanguageFamilies::get(g),
            cultures: Cultures::get(g),
            taken: BTreeSet::new(),
        }
    }
    /// Name `offer` if it is a place without a name; anything else is left as it is.
    pub fn name(&mut self, offer: &mut Offer) -> Result<(), String> {
        let Some(class) = offer.attributes.get("place").and_then(Value::as_str) else {
            return Ok(());
        };
        if offer
            .attributes
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| !n.is_empty())
        {
            return Ok(());
        }
        let class = class.to_owned();
        let at = flat(self.k.interior_position(&offer.geometry)?);
        let Some(speaker) = self.speaker(&class, at)? else {
            return Ok(());
        };
        let Some(culture) = Names::atlas()
            .cultures
            .iter()
            .find(|c| c.id == speaker.culture)
        else {
            return Err(format!("No atlas naming culture {}", speaker.culture));
        };
        // A name another place already has is drawn again.
        let mut name = String::new();
        for attempt in 0..RETRIES {
            let seed = format!("{}:{}#{attempt}", speaker.seed, offer.id);
            let word = Names::atlas()
                .generate(
                    culture,
                    Request {
                        seed: &seed,
                        kind: "settlement",
                        subkind: None,
                        term: "",
                    },
                )
                .map_err(|e| e.to_string())?;
            name = styled(&class, &offer.kind, &word);
            if !self.taken.contains(&name) {
                break;
            }
        }
        self.taken.insert(name.clone());
        if let Some(attributes) = offer.attributes.as_object_mut() {
            attributes.insert("name".into(), json!(name));
        }
        Ok(())
    }
    /// The language a place of `class` at `at` is named in: a people's places in the
    /// living language there, the land's own places in the family that first spoke over it.
    fn speaker(&self, class: &str, at: Position) -> Result<Option<Speaker<'a>>, String> {
        let human = matches!(
            class,
            "settlement" | "realm" | "people" | "landmark" | "ward"
        );
        if human {
            if let Some(language) = self.living(at)? {
                return Ok(Some(language));
            }
        }
        Ok(self.family(at)?.map(|f| Speaker {
            culture: &f.voice.culture,
            seed: f.voice.seed,
        }))
    }
    /// The family whose speech reached `at` first, or the nearest family where none did.
    fn family(&self, at: Position) -> Result<Option<&'a Family>, String> {
        let Some(families) = self.families else {
            return Ok(None);
        };
        if let Some(f) = families.at(xy(at)) {
            return Ok(Some(f));
        }
        let here = Geometry::Point { coordinates: at };
        let mut best: Option<(f64, &Family)> = None;
        for f in &families.families {
            let d = self.k.distance(&f.extent, &here)?;
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, f));
            }
        }
        Ok(best.map(|(_, f)| f))
    }
    /// The living language whose region holds `at`, if it descends from a known family:
    /// it speaks with its family's culture, its names its own.
    fn living(&self, at: Position) -> Result<Option<Speaker<'a>>, String> {
        let (Some(cultures), Some(families)) = (self.cultures, self.families) else {
            return Ok(None);
        };
        let here = Geometry::Point { coordinates: at };
        for language in cultures
            .identities
            .iter()
            .filter(|i| i.kind == Affiliation::Language)
        {
            if !self
                .k
                .relation(&language.extent, &here, Predicate::Covers)?
            {
                continue;
            }
            if let Some(family) = families.families.iter().find(|f| f.id == language.family) {
                return Ok(Some(Speaker {
                    culture: &family.voice.culture,
                    // The language's identity follows from the map's lineage.
                    seed: (language.id.0 >> 64) as u64,
                }));
            }
        }
        Ok(None)
    }
}
/// A language that names places: the atlas naming culture it speaks with, and a seed
/// that keeps its names its own.
struct Speaker<'a> {
    culture: &'a str,
    seed: u64,
}
fn xy(p: Position) -> [f64; 2] {
    match p {
        Position::XY([x, y]) => [x, y],
        Position::XYZ([x, y, _]) => [x, y],
    }
}
fn flat(p: Position) -> Position {
    Position::XY(xy(p))
}
/// A place's name from its word: the word with the term its class is called by.
fn styled(class: &str, kind: &str, word: &str) -> String {
    match class {
        "continent" | "settlement" | "realm" | "people" => word.to_owned(),
        "island" => format!("{word} Island"),
        "sea" => format!("{word} Sea"),
        "lake" => format!("Lake {word}"),
        "river" => format!("{word} River"),
        "glacier" => format!("{word} Glacier"),
        "range" => format!("{word} Mountains"),
        "peak" | "volcano" => format!("Mount {word}"),
        "plateau" => format!("{word} Plateau"),
        "basin" => format!("{word} Basin"),
        "valley" => format!("{word} Valley"),
        "crater" => format!("{word} Crater"),
        "waterfall" => format!("{word} Falls"),
        "estuary" => format!("{word} Estuary"),
        "delta" => format!("{word} Delta"),
        "forest" => format!("{word} Forest"),
        "desert" => format!("{word} Desert"),
        "marsh" => format!("{word} Marsh"),
        "current" => format!("{word} Current"),
        "door" => format!("{word} Door"),
        "wildzone" => format!("{word} Wilds"),
        "ward" => format!("{word} Sanctuary"),
        "barrowheath" => format!("{word} Barrows"),
        _ => format!("{word} {}", titled(kind)),
    }
}
fn titled(kind: &str) -> String {
    kind.split('-')
        .map(|part| {
            let mut letters = part.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
#[cfg(test)]
mod tests {
    use super::*;
    use atlas_generation_v2::languages;
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::{regions::rectangle, Bounds, Id};

    fn family(n: u8, culture: &str, area: Bounds) -> Family {
        Family {
            id: Id::v5(Id::NIL, &[n]),
            homeland: [area.0, area.1],
            voice: languages::Voice {
                culture: culture.into(),
                seed: u64::from(n),
            },
            extent: rectangle(area),
        }
    }
    fn place(n: u8, class: &str, kind: &str, area: Bounds) -> Offer {
        Offer {
            id: Id::v5(Id::NIL, &[100 + n]),
            layer: "rivers".into(),
            kind: kind.into(),
            geometry: rectangle(area),
            owner: "test".into(),
            attributes: json!({ "place": class }),
        }
    }
    fn name(o: &Offer) -> Option<&str> {
        o.attributes.get("name").and_then(Value::as_str)
    }

    /// A place is named in the voice of the family whose land it lies in, with its class's
    /// term; the same map names it the same way again; no two places share a name; an
    /// authored name and a record that is not a place are left alone.
    #[test]
    fn places_take_the_voice_of_their_ground() {
        let k = NativeGeos::new(0.01).unwrap();
        let north = family(1, "fjords", Bounds(0., 0., 1e4, 1e4));
        let south = family(2, "costa", Bounds(1e5, 0., 1.1e5, 1e4));
        let families = LanguageFamilies {
            families: vec![north.clone(), south.clone()],
            ..Default::default()
        };
        let namer = || Namer {
            k: &k,
            families: Some(&families),
            cultures: None,
            taken: BTreeSet::new(),
        };
        let expect = |f: &Family, o: &Offer| {
            let names = Names::atlas();
            let culture = names
                .cultures
                .iter()
                .find(|c| c.id == f.voice.culture)
                .unwrap();
            let seed = format!("{}:{}#0", f.voice.seed, o.id);
            let word = names
                .generate(
                    culture,
                    Request {
                        seed: &seed,
                        kind: "settlement",
                        subkind: None,
                        term: "",
                    },
                )
                .unwrap();
            styled("river", "river", &word)
        };
        let mut first = namer();
        let mut a = place(1, "river", "river", Bounds(2e3, 2e3, 3e3, 3e3));
        let mut b = place(2, "river", "river", Bounds(1.02e5, 2e3, 1.03e5, 3e3));
        first.name(&mut a).unwrap();
        first.name(&mut b).unwrap();
        assert_eq!(name(&a), Some(expect(&north, &a).as_str()));
        assert_eq!(name(&b), Some(expect(&south, &b).as_str()));
        assert!(name(&a).unwrap().ends_with(" River"));
        let mut again = place(1, "river", "river", Bounds(2e3, 2e3, 3e3, 3e3));
        namer().name(&mut again).unwrap();
        assert_eq!(name(&again), name(&a));
        // The same place offered twice to one map would take its first name: the second
        // is drawn again.
        let mut twin = place(1, "river", "river", Bounds(2e3, 2e3, 3e3, 3e3));
        first.name(&mut twin).unwrap();
        assert_ne!(name(&twin), name(&a));
        let mut namer = first;

        let mut authored = place(3, "lake", "lake", Bounds(2e3, 2e3, 3e3, 3e3));
        authored.attributes["name"] = json!("Mirrormere");
        namer.name(&mut authored).unwrap();
        assert_eq!(name(&authored), Some("Mirrormere"));
        let mut unmarked = place(4, "river", "river", Bounds(2e3, 2e3, 3e3, 3e3));
        unmarked.attributes = json!({});
        namer.name(&mut unmarked).unwrap();
        assert_eq!(name(&unmarked), None);
    }
}
