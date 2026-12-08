//! The bestiary: creatures every reader of fantasy expects to meet. Each entry fixes
//! what makes the creature itself: its body plan, its defining powers, its rarity, and
//! for each of its species the ground and processes it needs. A world decides whether
//! the creature lives in it, which of its species, and where, by the same rules every
//! lineage follows. Entries are folklore's own creatures, never a publisher's. Adding
//! an entry here is all it takes for worlds to hold it.
use super::species::*;
use super::*;
use crate::prominence::Tier;

/// How seldom a creature is met, which sets how readily a world holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Copy, Debug)]
pub enum Need {
    /// Ground of one of these kinds.
    Families(&'static [Family]),
    /// Ground at least this many metres above the sea.
    Above(f64),
    /// Land within this many metres of the sea.
    Coast(f64),
    /// Winters between these degrees.
    Winter(f64, f64),
    /// Within this many metres of a landscape of this kind: fire, ice, an old grove.
    Near(SupportKind, f64),
    /// Sea at least this many metres deep.
    Deep(f64),
}
/// A species of a bestiary creature.
pub struct Known {
    pub name: &'static str,
    /// The group of the creature's species it belongs to.
    pub group: Option<&'static str>,
    pub ground: &'static [Need],
    pub traits: &'static [Trait],
}
/// A creature of the bestiary.
pub struct Entry {
    /// The name every reader knows it by, and the key authors ask for it with.
    pub name: &'static str,
    pub kingdom: Kingdom,
    pub role: Role,
    pub form: Form,
    pub dispersal: Dispersal,
    pub grouping: Grouping,
    /// Length of an animal, height of a plant or fungus, metres: smallest and largest.
    pub size_m: [f64; 2],
    /// Square kilometres one of its kind holds as its own: a dragon's country, a
    /// gryphon colony's crags. Creatures of rare standing are counted by it.
    pub territory_km2: f64,
    pub rarity: Rarity,
    /// What it is known for.
    pub traits: &'static [Trait],
    pub species: &'static [Known],
}

use Family::*;
use Need::*;
use Trait::*;

/// Great winged reptiles that lair on their ground and hoard, each species breathing
/// its own element.
pub const DRAGON: Entry = Entry {
    name: "dragon",
    kingdom: Kingdom::Animal,
    role: Role::Predator,
    form: Form::Flyer,
    dispersal: Dispersal::Flight,
    grouping: Grouping::Solitary,
    size_m: [12., 40.],
    territory_km2: 20_000.,
    rarity: Rarity::Legendary,
    traits: &[Giant, Armoured, Breath, Hoarding],
    species: &[
        Known {
            name: "red",
            group: Some("chromatic"),
            ground: &[Near(SupportKind::Fire, 40_000.)],
            traits: &[Emberborn, FireHardy],
        },
        Known {
            name: "black",
            group: Some("chromatic"),
            ground: &[Families(&[Wet])],
            traits: &[Toxic],
        },
        Known {
            name: "white",
            group: Some("chromatic"),
            ground: &[Families(&[Cold]), Winter(-60., -12.)],
            traits: &[Rimebound, FrostHardy],
        },
        Known {
            name: "green",
            group: Some("chromatic"),
            ground: &[Families(&[Wooded]), Above(300.)],
            traits: &[Venomous],
        },
        Known {
            name: "blue",
            group: Some("chromatic"),
            ground: &[Families(&[Dry])],
            traits: &[],
        },
        Known {
            name: "gold",
            group: Some("metallic"),
            ground: &[Families(&[Open, Wooded]), Above(700.), Winter(-2., 40.)],
            traits: &[FireHardy],
        },
        Known {
            name: "bronze",
            group: Some("metallic"),
            ground: &[Coast(12_000.)],
            traits: &[SaltTolerant],
        },
        Known {
            name: "silver",
            group: Some("metallic"),
            ground: &[Above(1_800.)],
            traits: &[FrostHardy],
        },
    ],
};
/// Eagle-fronted, lion-bodied hunters of high open country.
pub const GRYPHON: Entry = Entry {
    name: "gryphon",
    kingdom: Kingdom::Animal,
    role: Role::Predator,
    form: Form::Flyer,
    dispersal: Dispersal::Flight,
    grouping: Grouping::Colony,
    size_m: [2.5, 4.],
    territory_km2: 3_000.,
    rarity: Rarity::Rare,
    traits: &[Giant],
    species: &[Known {
        name: "gryphon",
        group: None,
        ground: &[Families(&[Open, Cold]), Above(800.)],
        traits: &[],
    }],
};
/// Spiders as large as horses, spinning in deep forest and among the dunes.
pub const GIANT_SPIDER: Entry = Entry {
    name: "giant spider",
    kingdom: Kingdom::Animal,
    role: Role::Predator,
    form: Form::Climber,
    dispersal: Dispersal::Land,
    grouping: Grouping::Territorial,
    size_m: [1.5, 4.],
    territory_km2: 400.,
    rarity: Rarity::Uncommon,
    traits: &[Giant, Venomous, Webbing],
    species: &[
        Known {
            name: "forest",
            group: None,
            ground: &[Families(&[Wooded, Fungal])],
            traits: &[],
        },
        Known {
            name: "sand",
            group: None,
            ground: &[Families(&[Dry])],
            traits: &[Armoured],
        },
    ],
};
/// Serpents of the deep sea, longer than ships.
pub const SEA_SERPENT: Entry = Entry {
    name: "sea serpent",
    kingdom: Kingdom::Animal,
    role: Role::Predator,
    form: Form::Swimmer,
    dispersal: Dispersal::Swim,
    grouping: Grouping::Solitary,
    size_m: [20., 60.],
    territory_km2: 80_000.,
    rarity: Rarity::Rare,
    traits: &[Giant],
    species: &[Known {
        name: "sea serpent",
        group: None,
        ground: &[Deep(1_000.)],
        traits: &[SaltTolerant],
    }],
};
/// Horned horses of old woodland and meadow, whose horn heals.
pub const UNICORN: Entry = Entry {
    name: "unicorn",
    kingdom: Kingdom::Animal,
    role: Role::Browser,
    form: Form::Walker,
    dispersal: Dispersal::Land,
    grouping: Grouping::Solitary,
    size_m: [2., 2.6],
    territory_km2: 1_500.,
    rarity: Rarity::Uncommon,
    traits: &[Healing],
    species: &[Known {
        name: "unicorn",
        group: None,
        ground: &[Families(&[Wooded, Open]), Winter(-15., 12.)],
        traits: &[],
    }],
};
/// Trees that wake and walk, keeping the oldest forest.
pub const TREANT: Entry = Entry {
    name: "treant",
    kingdom: Kingdom::Plant,
    role: Role::Producer,
    form: Form::Canopy,
    dispersal: Dispersal::Animal,
    grouping: Grouping::Solitary,
    size_m: [10., 30.],
    // A treant shepherds a whole old forest.
    territory_km2: 6_000.,
    rarity: Rarity::Rare,
    traits: &[Waking, Hardwood],
    species: &[
        Known {
            name: "treant",
            group: None,
            ground: &[Families(&[Wooded])],
            traits: &[],
        },
        Known {
            name: "greenwood",
            group: None,
            ground: &[Near(SupportKind::Greenwood, 5_000.)],
            traits: &[Rootsworn],
        },
    ],
};
/// A root shaped like a person that screams when pulled, prized by healers.
pub const MANDRAKE: Entry = Entry {
    name: "mandrake",
    kingdom: Kingdom::Plant,
    role: Role::Producer,
    form: Form::Herb,
    dispersal: Dispersal::Animal,
    grouping: Grouping::Solitary,
    size_m: [0.2, 0.6],
    territory_km2: 1.,
    rarity: Rarity::Common,
    traits: &[Shrieking, Medicinal, Toxic],
    species: &[Known {
        name: "mandrake",
        group: None,
        ground: &[Families(&[Open, Wooded, Dry]), Winter(-6., 20.)],
        traits: &[],
    }],
};
/// Mushrooms taller than trees that glow in the dark.
pub const GLOWCAP: Entry = Entry {
    name: "glowcap",
    kingdom: Kingdom::Fungus,
    role: Role::Decomposer,
    form: Form::Stalk,
    dispersal: Dispersal::Spores,
    grouping: Grouping::Clonal,
    size_m: [4., 20.],
    territory_km2: 5.,
    rarity: Rarity::Uncommon,
    traits: &[Giant, Luminous, SporeCloud],
    species: &[Known {
        name: "glowcap",
        group: None,
        ground: &[Families(&[Fungal, Wet, Wooded])],
        traits: &[],
    }],
};
/// Every creature of the bestiary.
pub const BESTIARY: &[Entry] = &[
    DRAGON,
    GRYPHON,
    GIANT_SPIDER,
    SEA_SERPENT,
    UNICORN,
    TREANT,
    MANDRAKE,
    GLOWCAP,
];
