//! Names for the places a published map shows, in the languages of their ground. Rivers,
//! ranges, seas and the other places of the land keep the names of the old language
//! family whose speech first reached them, even where a later expansion overran it;
//! settlements, realms and peoples take the living
//! language whose region holds them, a descendant of its family. Each language speaks
//! with one of the atlas naming cultures. A name follows from the place's identity and its
//! language, so the same map always names a place the same way.
use atlas_catalogue::{id_of, Closed};
use atlas_generation_v2::{
    civilization::{CultureLookup, Cultures},
    ecology::{Biota, Climate, Epithet, Family, Fixed, Rank, Taxon, Wildlife},
    gazetteer::{treatment, Offer, Treatment},
    geography::Owned as _,
    geology::Geology,
    languages::{BaseVoice, LanguageFamilies, LanguageLookup, Voice, VoiceDrift},
};
use atlas_map::{spatial::SpatialKernel, Id, Position};
use atlas_names::{Culture, Drift, Names, Request, VoiceSpec};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Draws of a name tried before compounding stems to avoid duplicate place labels.
const RETRIES: usize = 32;

pub(super) struct Namer<'a> {
    k: &'a dyn SpatialKernel,
    families: Option<&'a LanguageFamilies>,
    lang_lookup: Option<LanguageLookup<'a>>,
    culture_lookup: Option<CultureLookup<'a>>,
    /// The tree of living things the map's species belong to.
    biota: Option<&'a Biota>,
    taken: BTreeSet<String>,
    /// Each living kind's name, by its identity, so every place it lives names it alike.
    species: std::collections::BTreeMap<Id, String>,
    /// Each lair or grove's holder: its word and its home's name, by the lair's identity.
    holders: std::collections::BTreeMap<Id, (String, String)>,
    /// The name of each other wildlife place the world fixed, or none where it is shown
    /// unnamed, by its identity.
    places: std::collections::BTreeMap<Id, Option<String>>,
}
impl<'a> Namer<'a> {
    /// A namer for the map `g`, in the languages it holds. The world's living kinds, then
    /// the wildlife places it fixed — its lairs and groves, its cast's grounds — are named
    /// first, each among all of the world's others rather than among what this map shows:
    /// every map of the world carries them whole, so each keeps one name on every map, and
    /// the map's own places take others.
    pub fn of(k: &'a dyn SpatialKernel, g: &'a Geology) -> Result<Self, String> {
        let families = LanguageFamilies::get(g);
        let lang_lookup = families.map(|f| f.lookup(k)).transpose()?;
        let cultures = Cultures::get(g);
        let culture_lookup = cultures.map(|c| c.lookup(k)).transpose()?;
        let mut namer = Self {
            k,
            families,
            lang_lookup,
            culture_lookup,
            biota: Biota::get(g),
            taken: BTreeSet::new(),
            species: Default::default(),
            holders: Default::default(),
            places: Default::default(),
        };
        namer.settle(Wildlife::get(g).map(|w| w.fixed.as_slice()))?;
        Ok(namer)
    }
    /// Name the world's living kinds and the wildlife places it fixed. A lair or grove is
    /// named for its holder; a kind's first ground or rookery is known by the kind, and
    /// another of the same kind is shown unnamed.
    fn settle(&mut self, fixed: Option<&[Fixed]>) -> Result<(), String> {
        if let Some(biota) = self.biota {
            for t in &biota.taxa {
                self.taxon_name(biota, t)?;
            }
        }
        for f in fixed.unwrap_or_default() {
            let class = match treatment("wildlife", &f.kind) {
                Treatment::Named(c) | Treatment::MappedAndNamed(c) => c.name(),
                _ => continue,
            };
            if matches!(class.as_str(), "lair" | "grove") {
                let home = if class == "lair" { "Lair" } else { "Grove" };
                let at = Position::XY(f.at);
                if let Some(named) =
                    self.draw_name(f.id, at, &class, &|w| format!("{w}'s {home}"))?
                {
                    self.holders.insert(f.id, named);
                }
                continue;
            }
            let Some(kind) = self.kind_name(f.species)? else {
                continue;
            };
            let name = styled(&class, &f.kind, &kind);
            let named = self.taken.insert(name.clone()).then_some(name);
            self.places.insert(f.id, named);
        }
        Ok(())
    }
    /// The name a place a living kind names is known by: its species', whichever form of
    /// it the place holds.
    fn kind_name(&mut self, id: Id) -> Result<Option<String>, String> {
        let Some(biota) = self.biota else {
            return Ok(None);
        };
        let chain = biota.chain(id);
        let Some(t) = chain
            .iter()
            .rev()
            .find(|t| t.rank == Rank::Species)
            .or(chain.last())
        else {
            return Ok(None);
        };
        self.taxon_name(biota, t).map(Some)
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
        if let Some(named) = self.holders.get(&offer.id) {
            name_holder(offer, named, kept);
            return Ok(());
        }
        if let Some(named) = self.places.get(&offer.id) {
            if let (Some(name), Some(attributes)) = (named, offer.attributes.as_object_mut()) {
                attributes.entry("name").or_insert_with(|| json!(name));
            }
            return Ok(());
        }
        if offer.attributes.get("individual").is_some() {
            return self.name_individual(offer, &class, kept);
        }
        // A species' grounds, rookeries and lairs are known by the first of them; a second
        // place it would name is shown unnamed, or for a lair named for its own ground.
        if let (Some(species), "grounds" | "rookery" | "lair" | "grove") = (kept, class.as_str()) {
            let name = styled(&class, &offer.kind, &species);
            if self.taken.insert(name.clone()) {
                if let Some(attributes) = offer.attributes.as_object_mut() {
                    attributes.entry("name").or_insert_with(|| json!(name));
                }
                return Ok(());
            }
            if !matches!(class.as_str(), "lair" | "grove") {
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
        // A place that says what it is by a title of its own is called by it: the Ice
        // Library, the Fleet Cradle.
        let custom_title = offer
            .attributes
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let facts = atlas_publication::catalogue::FeatureKindFacts::of(&offer.layer, &offer.kind);
        let kind = custom_title.clone().unwrap_or_else(|| offer.kind.clone());
        if let Some((_, name)) = self.draw_for(offer, &class, &|word| {
            if custom_title.is_none() {
                if let Some(formatted) = facts.and_then(|f| f.format_place_name(word)) {
                    return formatted;
                }
            }
            styled(&class, &kind, word)
        })? {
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
                    self.draw_for(offer, class, &|w| format!("{w}'s {home}"))?
                else {
                    return Ok(());
                };
                let own = match &species {
                    Some(kind) => format!("{word} the {kind}"),
                    None => word.clone(),
                };
                (own, place)
            }
            ("peak", None) => match self.draw_for(offer, class, &|w| w.to_owned())? {
                Some((_, name)) => (name.clone(), name),
                None => return Ok(()),
            },
            (_, None) => {
                let kind = offer.kind.clone();
                match self.draw_for(offer, class, &|w| styled(class, &kind, w))? {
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
    /// A word in the language of `offer`'s ground and the name `style` makes of it.
    /// Ancient, conquered or ruined settlements with a recorded substrate language keep
    /// their deep toponymic family's voice.
    fn draw_for(
        &mut self,
        offer: &Offer,
        class: &str,
        style: &dyn Fn(&str) -> String,
    ) -> Result<Option<(String, String)>, String> {
        let at = flat(self.k.interior_position(&offer.geometry)?);
        if class == "settlement" {
            let is_ruined =
                offer.attributes.get("status").and_then(Value::as_str) == Some("ruined");
            let is_conquered = offer
                .attributes
                .get("chronicle")
                .and_then(Value::as_array)
                .is_some_and(|ev| {
                    ev.iter().any(|e| {
                        matches!(
                            e.get("kind")
                                .and_then(|k| k.get("kind"))
                                .and_then(Value::as_str),
                            Some("conquered")
                        )
                    })
                });
            if is_ruined || is_conquered {
                if let Some(sub_voice) = offer
                    .attributes
                    .get("substrateLanguage")
                    .and_then(Value::as_str)
                    .and_then(|s| s.parse::<Id>().ok())
                    .and_then(|id| {
                        self.families?
                            .families
                            .iter()
                            .find(|f| f.id == id)
                            .map(|f| f.voice.clone())
                    })
                {
                    if is_ruined {
                        return self.draw_with_voice(offer.id, &sub_voice, style);
                    }
                    if let Some(mut living) = self.living(at)? {
                        living.voice.substrate = Some(sub_voice.culture);
                        return self.draw_with_voice(offer.id, &living.voice, style);
                    }
                    return self.draw_with_voice(offer.id, &sub_voice, style);
                }
            }
        }
        let place_id = offer.subject.place_id.unwrap_or(offer.id);
        self.draw_name(place_id, at, class, style)
    }
    /// A word in the language of the ground at `at` for the place `id`, and the name
    /// `style` makes of it, drawn again while another place has that name.
    fn draw_name(
        &mut self,
        id: Id,
        at: Position,
        class: &str,
        style: &dyn Fn(&str) -> String,
    ) -> Result<Option<(String, String)>, String> {
        let Some(speaker) = self.speaker(class, at)? else {
            return Ok(None);
        };
        self.draw_with_voice(id, &speaker.voice, style)
    }
    fn draw_with_voice(
        &mut self,
        id: Id,
        voice: &Voice,
        style: &dyn Fn(&str) -> String,
    ) -> Result<Option<(String, String)>, String> {
        let blend = voice
            .blend
            .iter()
            .map(|&(c, w)| Ok((speech(c)?, w)))
            .collect::<Result<Vec<_>, String>>()?;
        let spec = VoiceSpec {
            culture: speech(voice.culture)?,
            drift: voice.drift.map(map_drift),
            blend: &blend,
            substrate: voice.substrate.map(speech).transpose()?,
        };
        let mut drawn = (String::new(), String::new());
        let mut unique = false;
        for attempt in 0..RETRIES {
            let seed = format!("{}:{id}#{attempt}", voice.seed);
            let word = Names::atlas()
                .generate_voice(
                    &spec,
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
                unique = true;
                break;
            }
        }
        if !unique {
            for attempt in 0..RETRIES {
                let seed_b = format!("{}:{id}#compound-{attempt}", voice.seed);
                let second = Names::atlas()
                    .generate_voice(
                        &spec,
                        Request {
                            seed: &seed_b,
                            kind: "settlement",
                            subkind: None,
                            term: "",
                        },
                    )
                    .map_err(|e| e.to_string())?;
                let compound = format!("{}-{}", drawn.0, second);
                let styled = style(&compound);
                if !self.taken.contains(&styled) {
                    drawn = (compound, styled);
                    break;
                }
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
            .map(|v| (v.culture, v.seed));
        let found = self
            .lang_lookup
            .as_ref()
            .and_then(|f| f.first_at(t.origin))
            .map(|f| (f.voice.culture, f.voice.seed));
        // A map without languages names its living things in the atlas's first culture.
        let (culture, voice_seed) = match carried.or(found) {
            Some((voice, seed)) => (speech(voice)?, seed),
            None => (Culture::KEYS[0], 0),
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
    fn speaker(&self, class: &str, at: Position) -> Result<Option<Speaker>, String> {
        let human = matches!(
            class,
            "settlement" | "realm" | "people" | "landmark" | "ward"
        );
        if human {
            if let Some(language) = self.living(at)? {
                return Ok(Some(language));
            }
        }
        // The land's places, and the sea's, are named by the old family that first spoke
        // over their ground or nearest shore.
        Ok(self
            .lang_lookup
            .as_ref()
            .and_then(|families| families.first_at(xy(at)))
            .map(|f| Speaker {
                voice: f.voice.clone(),
            }))
    }
    /// The living language whose region holds `at`, if it descends from a known family:
    /// carries structured branch drift, blended hub shares, and substrate layering.
    fn living(&self, at: Position) -> Result<Option<Speaker>, String> {
        let Some(lookup) = self.culture_lookup.as_ref() else {
            return Ok(None);
        };
        Ok(lookup.speech_at(xy(at))?.map(|voice| Speaker { voice }))
    }
}
/// A language that names places: its structured voice (base culture, drift, blend, substrate).
struct Speaker {
    voice: Voice,
}
/// The naming culture that speaks a base voice: the one with the voice's id.
fn speech(voice: BaseVoice) -> Result<Culture, String> {
    let id = id_of(&voice);
    Culture::from_id(&id).ok_or_else(|| format!("No atlas naming culture {id}"))
}
fn map_drift(d: VoiceDrift) -> Drift {
    match d {
        VoiceDrift::Lenition => Drift::Lenition,
        VoiceDrift::Fortition => Drift::Fortition,
        VoiceDrift::VowelRaise => Drift::VowelRaise,
        VoiceDrift::VowelOpen => Drift::VowelOpen,
        VoiceDrift::Palatalize => Drift::Palatalize,
        VoiceDrift::Apocope => Drift::Apocope,
    }
}
/// Name a lair or grove for the holder the world named, `named` its word and its home's
/// name; an individual holder is called by its word and its kind, and an author's name
/// comes first.
fn name_holder(offer: &mut Offer, named: &(String, String), kind: Option<String>) {
    let (word, home) = named;
    let authored = offer
        .attributes
        .get("name")
        .and_then(Value::as_str)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    let (own, place) = match authored {
        Some(name) => (name.clone(), name),
        None => match kind {
            Some(kind) => (format!("{word} the {kind}"), home.clone()),
            None => (word.clone(), home.clone()),
        },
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
        "hill" => format!("{word} Hills"),
        "peak" | "volcano" => format!("Mount {word}"),
        "plateau" => format!("{word} Plateau"),
        "escarpment" => format!("{word} Escarpment"),
        "mesa" => format!("{word} Mesa"),
        "gorge" => format!("{word} Gorge"),
        "crater" => format!("{word} Crater"),
        "trench" => format!("{word} Trench"),
        "waterfall" => format!("{word} Falls"),
        "cataract" => format!("{word} Cataract"),
        "estuary" => format!("{word} Estuary"),
        "delta" => format!("{word} Delta"),
        "forest" => format!("{word} Forest"),
        "desert" => format!("{word} Desert"),
        "marsh" => format!("{word} Marsh"),
        "fungal" => format!("{word} Capwood"),
        "grounds" => format!("{word} Grounds"),
        "rookery" => format!("{word} Rookery"),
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
    use atlas_map::{regions::rectangle, Bounds, Id};
    use atlas_spatial::geometry::NativeGeos;

    /// Every base voice a world's families start from is spoken by the naming culture of
    /// its id, under the same name.
    #[test]
    fn every_base_voice_is_a_naming_culture() {
        use atlas_catalogue::CatalogueItem;
        for voice in languages::BASE_VOICES.iter() {
            let culture = speech(voice.key()).unwrap();
            assert_eq!(culture.item().name(), voice.name());
        }
    }

    fn family(n: u8, culture: BaseVoice, area: Bounds) -> Family {
        Family {
            id: Id::v5(Id::NIL, &[n]),
            homeland: [area.0, area.1],
            voice: languages::Voice::simple(culture, u64::from(n)),
            homeground: languages::Homeground {
                temperature_c: 12.,
                rainfall_mm: 800.,
                height_m: 100.,
                river: false,
            },
            expansion: None,
            kept: 1.,
        }
    }
    /// Two families on a row of eleven 10 km stations: the west speaks the first, the
    /// east the second.
    fn west_and_east(west: Family, east: Family) -> LanguageFamilies {
        let ext = |family: u16, b: Bounds| languages::FamilyExtent {
            family,
            geometry: rectangle(b),
            area_km2: (b.2 - b.0) * (b.3 - b.1) / 1e6,
        };
        let extents = vec![
            ext(0, Bounds(0., 0., 5.5e4, 1e4)),
            ext(1, Bounds(5.5e4, 0., 1.1e5, 1e4)),
        ];
        LanguageFamilies {
            families: vec![west, east],
            frame: Some(Bounds(0., 0., 1.1e5, 1e4)),
            wrap: None,
            oldest_extents: extents.clone(),
            current_extents: extents,
            ..Default::default()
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
            subject: Default::default(),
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
            family(1, BaseVoice::Fjords, Bounds(0., 0., 1e4, 1e4)),
            family(2, BaseVoice::Costa, Bounds(1e5, 0., 1.1e5, 1e4)),
        );
        let mut namer = Namer {
            k: &k,
            families: Some(&families),
            lang_lookup: Some(families.lookup(&k).unwrap()),
            culture_lookup: None,
            biota: None,
            taken: BTreeSet::new(),
            species: Default::default(),
            holders: Default::default(),
            places: Default::default(),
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
            lang_lookup: None,
            culture_lookup: None,
            biota: Some(&biota),
            taken: BTreeSet::new(),
            species: Default::default(),
            holders: Default::default(),
            places: Default::default(),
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
        // A map that settles the world's living kinds first names each alike, whichever
        // it shows and in whatever order.
        let mut other = Namer {
            k: &k,
            families: None,
            lang_lookup: None,
            culture_lookup: None,
            biota: Some(&biota),
            taken: BTreeSet::new(),
            species: Default::default(),
            holders: Default::default(),
            places: Default::default(),
        };
        other.settle(None).unwrap();
        assert_eq!(named(&mut other, 21), cap);
        assert_eq!(named(&mut other, 12), wood);
    }

    /// The wildlife places the world fixed are named among all of the world's others, so
    /// a refined map that shows a few of them, in another order and after places of its
    /// own, names each as the world does: no two lairs or groves share a name, and a
    /// kind's first herd ground is known by the kind on every map, its second unnamed.
    #[test]
    fn a_fixed_place_keeps_its_name_on_every_map() {
        use atlas_generation_v2::ecology::Kingdom;
        let k = NativeGeos::new(0.01).unwrap();
        let families = west_and_east(
            family(1, BaseVoice::Fjords, Bounds(0., 0., 1e4, 1e4)),
            family(2, BaseVoice::Costa, Bounds(1e5, 0., 1.1e5, 1e4)),
        );
        let herd = Id::v5(Id::NIL, b"herd");
        let mut biota = Biota::default();
        biota.taxa = vec![Taxon {
            id: herd,
            parent: None,
            rank: Rank::Species,
            kingdom: Kingdom::Animal,
            epithet: Epithet::Known("aurochs".into()),
            descriptor: "aurochs".into(),
            origin: [0., 0.],
            voice: None,
        }];
        // Enough holders in two languages that some first draws are bound to meet, and
        // two herd grounds of one kind.
        let fixed: Vec<Fixed> = (0..400u16)
            .map(|n| Fixed {
                id: Id::v5(Id::NIL, &n.to_be_bytes()),
                at: [f64::from(n % 11) * 1e4 + 5e3, 5e3],
                kind: if n < 2 { "herd-range" } else { "lair" }.into(),
                species: herd,
            })
            .collect();
        let namer = || {
            let mut namer = Namer {
                k: &k,
                families: Some(&families),
                lang_lookup: Some(families.lookup(&k).unwrap()),
                culture_lookup: None,
                biota: Some(&biota),
                taken: BTreeSet::new(),
                species: Default::default(),
                holders: Default::default(),
                places: Default::default(),
            };
            namer.settle(Some(&fixed)).unwrap();
            namer
        };
        let shown = |f: &Fixed| {
            let [x, y] = f.at;
            let class = match f.kind.as_str() {
                "herd-range" => "grounds",
                other => other,
            };
            Offer {
                id: f.id,
                layer: "wildlife".into(),
                kind: f.kind.clone(),
                geometry: rectangle(Bounds(x - 1e3, y - 1e3, x + 1e3, y + 1e3)),
                owner: "test".into(),
                attributes: json!({ "place": class }),
                subject: Default::default(),
            }
        };
        let mut world = namer();
        let names: Vec<Option<String>> = fixed
            .iter()
            .map(|f| {
                let mut o = shown(f);
                world.name(&mut o).unwrap();
                name(&o).map(str::to_owned)
            })
            .collect();
        assert_eq!(names[0].as_deref(), Some("Aurochs Grounds"));
        assert_eq!(names[1], None);
        let homes: Vec<&String> = names[2..].iter().map(|n| n.as_ref().unwrap()).collect();
        assert_eq!(homes.iter().collect::<BTreeSet<_>>().len(), homes.len());
        assert!(homes.iter().all(|n| n.ends_with("'s Lair")));
        // Some holders met another's first draw, and were named again.
        let redrawn = fixed[2..]
            .iter()
            .zip(&homes)
            .filter(|(f, named)| {
                let mut alone = namer();
                alone.taken.clear();
                let first = alone
                    .draw_name(f.id, Position::XY(f.at), &f.kind, &|w| {
                        format!("{w}'s Lair")
                    })
                    .unwrap();
                first.map(|(_, place)| place).as_ref() != Some(**named)
            })
            .count();
        assert!(redrawn > 0);
        let mut region = namer();
        let mut river = place(1, "river", "river", Bounds(2e3, 2e3, 3e3, 3e3));
        region.name(&mut river).unwrap();
        for (f, named) in fixed.iter().zip(&names).step_by(7).rev() {
            let mut o = shown(f);
            region.name(&mut o).unwrap();
            assert_eq!(name(&o), named.as_deref());
        }
    }

    /// A place is named in the voice of the family whose land it lies in, with its class's
    /// term; the same map names it the same way again; no two places share a name; an
    /// authored name and a record that is not a place are left alone.
    #[test]
    fn places_take_the_voice_of_their_ground() {
        let k = NativeGeos::new(0.01).unwrap();
        let north = family(1, BaseVoice::Fjords, Bounds(0., 0., 1e4, 1e4));
        let south = family(2, BaseVoice::Costa, Bounds(1e5, 0., 1.1e5, 1e4));
        let families = west_and_east(north.clone(), south.clone());
        let namer = || Namer {
            k: &k,
            families: Some(&families),
            lang_lookup: Some(families.lookup(&k).unwrap()),
            culture_lookup: None,
            biota: None,
            taken: BTreeSet::new(),
            species: Default::default(),
            holders: Default::default(),
            places: Default::default(),
        };
        let expect = |f: &Family, o: &Offer| {
            let names = Names::atlas();
            let culture = speech(f.voice.culture).unwrap();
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
