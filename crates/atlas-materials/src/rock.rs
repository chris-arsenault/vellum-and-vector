//! The bedrock kinds: strength, jointing, bedding, solubility, porosity, quartz, bases
//! and magic affinities, kept in a stable code order for the soils each rock weathers into.
use crate::Craft;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Rock {
    Strata,
    Shale,
    Sandstone,
    Limestone,
    SaltBed,
    Slate,
    Schist,
    Marble,
    Quartzite,
    Gneiss,
    Granite,
    Basalt,
    Tuff,
    Impactite,
    Veinrock,
    Sinter,
    Corefall,
    Rimerot,
    AuroraCrystal,
    Crushstone,
    Rootstone,
    Tufa,
    SaltGlass,
    KeptStone,
    Tornstone,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Sedimentary,
    Igneous,
    Metamorphic,
    /// Rock broken and remade by magic.
    Broken,
}
/// One rock of [`ROCKS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RockFacts {
    #[serde(flatten)]
    pub entry: Entry<Rock>,
    pub family: Family,
    /// What the rock becomes when heat and pressure remake it.
    pub under_heat: Option<Rock>,
    /// Strength against wear: 1,000 is ordinary bedded rock, 250 loose ground and
    /// 4,000 the hardest.
    pub resistance: f64,
    /// How cracked the rock is, nought to one.
    pub jointing: f64,
    /// How strongly layered, nought to one.
    pub bedding: f64,
    /// How readily water dissolves it, nought to one.
    pub solubility: f64,
    /// Share of open space in it, nought to one.
    pub porosity: f64,
    /// Share of the rock that is quartz or silica, which weather does not break down: it
    /// stays in the soil as sand.
    pub quartz: f64,
    /// Calcium, magnesium and potassium the rock gives up as it weathers: the nutrients
    /// its soil begins with, nought to one.
    pub bases: f64,
    /// Salt the rock gives the soil on it, nought to one: a salt bed at the surface is
    /// salt itself.
    pub salt: f64,
    /// The craft that makes this rock, for rocks no crust forms by itself.
    pub made_by: Option<Craft>,
}
use Family::{Broken, Igneous, Metamorphic, Sedimentary};
use Rock::*;
const fn rock(rock: Rock, name: &'static str, family: Family) -> RockFacts {
    RockFacts {
        entry: Entry::new(rock, name),
        family,
        under_heat: None,
        resistance: 1_000.,
        jointing: 0.,
        bedding: 0.,
        solubility: 0.,
        porosity: 0.,
        quartz: 0.,
        bases: 0.,
        salt: 0.,
        made_by: None,
    }
}
impl RockFacts {
    const fn heats_to(self, rock: Rock) -> Self {
        Self {
            under_heat: Some(rock),
            ..self
        }
    }
    /// Resistance, jointing, bedding, solubility and porosity, as the historical
    /// catalogue lists them.
    const fn wears(self, [resistance, jointing, bedding, solubility, porosity]: [f64; 5]) -> Self {
        Self {
            resistance,
            jointing,
            bedding,
            solubility,
            porosity,
            ..self
        }
    }
    const fn minerals(self, quartz: f64, bases: f64) -> Self {
        Self {
            quartz,
            bases,
            ..self
        }
    }
    const fn salt(self, salt: f64) -> Self {
        Self { salt, ..self }
    }
    const fn made_by(self, craft: Craft) -> Self {
        Self {
            made_by: Some(craft),
            ..self
        }
    }
}
/// The catalogue, in the order of [`Rock`]. Quartz and bases follow each rock's
/// minerals: sandstone, quartzite and granite are quartz-rich and poor; limestone,
/// marble and basalt carry calcium and magnesium and no quartz; shale and slate sit
/// between. Magic rocks take the character their lore gives them: Greenwood's rootstone
/// is the richest ground there is, Aurora's crystal and Salt's glass the poorest.
pub static ROCKS: Catalogue<RockFacts> = Catalogue {
    id: "rock",
    name: "Rocks",
    about: "The bedrock kinds and the mineral facts that decide the soil each weathers into.",
    items: &FACTS,
};
const FACTS: [RockFacts; 25] = [
    rock(Strata, "Bedded strata", Sedimentary)
        .heats_to(Schist)
        .wears([1000., 0.3, 0.8, 0.3, 0.5])
        .minerals(0.45, 0.5),
    rock(Shale, "Shale", Sedimentary)
        .heats_to(Slate)
        .wears([600., 0.3, 0.9, 0.05, 0.2])
        .minerals(0.2, 0.55),
    rock(Sandstone, "Sandstone", Sedimentary)
        .heats_to(Quartzite)
        .wears([1100., 0.4, 0.8, 0.05, 0.6])
        .minerals(0.85, 0.15),
    rock(Limestone, "Limestone", Sedimentary)
        .heats_to(Marble)
        .wears([1200., 0.5, 0.85, 0.9, 0.5])
        .minerals(0.05, 0.9),
    rock(SaltBed, "Salt bed", Sedimentary)
        .wears([350., 0.1, 0.9, 1.0, 0.1])
        .minerals(0., 0.2)
        .salt(0.6),
    rock(Slate, "Slate", Metamorphic)
        .heats_to(Schist)
        .wears([1300., 0.45, 0.3, 0., 0.1])
        .minerals(0.25, 0.45),
    rock(Schist, "Schist", Metamorphic)
        .heats_to(Gneiss)
        .wears([1500., 0.5, 0.2, 0.05, 0.15])
        .minerals(0.35, 0.45),
    rock(Marble, "Marble", Metamorphic)
        .wears([1600., 0.35, 0.1, 0.6, 0.1])
        .minerals(0.02, 0.85),
    rock(Quartzite, "Quartzite", Metamorphic)
        .wears([3500., 0.35, 0.3, 0., 0.05])
        .minerals(0.95, 0.05),
    rock(Gneiss, "Gneiss", Metamorphic)
        .wears([2200., 0.2, 0.05, 0., 0.1])
        .minerals(0.45, 0.4),
    rock(Granite, "Granite", Igneous)
        .wears([2400., 0.3, 0., 0., 0.05])
        .minerals(0.6, 0.35),
    rock(Basalt, "Basalt", Igneous)
        .wears([2600., 0.6, 0.4, 0., 0.35])
        .minerals(0.02, 0.9),
    rock(Tuff, "Tuff", Igneous)
        .heats_to(Schist)
        .wears([800., 0.5, 0.7, 0.05, 0.6])
        .minerals(0.1, 0.75),
    rock(Impactite, "Impactite", Igneous)
        .wears([2000., 0.7, 0., 0., 0.2])
        .minerals(0.4, 0.4),
    rock(Veinrock, "Veinrock", Metamorphic)
        .wears([3200., 0.25, 0., 0., 0.05])
        .minerals(0.7, 0.2),
    rock(Sinter, "Sinter", Sedimentary)
        .wears([2800., 0.15, 0.5, 0., 0.])
        .minerals(0.9, 0.1)
        .made_by(Craft::Fire),
    rock(Corefall, "Corefall", Broken)
        .wears([700., 0.6, 0.1, 0., 0.7])
        .minerals(0.2, 0.8)
        .made_by(Craft::Fire),
    rock(Rimerot, "Rimerot", Broken)
        .wears([300., 0.9, 0., 0.2, 0.7])
        .minerals(0.3, 0.3)
        .made_by(Craft::Aurora),
    rock(AuroraCrystal, "Aurora crystal", Igneous)
        .wears([3800., 0.1, 0., 0., 0.])
        .minerals(0.9, 0.05)
        .made_by(Craft::Aurora),
    rock(Crushstone, "Crushstone", Broken)
        .wears([450., 0.95, 0., 0.05, 0.6])
        .minerals(0.4, 0.4)
        .made_by(Craft::Pressure),
    rock(Rootstone, "Rootstone", Broken)
        .wears([800., 0.7, 0.1, 0.3, 0.8])
        .minerals(0.1, 0.95)
        .made_by(Craft::Greenwood),
    rock(Tufa, "Spring tufa", Sedimentary)
        .wears([700., 0.4, 0.6, 0.7, 0.8])
        .minerals(0.02, 0.85),
    rock(SaltGlass, "Salt glass", Igneous)
        .wears([3000., 0.4, 0.1, 0.1, 0.])
        .minerals(0.5, 0.1)
        .salt(0.5)
        .made_by(Craft::Salt),
    rock(KeptStone, "Kept stone", Metamorphic)
        .wears([3000., 0.1, 0.1, 0., 0.05])
        .minerals(0.3, 0.5)
        .made_by(Craft::Hallowed),
    rock(Tornstone, "Tornstone", Broken)
        .wears([900., 0.9, 0., 0.1, 0.5])
        .minerals(0.3, 0.4)
        .made_by(Craft::Veil),
];
/// Strength of the softest rock that still stands as rock and of the rock past which
/// nothing is harder to wear, as the historical catalogue's `hardness_of` reads them;
/// and the strength of ordinary bedded rock (its `BASELINE_ROCK`).
const SOFT: f64 = 600.;
const HARD: f64 = 2_600.;
const ORDINARY_RESISTANCE: f64 = 1_000.;
/// How fast massive, uncracked rock weathers against rock cracked through.
const MASSIVE: f64 = 0.6;
/// How fast pure quartz weathers against rock with none: it only breaks to grains.
const QUARTZ_WEATHERS: f64 = 0.4;
/// The share of a wholly soluble rock that water carries off as it weathers.
const DISSOLVED: f64 = 0.9;
/// The texture of the soil of a rock with no quartz, and of pure quartz.
const CLAYEY: f64 = 0.1;
const SANDY: f64 = 0.95;
/// The share of outcrops of the softest rock that still stand bare.
const SOFT_SHOWS: f64 = 0.25;
/// What pores, cracks and solution channels each give a rock's permeability when the
/// rock is wholly of that kind: open pores pass water freely, cracks less, and a rock
/// that dissolves opens caves.
const THROUGH_PORES: f64 = 0.5;
const THROUGH_CRACKS: f64 = 0.3;
const THROUGH_CHANNELS: f64 = 0.4;

impl Rock {
    pub const ALL: [Self; 25] = [
        Strata,
        Shale,
        Sandstone,
        Limestone,
        SaltBed,
        Slate,
        Schist,
        Marble,
        Quartzite,
        Gneiss,
        Granite,
        Basalt,
        Tuff,
        Impactite,
        Veinrock,
        Sinter,
        Corefall,
        Rimerot,
        AuroraCrystal,
        Crushstone,
        Rootstone,
        Tufa,
        SaltGlass,
        KeptStone,
        Tornstone,
    ];
}
impl CatalogueKey for Rock {
    type Item = RockFacts;
    fn catalogue() -> &'static Catalogue<RockFacts> {
        &ROCKS
    }
}
impl Closed for Rock {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for RockFacts {
    type Key = Rock;
    fn entry(&self) -> &Entry<Rock> {
        &self.entry
    }
}
impl RockFacts {
    /// How hard the rock stands against wear, nought for shale to one for basalt and
    /// harder, from its strength (the historical catalogue's own scale).
    pub fn hardness(&self) -> f64 {
        ((self.resistance - SOFT) / (HARD - SOFT)).clamp(0., 1.)
    }
    /// How fast the rock breaks down into soil, one for ordinary bedded strata. Weak
    /// rock falls apart faster, as the square root of its weakness; cracks let water in,
    /// so a fully jointed rock weathers twice and a third as fast as a massive one; and
    /// every mineral but quartz rots to clay, so pure quartz weathers at two fifths the
    /// pace of rock with none. Basalt outpaces granite though both are strong.
    pub fn weathering(&self) -> f64 {
        let raw = |f: &RockFacts| {
            (ORDINARY_RESISTANCE / f.resistance).sqrt()
                * (MASSIVE + (1. - MASSIVE) * 2. * f.jointing)
                * (QUARTZ_WEATHERS + (1. - QUARTZ_WEATHERS) * (1. - f.quartz))
        };
        raw(self) / raw(Strata.item())
    }
    /// The share of weathered rock left behind as soil: what water dissolves is carried
    /// away, nine tenths of it from a rock that dissolves wholly, so limestone and marble
    /// keep thin soils however fast they weather.
    pub fn residue(&self) -> f64 {
        1. - DISSOLVED * self.solubility
    }
    /// The texture of the soil the rock weathers into, nought clay to one sand: quartz
    /// stays as sand grains and the other minerals become clay, though even a quartz-free
    /// rock leaves some silt and pure quartz some fines.
    pub fn weathered_texture(&self) -> f64 {
        (CLAYEY + (SANDY - CLAYEY) * self.quartz).clamp(0., 1.)
    }
    /// The chance an outcrop of the rock stands bare: hard rock stands out of the ground
    /// it weathers from, while soft beds crumble into soil and show only in a quarter of
    /// their outcrops, in stream cuts and scarps.
    pub fn exposure(&self) -> f64 {
        SOFT_SHOWS + (1. - SOFT_SHOWS) * self.hardness()
    }
    /// How fast Fire's warmth carries through the rock, one for ordinary bedded strata:
    /// heat rises along a rock's cracks (docs/lore/magic/fire.md), so it runs fastest
    /// through jointed lava and slowest through massive gneiss; a fully jointed rock
    /// carries it at most twice as fast as uncracked rock.
    pub fn carries_fire(&self) -> f64 {
        let raw = |f: &RockFacts| 1. + f.jointing * 2.;
        raw(self) / raw(Strata.item())
    }
    /// How readily water passes through the rock, nought to one: through its pores,
    /// its cracks and, in soluble rock, the channels water opens.
    pub fn permeability(&self) -> f64 {
        (THROUGH_PORES * self.porosity
            + THROUGH_CRACKS * self.jointing
            + THROUGH_CHANNELS * self.solubility)
            .clamp(0., 1.)
    }
    /// Layered caprock overhang and headward-undercutting habit (`0..=1`) when `self`
    /// overlies `under_bed`: driven by coherent bedded strata (`bedding`) over a weaker bed,
    /// including intrinsic shale/parting interbeds within thickly bedded sedimentary units.
    /// Zero in uniform massive crystalline rock.
    pub fn caprock_undercutting(&self, under_bed: &Self) -> f64 {
        let contact_step = ((self.resistance - under_bed.resistance).max(0.)
            / self.resistance.max(1.))
        .clamp(0., 1.);
        let interbed_step = 0.45 * self.bedding.powi(3) * (0.35 + 0.65 * self.hardness());
        let strength_step = contact_step.max(interbed_step);
        let shelf_coherence = (0.15 + 0.85 * self.bedding)
            * (0.4 + 0.6 * (self.resistance / ORDINARY_RESISTANCE).min(2.0) * 0.5);
        (1.8 * strength_step * shelf_coherence).clamp(0., 1.)
    }
    /// Monolithic, unbedded cliff integrity (`0..=1`): highest in massive crystalline rock
    /// (`Granite`, `Gneiss`, `Quartzite`) that holds sheer walls without sapping overhangs.
    pub fn massive_cliff_habit(&self) -> f64 {
        (self.hardness()
            * (1. - 0.75 * self.bedding)
            * (1. - 0.45 * self.jointing)
            * (1. - 0.60 * self.solubility))
            .clamp(0., 1.)
    }
    /// Fracture- and joint-guided slot incision habit (`0..=1`): highest where strong rock
    /// is cut by pervasive cooling or tectonic joints above ordinary massive block jointing
    /// (`Basalt`, `Impactite`).
    pub fn fracture_slot_habit(&self) -> f64 {
        let pervasive_joints = ((self.jointing - 0.24).max(0.) / 0.56).clamp(0., 1.);
        (pervasive_joints * (0.30 + 0.70 * self.hardness())).clamp(0., 1.)
    }
    /// Carbonate dissolution and tufa/travertine rimstone dam habit (`0..=1`): driven by
    /// non-halite base-rich solubility (`Limestone`, `Tufa`, `Marble`).
    pub fn travertine_habit(&self) -> f64 {
        (self.solubility * self.bases * (1. - self.salt)).clamp(0., 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_keeps_the_contract() {
        assert_eq!(atlas_catalogue::check_closed::<Rock>(), Ok(()));
        assert!(
            (Strata.item().weathering() - 1.).abs() < 0.01,
            "{}",
            Strata.item().weathering()
        );
    }
    /// The facts point the way their rocks behave.
    #[test]
    fn rocks_weather_as_their_minerals_say() {
        let r = |rock: Rock| rock.item();
        assert!(r(Quartzite).hardness() > r(Shale).hardness());
        assert!(r(Basalt).weathering() > r(Granite).weathering());
        assert!(r(Sandstone).weathered_texture() > r(Shale).weathered_texture());
        assert!(r(Basalt).bases > r(Granite).bases);
        assert!(r(Limestone).residue() < r(Sandstone).residue());
        assert!(r(Limestone).permeability() > r(Shale).permeability());
        assert!(r(Quartzite).exposure() > r(Shale).exposure());
        assert!(r(Basalt).carries_fire() > r(Gneiss).carries_fire());
        assert!((r(Strata).carries_fire() - 1.).abs() < 1e-9);
        assert!(
            r(Sandstone).caprock_undercutting(r(Shale))
                > r(Granite).caprock_undercutting(r(Granite)) + 0.35
        );
        assert!(r(Granite).massive_cliff_habit() > r(Sandstone).massive_cliff_habit() + 0.3);
        assert!(r(Basalt).fracture_slot_habit() > r(Shale).fracture_slot_habit() + 0.35);
        assert!(r(Limestone).travertine_habit() > 0.6 && r(Granite).travertine_habit() == 0.);
    }
    #[test]
    fn every_craft_makes_a_rock_of_its_own() {
        for m in Craft::ALL {
            assert!(ROCKS.iter().any(|r| r.made_by == Some(m)), "{m:?}");
        }
    }
}
