//! The bestiary: creatures every reader of fantasy expects to meet. Each creature fixes
//! what makes it itself: its body plan, its defining powers, its rarity; each of its
//! species the ground and processes it needs. A world decides whether the creature lives
//! in it, which of its species, and where, by the same rules every lineage follows.
//! Creatures are folklore's own, never a publisher's. Adding one here is all it takes
//! for worlds to hold it.
use super::species::*;
use super::*;
use crate::prominence::Tier;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Span};
use schemars::JsonSchema;

/// How seldom a creature is met, which sets how readily a world holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Legendary,
}
impl Rarity {
    /// The share of worlds at the familiar end of the control that hold it.
    pub fn presence(self) -> f64 {
        match self {
            Self::Common => 1.,
            Self::Uncommon => 0.9,
            Self::Rare => 0.8,
            Self::Legendary => 0.75,
        }
    }
    /// Its standing in the world: common and uncommon creatures fill their ground,
    /// rare and legendary ones are counted one by one.
    pub fn tier(self) -> Tier {
        match self {
            Self::Common | Self::Uncommon => Tier::Everyday,
            Self::Rare | Self::Legendary => Tier::Rare,
        }
    }
    /// How many of its own territories a world's ground must hold for the creature to
    /// live there: a legend may be a single beast, so a legendary creature holds out
    /// where one territory fits; a rare one needs room for a few, three; others live as
    /// populations, room for a dozen.
    pub fn least_territories(self) -> f64 {
        match self {
            Self::Legendary => 1.,
            Self::Rare => 3.,
            _ => 12.,
        }
    }
    /// The share of the territories its ground offers that one of its kind holds.
    pub fn occupancy(self) -> f64 {
        match self {
            Self::Legendary => 0.2,
            Self::Rare => 0.5,
            _ => 1.,
        }
    }
    /// How common it is where it lives, beside the everyday kinds at one.
    pub fn abundance(self) -> f64 {
        match self {
            Self::Common => 0.6,
            Self::Uncommon => 0.3,
            Self::Rare => 0.12,
            Self::Legendary => 0.04,
        }
    }
}
/// A condition of the ground a species needs; a species lives where all of its hold.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Need {
    /// Ground of one of these kinds.
    Families(&'static [Family]),
    /// Ground at least this many metres above the sea.
    Above(f64),
    /// Land within this many metres of the sea.
    Coast(f64),
    /// Winters between these degrees (°C).
    Winter(Span),
    /// Within some metres of a landscape of a kind: fire, ice, an old grove.
    #[serde(rename_all = "camelCase")]
    Near { kind: SupportKind, within_m: f64 },
    /// Sea at least this many metres deep.
    Deep(f64),
}

/// A creature of the bestiary. Its serialized name is the name every reader knows it
/// by, which authors ask for it with and its lineage carries.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
pub enum Creature {
    #[serde(rename = "dragon")]
    Dragon,
    #[serde(rename = "gryphon")]
    Gryphon,
    #[serde(rename = "giant spider")]
    GiantSpider,
    #[serde(rename = "sea serpent")]
    SeaSerpent,
    #[serde(rename = "unicorn")]
    Unicorn,
    #[serde(rename = "treant")]
    Treant,
    #[serde(rename = "mandrake")]
    Mandrake,
    #[serde(rename = "glowcap")]
    Glowcap,
}
impl Creature {
    pub const ALL: [Self; 8] = [
        Self::Dragon,
        Self::Gryphon,
        Self::GiantSpider,
        Self::SeaSerpent,
        Self::Unicorn,
        Self::Treant,
        Self::Mandrake,
        Self::Glowcap,
    ];
}

/// One [`Creature`] of [`CREATURES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatureFacts {
    #[serde(flatten)]
    pub entry: Entry<Creature>,
    pub kingdom: Kingdom,
    pub role: Role,
    pub form: Form,
    pub dispersal: Dispersal,
    pub grouping: Grouping,
    /// Length of an animal, height of a plant or fungus, metres: smallest and largest.
    pub size_m: Span,
    /// Square kilometres one of its kind holds as its own: a dragon's country, a
    /// gryphon colony's crags. Creatures of rare standing are counted by it.
    pub territory_km2: f64,
    pub rarity: Rarity,
    /// What it is known for.
    pub traits: &'static [Trait],
}
impl CreatureFacts {
    /// The creature's species, in catalogue order.
    pub fn species(&self) -> impl Iterator<Item = &'static BestiarySpeciesFacts> + '_ {
        BESTIARY_SPECIES
            .iter()
            .filter(move |s| s.creature == self.entry.key)
    }
}
impl CatalogueItem for CreatureFacts {
    type Key = Creature;
    fn entry(&self) -> &Entry<Creature> {
        &self.entry
    }
}
impl CatalogueKey for Creature {
    type Item = CreatureFacts;
    fn catalogue() -> &'static Catalogue<CreatureFacts> {
        &CREATURES
    }
}
impl Closed for Creature {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// A species of a bestiary creature.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum BestiarySpecies {
    RedDragon,
    BlackDragon,
    WhiteDragon,
    GreenDragon,
    BlueDragon,
    GoldDragon,
    BronzeDragon,
    SilverDragon,
    Gryphon,
    ForestSpider,
    SandSpider,
    SeaSerpent,
    Unicorn,
    Treant,
    GreenwoodTreant,
    Mandrake,
    Glowcap,
}
impl BestiarySpecies {
    pub const ALL: [Self; 17] = [
        Self::RedDragon,
        Self::BlackDragon,
        Self::WhiteDragon,
        Self::GreenDragon,
        Self::BlueDragon,
        Self::GoldDragon,
        Self::BronzeDragon,
        Self::SilverDragon,
        Self::Gryphon,
        Self::ForestSpider,
        Self::SandSpider,
        Self::SeaSerpent,
        Self::Unicorn,
        Self::Treant,
        Self::GreenwoodTreant,
        Self::Mandrake,
        Self::Glowcap,
    ];
}

/// One [`BestiarySpecies`] of [`BESTIARY_SPECIES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BestiarySpeciesFacts {
    #[serde(flatten)]
    pub entry: Entry<BestiarySpecies>,
    pub creature: Creature,
    /// The name its species taxon carries beneath its creature: the red of red dragons.
    pub epithet: &'static str,
    /// The group of the creature's species it belongs to.
    pub group: Option<&'static str>,
    pub ground: &'static [Need],
    pub traits: &'static [Trait],
}
impl CatalogueItem for BestiarySpeciesFacts {
    type Key = BestiarySpecies;
    fn entry(&self) -> &Entry<BestiarySpecies> {
        &self.entry
    }
}
impl CatalogueKey for BestiarySpecies {
    type Item = BestiarySpeciesFacts;
    fn catalogue() -> &'static Catalogue<BestiarySpeciesFacts> {
        &BESTIARY_SPECIES
    }
}
impl Closed for BestiarySpecies {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

use Family::*;
use Need::*;
use Trait::*;

pub static CREATURES: Catalogue<CreatureFacts> = Catalogue {
    id: "creature",
    name: "Bestiary",
    about: "The creatures every reader of fantasy expects to meet: their body plan, powers, \
            size, territory and rarity. A world holds each where its species' ground is.",
    items: &[
        // Great winged reptiles that lair on their ground and hoard, each species
        // breathing its own element.
        CreatureFacts {
            entry: Entry::new(Creature::Dragon, "Dragon"),
            kingdom: Kingdom::Animal,
            role: Role::Predator,
            form: Form::Flyer,
            dispersal: Dispersal::Flight,
            grouping: Grouping::Solitary,
            size_m: Span::new(12., 40.),
            territory_km2: 20_000.,
            rarity: Rarity::Legendary,
            traits: &[Giant, Armoured, Breath, Hoarding],
        },
        // Eagle-fronted, lion-bodied hunters of high open country.
        CreatureFacts {
            entry: Entry::new(Creature::Gryphon, "Gryphon"),
            kingdom: Kingdom::Animal,
            role: Role::Predator,
            form: Form::Flyer,
            dispersal: Dispersal::Flight,
            grouping: Grouping::Colony,
            size_m: Span::new(2.5, 4.),
            territory_km2: 3_000.,
            rarity: Rarity::Rare,
            traits: &[Giant],
        },
        // Spiders as large as horses, spinning in deep forest and among the dunes.
        CreatureFacts {
            entry: Entry::new(Creature::GiantSpider, "Giant spider"),
            kingdom: Kingdom::Animal,
            role: Role::Predator,
            form: Form::Climber,
            dispersal: Dispersal::Land,
            grouping: Grouping::Territorial,
            size_m: Span::new(1.5, 4.),
            territory_km2: 400.,
            rarity: Rarity::Uncommon,
            traits: &[Giant, Venomous, Webbing],
        },
        // Serpents of the deep sea, longer than ships.
        CreatureFacts {
            entry: Entry::new(Creature::SeaSerpent, "Sea serpent"),
            kingdom: Kingdom::Animal,
            role: Role::Predator,
            form: Form::Swimmer,
            dispersal: Dispersal::Swim,
            grouping: Grouping::Solitary,
            size_m: Span::new(20., 60.),
            territory_km2: 80_000.,
            rarity: Rarity::Rare,
            traits: &[Giant],
        },
        // Horned horses of old woodland and meadow, whose horn heals.
        CreatureFacts {
            entry: Entry::new(Creature::Unicorn, "Unicorn"),
            kingdom: Kingdom::Animal,
            role: Role::Browser,
            form: Form::Walker,
            dispersal: Dispersal::Land,
            grouping: Grouping::Solitary,
            size_m: Span::new(2., 2.6),
            territory_km2: 1_500.,
            rarity: Rarity::Uncommon,
            traits: &[Healing],
        },
        // Trees that wake and walk, keeping the oldest forest.
        CreatureFacts {
            entry: Entry::new(Creature::Treant, "Treant"),
            kingdom: Kingdom::Plant,
            role: Role::Producer,
            form: Form::Canopy,
            dispersal: Dispersal::Animal,
            grouping: Grouping::Solitary,
            size_m: Span::new(10., 30.),
            // A treant shepherds a whole old forest.
            territory_km2: 6_000.,
            rarity: Rarity::Rare,
            traits: &[Waking, Hardwood],
        },
        // A root shaped like a person that screams when pulled, prized by healers.
        CreatureFacts {
            entry: Entry::new(Creature::Mandrake, "Mandrake"),
            kingdom: Kingdom::Plant,
            role: Role::Producer,
            form: Form::Herb,
            dispersal: Dispersal::Animal,
            grouping: Grouping::Solitary,
            size_m: Span::new(0.2, 0.6),
            territory_km2: 1.,
            rarity: Rarity::Common,
            traits: &[Shrieking, Medicinal, Toxic],
        },
        // Mushrooms taller than trees that glow in the dark.
        CreatureFacts {
            entry: Entry::new(Creature::Glowcap, "Glowcap"),
            kingdom: Kingdom::Fungus,
            role: Role::Decomposer,
            form: Form::Stalk,
            dispersal: Dispersal::Spores,
            grouping: Grouping::Clonal,
            size_m: Span::new(4., 20.),
            territory_km2: 5.,
            rarity: Rarity::Uncommon,
            traits: &[Giant, Luminous, SporeCloud],
        },
    ],
};

const fn species(
    entry: Entry<BestiarySpecies>,
    creature: Creature,
    epithet: &'static str,
    group: Option<&'static str>,
    ground: &'static [Need],
    traits: &'static [Trait],
) -> BestiarySpeciesFacts {
    BestiarySpeciesFacts {
        entry,
        creature,
        epithet,
        group,
        ground,
        traits,
    }
}

use BestiarySpecies as S;
use Creature as C;

pub static BESTIARY_SPECIES: Catalogue<BestiarySpeciesFacts> = Catalogue {
    id: "bestiary-species",
    name: "Bestiary species",
    about: "The species of the bestiary's creatures, each with the ground it needs and the \
            powers it adds to its creature's.",
    items: &[
        species(
            Entry::new(S::RedDragon, "Red dragon"),
            C::Dragon,
            "red",
            Some("chromatic"),
            &[Near {
                kind: SupportKind::Fire,
                within_m: 40_000.,
            }],
            &[Emberborn, FireHardy],
        ),
        species(
            Entry::new(S::BlackDragon, "Black dragon"),
            C::Dragon,
            "black",
            Some("chromatic"),
            &[Families(&[Wet])],
            &[Toxic],
        ),
        species(
            Entry::new(S::WhiteDragon, "White dragon"),
            C::Dragon,
            "white",
            Some("chromatic"),
            &[Families(&[Cold]), Winter(Span::new(-60., -12.))],
            &[Rimebound, FrostHardy],
        ),
        species(
            Entry::new(S::GreenDragon, "Green dragon"),
            C::Dragon,
            "green",
            Some("chromatic"),
            &[Families(&[Wooded]), Above(300.)],
            &[Venomous],
        ),
        species(
            Entry::new(S::BlueDragon, "Blue dragon"),
            C::Dragon,
            "blue",
            Some("chromatic"),
            &[Families(&[Dry])],
            &[],
        ),
        species(
            Entry::new(S::GoldDragon, "Gold dragon"),
            C::Dragon,
            "gold",
            Some("metallic"),
            &[
                Families(&[Open, Wooded]),
                Above(700.),
                Winter(Span::new(-2., 40.)),
            ],
            &[FireHardy],
        ),
        species(
            Entry::new(S::BronzeDragon, "Bronze dragon"),
            C::Dragon,
            "bronze",
            Some("metallic"),
            &[Coast(12_000.)],
            &[SaltTolerant],
        ),
        species(
            Entry::new(S::SilverDragon, "Silver dragon"),
            C::Dragon,
            "silver",
            Some("metallic"),
            &[Above(1_800.)],
            &[FrostHardy],
        ),
        species(
            Entry::new(S::Gryphon, "Gryphon"),
            C::Gryphon,
            "gryphon",
            None,
            &[Families(&[Open, Cold]), Above(800.)],
            &[],
        ),
        species(
            Entry::new(S::ForestSpider, "Forest giant spider"),
            C::GiantSpider,
            "forest",
            None,
            &[Families(&[Wooded, Fungal])],
            &[],
        ),
        species(
            Entry::new(S::SandSpider, "Sand giant spider"),
            C::GiantSpider,
            "sand",
            None,
            &[Families(&[Dry])],
            &[Armoured],
        ),
        species(
            Entry::new(S::SeaSerpent, "Sea serpent"),
            C::SeaSerpent,
            "sea serpent",
            None,
            &[Deep(1_000.)],
            &[SaltTolerant],
        ),
        species(
            Entry::new(S::Unicorn, "Unicorn"),
            C::Unicorn,
            "unicorn",
            None,
            &[Families(&[Wooded, Open]), Winter(Span::new(-15., 12.))],
            &[],
        ),
        species(
            Entry::new(S::Treant, "Treant"),
            C::Treant,
            "treant",
            None,
            &[Families(&[Wooded])],
            &[],
        ),
        species(
            Entry::new(S::GreenwoodTreant, "Greenwood treant"),
            C::Treant,
            "greenwood",
            None,
            &[Near {
                kind: SupportKind::Greenwood,
                within_m: 5_000.,
            }],
            &[Rootsworn],
        ),
        species(
            Entry::new(S::Mandrake, "Mandrake"),
            C::Mandrake,
            "mandrake",
            None,
            &[Families(&[Open, Wooded, Dry]), Winter(Span::new(-6., 20.))],
            &[],
        ),
        species(
            Entry::new(S::Glowcap, "Glowcap"),
            C::Glowcap,
            "glowcap",
            None,
            &[Families(&[Fungal, Wet, Wooded])],
            &[],
        ),
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_creature_has_its_own_species_and_keeps_its_folk_name() {
        assert_eq!(atlas_catalogue::check_closed::<Creature>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<BestiarySpecies>(), Ok(()));
        for creature in CREATURES.iter() {
            let species: Vec<_> = creature.species().collect();
            assert!(!species.is_empty(), "{} has no species", creature.id());
            assert!(species.iter().all(|s| s.creature == creature.entry.key));
        }
        assert_eq!(Creature::GiantSpider.item().id(), "giant spider");
        assert_eq!(Creature::SeaSerpent.item().id(), "sea serpent");
    }
}
