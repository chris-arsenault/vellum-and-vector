//! Names for the places a published map shows, in the languages of their ground. Rivers,
//! ranges, seas and the other places of the land keep the names of the language family
//! whose speech first reached them; settlements, realms and peoples take the living
//! language whose region holds them, a descendant of its family. Each language speaks
//! with one of the atlas naming cultures. A name follows from the place's identity and its
//! language, so the same map always names a place the same way.
use atlas_generation_v2::{
    civilization::{Affiliation, Cultures},
    ecology::{Biota, Climate, Epithet, Family, Rank, Taxon},
    gazetteer::Offer,
    geography::Owned as _,
    geology::Geology,
    languages::LanguageFamilies,
};
use atlas_map::{
    spatial::{Predicate, SpatialKernel},
    Geometry, Id, Position,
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
    /// The tree of living things the map's species belong to.
    biota: Option<&'a Biota>,
    taken: BTreeSet<String>,
    /// Each living kind's name, by its identity, so every place it lives names it alike.
    species: std::collections::BTreeMap<Id, String>,
}
impl<'a> Namer<'a> {
    /// A namer for the map `g`, in the languages it holds.
    pub fn of(k: &'a dyn SpatialKernel, g: &'a Geology) -> Self {
        Self {
            k,
            families: LanguageFamilies::get(g),
            cultures: Cultures::get(g),
            biota: Biota::get(g),
            taken: BTreeSet::new(),
            species: Default::default(),
        }
    }
    /// Name `offer` if it is a place without a name, and the species it shows; anything
    /// else is left as it is.
    pub fn name(&mut self, offer: &mut Offer) -> Result<(), String> {
        let kept = self.name_species(offer)?;
        let Some(class) = offer
            .attributes
            .get("place")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return Ok(());
        };
        if offer.attributes.get("individual").is_some() {
            return self.name_individual(offer, &class, kept);
        }
        // A species' grounds, rookeries and lairs, and a landscape's haven of its own
        // living things, are known by the first of them; a second place it would name is
        // shown unnamed, or for a haven or lair named for its own ground.
        if let (Some(species), "grounds" | "rookery" | "haven" | "lair" | "grove") =
            (kept, class.as_str())
        {
            let name = styled(&class, &offer.kind, &species);
            if self.taken.insert(name.clone()) {
                if let Some(attributes) = offer.attributes.as_object_mut() {
                    attributes.entry("name").or_insert_with(|| json!(name));
                }
                return Ok(());
            }
            if !matches!(class.as_str(), "haven" | "lair" | "grove") {
                return Ok(());
            }
        }
        if offer
            .attributes
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| !n.is_empty())
        {
            return Ok(());
        }
        let kind = offer.kind.clone();
        if let Some((_, name)) =
            self.draw_name(offer, &class, &|word| styled(&class, &kind, word))?
        {
            if let Some(attributes) = offer.attributes.as_object_mut() {
                attributes.insert("name".into(), json!(name));
            }
        }
        Ok(())
    }
    /// Name an individual. A creature of legend takes a name of its own with its kind,
    /// and its lair is named for it; a great mountain is known by its name alone; any
    /// other individual is known by its place's name.
    fn name_individual(
        &mut self,
        offer: &mut Offer,
        class: &str,
        species: Option<String>,
    ) -> Result<(), String> {
        let authored = offer
            .attributes
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        let (own, place) = match (class, authored) {
            (_, Some(name)) => (name.clone(), name),
            ("lair" | "grove", None) => {
                let home = if class == "lair" { "Lair" } else { "Grove" };
                let Some((word, place)) =
                    self.draw_name(offer, class, &|w| format!("{w}'s {home}"))?
                else {
                    return Ok(());
                };
                let own = match &species {
                    Some(kind) => format!("{word} the {kind}"),
                    None => word.clone(),
                };
                (own, place)
            }
            ("peak", None) => match self.draw_name(offer, class, &|w| w.to_owned())? {
                Some((_, name)) => (name.clone(), name),
                None => return Ok(()),
            },
            (_, None) => {
                let kind = offer.kind.clone();
                match self.draw_name(offer, class, &|w| styled(class, &kind, w))? {
                    Some((_, name)) => (name.clone(), name),
                    None => return Ok(()),
                }
            }
        };
        if let Some(attributes) = offer.attributes.as_object_mut() {
            attributes.insert("name".into(), json!(place));
            if let Some(individual) = attributes
                .get_mut("individual")
                .and_then(Value::as_object_mut)
            {
                individual.insert("name".into(), json!(own));
            }
        }
        Ok(())
    }
    /// A word in the language of `offer`'s ground and the name `style` makes of it,
    /// drawn again while another place has that name.
    fn draw_name(
        &mut self,
        offer: &Offer,
        class: &str,
        style: &dyn Fn(&str) -> String,
    ) -> Result<Option<(String, String)>, String> {
        let at = flat(self.k.interior_position(&offer.geometry)?);
        let Some(speaker) = self.speaker(class, at)? else {
            return Ok(None);
        };
        let Some(culture) = Names::atlas()
            .cultures
            .iter()
            .find(|c| c.id == speaker.culture)
        else {
            return Err(format!("No atlas naming culture {}", speaker.culture));
        };
        let mut drawn = (String::new(), String::new());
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
            drawn = (word.clone(), style(&word));
            if !self.taken.contains(&drawn.1) {
                break;
            }
        }
        self.taken.insert(drawn.1.clone());
        Ok(Some(drawn))
    }
    /// Name each species `offer` shows, in the speech of the land its lineage arose in,
    /// and give back the first one's name.
    fn name_species(&mut self, offer: &mut Offer) -> Result<Option<String>, String> {
        let Some(list) = offer
            .attributes
            .get_mut("species")
            .and_then(Value::as_array_mut)
        else {
            return Ok(None);
        };
        let Some(biota) = self.biota else {
            return Ok(None);
        };
        let mut first = None;
        for sp in list.iter_mut() {
            let Some(id) = sp
                .get("id")
                .and_then(|v| serde_json::from_value::<Id>(v.clone()).ok())
            else {
                continue;
            };
            // The living kind and its place in the tree: its lineage first, each named.
            let mut taxa = vec![];
            for t in biota.chain(id) {
                let name = self.taxon_name(biota, t)?;
                taxa.push(json!({"id": t.id, "rank": t.rank, "kingdom": t.kingdom, "name": name}));
            }
            let Some(name) = taxa
                .last()
                .and_then(|t| t["name"].as_str())
                .map(str::to_owned)
            else {
                continue;
            };
            // A place a living kind names is known by its species, whichever form of it
            // the place holds.
            let species = taxa
                .iter()
                .rev()
                .find(|t| t["rank"] == "species")
                .and_then(|t| t["name"].as_str())
                .map_or_else(|| name.clone(), str::to_owned);
            if let Some(o) = sp.as_object_mut() {
                o.insert("name".into(), json!(name));
                o.insert("taxa".into(), json!(taxa));
            }
            first.get_or_insert(species);
        }
        Ok(first)
    }
    /// The name of a taxon: a lineage's own, and below it the words that tell its
    /// groups, species and forms apart, before the lineage's name.
    fn taxon_name(&mut self, biota: &Biota, t: &Taxon) -> Result<String, String> {
        if let Some(name) = self.species.get(&t.id) {
            return Ok(name.clone());
        }
        let name = match (&t.parent, &t.epithet) {
            (None, Epithet::Known(n)) => titled(n),
            (None, _) => {
                let mut name = String::new();
                for attempt in 0..RETRIES {
                    let word = self.word(biota, t, attempt)?;
                    name = format!("{word} {}", titled(&t.descriptor));
                    if !self.taken.contains(&name) {
                        break;
                    }
                }
                self.taken.insert(name.clone());
                name
            }
            (Some(parent), epithet) => {
                let above = biota
                    .taxon(*parent)
                    .ok_or_else(|| format!("Taxon {} has no parent in the tree", t.id))?;
                let above_name = self.taxon_name(biota, above)?;
                // A known group names itself; its species are named from the lineage.
                let base = match &above.epithet {
                    Epithet::Known(_) if above.rank == Rank::Group => biota
                        .chain(above.id)
                        .first()
                        .map(|l| self.taxon_name(biota, l))
                        .transpose()?
                        .unwrap_or(above_name),
                    _ => above_name,
                };
                let alone = biota.taxa.iter().filter(|x| x.parent == t.parent).count() == 1;
                let lineage = biota.chain(t.id).first().map(|l| l.epithet.clone());
                let qualifier = match epithet {
                    Epithet::Ground(_) if alone => None,
                    Epithet::Ground(f) => Some(ground_word(*f).to_owned()),
                    Epithet::Climate(c) => Some(climate_word(*c).to_owned()),
                    Epithet::Isolate => Some(self.word(biota, t, 0)?),
                    Epithet::Known(n) if lineage == Some(Epithet::Known(n.clone())) => None,
                    Epithet::Known(n) => Some(titled(n)),
                    Epithet::Speech => Some(self.word(biota, t, 0)?),
                };
                match qualifier {
                    Some(q) => format!("{q} {base}"),
                    None => base,
                }
            }
        };
        self.species.insert(t.id, name.clone());
        Ok(name)
    }
    /// A word in the speech a taxon arose under, or the family of the ground where it
    /// arose.
    fn word(&self, biota: &Biota, t: &Taxon, attempt: usize) -> Result<String, String> {
        let carried = t
            .voice
            .as_ref()
            .or_else(|| biota.chain(t.id).first().and_then(|l| l.voice.as_ref()))
            .map(|v| (v.culture.clone(), v.seed));
        let found = self
            .families
            .and_then(|f| f.at(t.origin))
            .map(|f| (f.voice.culture.clone(), f.voice.seed));
        // A map without languages names its living things in the atlas's first culture.
        let cultures = &Names::atlas().cultures;
        let (culture, voice_seed) = match carried.or(found) {
            Some((id, seed)) => (
                cultures
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or_else(|| format!("No atlas naming culture {id}"))?,
                seed,
            ),
            None => (
                cultures.first().ok_or("The atlas has no naming cultures")?,
                0,
            ),
        };
        let seed = format!("{voice_seed}:{}#{attempt}", t.id);
        Names::atlas()
            .generate(
                culture,
                Request {
                    seed: &seed,
                    kind: "settlement",
                    subkind: None,
                    term: "",
                },
            )
            .map_err(|e| e.to_string())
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
        // The land's places, and the sea's, are named by the family of their ground or
        // nearest shore.
        Ok(self
            .families
            .and_then(|families| families.at(xy(at)))
            .map(|f| Speaker {
                culture: &f.voice.culture,
                seed: f.voice.seed,
            }))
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
/// The word that tells a lineage's species on one kind of ground from its others.
fn ground_word(f: Family) -> &'static str {
    match f {
        Family::Wooded => "Wood",
        Family::Open => "Plains",
        Family::Dry => "Dust",
        Family::Cold => "Tundra",
        Family::Wet => "Marsh",
        Family::Fungal => "Mould",
        Family::Saline => "Salt",
        Family::Shallows => "Reef",
        Family::Ocean => "Deep",
        Family::Fresh => "River",
    }
}
/// The word that tells a species' form for a climate from its others.
fn climate_word(c: Climate) -> &'static str {
    match c {
        Climate::Polar => "Polar",
        Climate::Cold => "Boreal",
        Climate::Temperate => "Temperate",
        Climate::Warm => "Warm",
        Climate::Tropical => "Tropical",
    }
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
        "fungal" => format!("{word} Capwood"),
        "grounds" => format!("{word} Grounds"),
        "rookery" => format!("{word} Rookery"),
        "haven" => format!("{word} Reach"),
        "lair" => format!("{word} Lair"),
        "grove" => format!("{word} Grove"),
        "current" => format!("{word} Current"),
        "door" => format!("{word} Door"),
        "wildzone" => format!("{word} Wilds"),
        "ward" => format!("{word} Sanctuary"),
        "barrowheath" => format!("{word} Barrows"),
        _ => format!("{word} {}", titled(kind)),
    }
}
fn titled(kind: &str) -> String {
    kind.split(['-', ' '])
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
    use atlas_generation_v2::languages::{self, Family};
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
        }
    }
    /// Two families on a row of eleven 10 km stations: the west speaks the first, the
    /// east the second.
    fn west_and_east(west: Family, east: Family) -> LanguageFamilies {
        LanguageFamilies {
            families: vec![west, east],
            grid: Some(atlas_generation_v2::hydrology::StationGrid {
                bounds: Bounds(0., 0., 1.1e5, 1e4),
                cols: 11,
                rows: 1,
                wrap: None,
            }),
            ground: (0..11).map(|c| Some(u16::from(c > 5))).collect(),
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

    /// An individual has a name of its own: a great mountain its word alone, a creature
    /// of legend a name with its kind, its lair named for it; a peak that is no
    /// individual keeps its class's term.
    #[test]
    fn individuals_take_names_of_their_own() {
        let k = NativeGeos::new(0.01).unwrap();
        let families = west_and_east(
            family(1, "fjords", Bounds(0., 0., 1e4, 1e4)),
            family(2, "costa", Bounds(1e5, 0., 1.1e5, 1e4)),
        );
        let mut namer = Namer {
            k: &k,
            families: Some(&families),
            cultures: None,
            biota: None,
            taken: BTreeSet::new(),
            species: Default::default(),
        };
        let mut great = place(1, "peak", "summit", Bounds(2e3, 2e3, 3e3, 3e3));
        great.attributes["individual"] = json!({"salience": 5_900.});
        namer.name(&mut great).unwrap();
        let word = name(&great).unwrap().to_owned();
        assert!(!word.contains(' ') || !word.starts_with("Mount"), "{word}");
        assert_eq!(great.attributes["individual"]["name"], word);
        let mut lesser = place(2, "peak", "summit", Bounds(4e3, 2e3, 5e3, 3e3));
        namer.name(&mut lesser).unwrap();
        assert!(name(&lesser).unwrap().starts_with("Mount "));
        let mut lair = place(3, "lair", "lair", Bounds(6e3, 2e3, 7e3, 3e3));
        lair.attributes["individual"] = json!({"salience": 30.});
        namer
            .name_individual(&mut lair, "lair", Some("Red Dragon".into()))
            .unwrap();
        let own = lair.attributes["individual"]["name"].as_str().unwrap();
        assert!(own.ends_with(" the Red Dragon"), "{own}");
        let holder = own.trim_end_matches(" the Red Dragon");
        assert_eq!(name(&lair), Some(format!("{holder}'s Lair").as_str()));
    }

    /// A living kind is named from its place in the tree: a bestiary creature by the
    /// names every reader knows, its group left out; a world's own lineage in its speech,
    /// its species by their ground where it has several and its forms by their climate.
    /// Each record carries its chain, the lineage first.
    #[test]
    fn living_kinds_are_named_from_their_tree() {
        use atlas_generation_v2::ecology::{Climate, Family as Ground, Kingdom};
        let k = NativeGeos::new(0.01).unwrap();
        let taxon = |n: u8, parent: Option<u8>, rank, epithet, descriptor: &str| Taxon {
            id: Id::v5(Id::NIL, &[n]),
            parent: parent.map(|p| Id::v5(Id::NIL, &[p])),
            rank,
            kingdom: Kingdom::Animal,
            epithet,
            descriptor: descriptor.into(),
            origin: [0., 0.],
            voice: None,
        };
        let known = |n: &str| Epithet::Known(n.into());
        let mut biota = Biota::default();
        biota.taxa = vec![
            taxon(1, None, Rank::Lineage, known("dragon"), "dragon"),
            taxon(2, Some(1), Rank::Group, known("chromatic"), "dragon"),
            taxon(3, Some(2), Rank::Species, known("red"), "dragon"),
            taxon(
                4,
                Some(3),
                Rank::Form,
                Epithet::Climate(Climate::Polar),
                "dragon",
            ),
            taxon(10, None, Rank::Lineage, Epithet::Speech, "hunter"),
            taxon(
                11,
                Some(10),
                Rank::Species,
                Epithet::Ground(Ground::Open),
                "hunter",
            ),
            taxon(
                12,
                Some(10),
                Rank::Species,
                Epithet::Ground(Ground::Wooded),
                "hunter",
            ),
            taxon(20, None, Rank::Lineage, Epithet::Speech, "cap"),
            taxon(
                21,
                Some(20),
                Rank::Species,
                Epithet::Ground(Ground::Fungal),
                "cap",
            ),
        ];
        let mut namer = Namer {
            k: &k,
            families: None,
            cultures: None,
            biota: Some(&biota),
            taken: BTreeSet::new(),
            species: Default::default(),
        };
        let named = |namer: &mut Namer, n: u8| {
            let mut o = place(n, "grounds", "herd-range", Bounds(0., 0., 1., 1.));
            o.attributes = json!({"species": [{"id": Id::v5(Id::NIL, &[n])}]});
            namer.name(&mut o).unwrap();
            o.attributes["species"][0].clone()
        };
        let dragon = named(&mut namer, 4);
        assert_eq!(dragon["name"], "Polar Red Dragon");
        let chain: Vec<&str> = dragon["taxa"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            chain,
            [
                "Dragon",
                "Chromatic Dragon",
                "Red Dragon",
                "Polar Red Dragon"
            ]
        );
        let plains = named(&mut namer, 11);
        let wood = named(&mut namer, 12);
        let lineage = plains["taxa"][0]["name"].as_str().unwrap().to_owned();
        assert!(lineage.ends_with(" Hunter"), "{lineage}");
        assert_eq!(plains["name"], format!("Plains {lineage}"));
        assert_eq!(wood["name"], format!("Wood {lineage}"));
        let cap = named(&mut namer, 21);
        assert_eq!(cap["name"], cap["taxa"][0]["name"]);
    }

    /// A place is named in the voice of the family whose land it lies in, with its class's
    /// term; the same map names it the same way again; no two places share a name; an
    /// authored name and a record that is not a place are left alone.
    #[test]
    fn places_take_the_voice_of_their_ground() {
        let k = NativeGeos::new(0.01).unwrap();
        let north = family(1, "fjords", Bounds(0., 0., 1e4, 1e4));
        let south = family(2, "costa", Bounds(1e5, 0., 1.1e5, 1e4));
        let families = west_and_east(north.clone(), south.clone());
        let namer = || Namer {
            k: &k,
            families: Some(&families),
            cultures: None,
            biota: None,
            taken: BTreeSet::new(),
            species: Default::default(),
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
