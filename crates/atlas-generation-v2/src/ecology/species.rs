//! Biogeography: the world's own living things, kept as one tree. A lineage is a kind
//! a reader learns once (one world's hounds, its great trees); it holds a species on
//! each kind of ground it lives on, groups for populations long apart, and forms of a
//! species for the climates it spans. Where the lineages arose and how far they spread
//! is the work of [`super::lineages`]. A lineage is composed from independent choices:
//! its body plan, how it feeds, how it spreads, how it lives with its own kind and a few
//! traits of its body, weighted by the style of the arena it arose in; each species adds
//! the habits and traits its own ground calls for. Living things are named at
//! publication from the speech of the land they arose in.
use super::lineages::{Grounding, Pool};
use super::*;
use crate::chance::ticket;
use crate::geography::Upstream;
use crate::hydrology::StationGrid;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kingdom {
    Plant,
    Fungus,
    Animal,
    Microbe,
}
/// What a species does in its community.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    Producer,
    Symbiont,
    Decomposer,
    Parasite,
    Grazer,
    Browser,
    Fungivore,
    Predator,
    Scavenger,
    Filter,
}
/// A species' body plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Form {
    Canopy,
    Shrub,
    Herb,
    Grass,
    Mat,
    Emergent,
    Aquatic,
    Network,
    Stalk,
    Shelf,
    Crust,
    Walker,
    Burrower,
    Climber,
    Flyer,
    Swimmer,
    Wader,
    Bloom,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Leaf {
    Evergreen,
    Deciduous,
    Needle,
    Succulent,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Dispersal {
    Spores,
    Wind,
    Animal,
    Water,
    Flight,
    Land,
    Swim,
}
impl Dispersal {
    /// Metres of open water a lineage crosses by this means.
    pub(super) fn reach_m(self) -> f64 {
        match self {
            Self::Spores => 1_500_000.,
            Self::Flight => 600_000.,
            Self::Water => 300_000.,
            Self::Wind => 200_000.,
            Self::Animal => 100_000.,
            Self::Land => 20_000.,
            Self::Swim => 0.,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Grouping {
    Solitary,
    Clonal,
    Territorial,
    Herd,
    Colony,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Season {
    Resident,
    Migratory,
    Nomadic,
}
/// A trait a species may carry. Each trait owns when it can arise and what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trait {
    Giant,
    Luminous,
    FireHardy,
    FrostHardy,
    SaltTolerant,
    Armoured,
    Venomous,
    Toxic,
    NitrogenFixing,
    MineralAccumulating,
    SporeCloud,
    Hardwood,
    Edible,
    Medicinal,
    Emberborn,
    Rimebound,
    Fogdrinker,
    Rootsworn,
    Brinebound,
    /// Breathes out its element: fire, frost, acid or lightning, by its species' other
    /// traits.
    Breath,
    /// Spins webs that snare what walks into them.
    Webbing,
    /// Screams when pulled up or disturbed, harming those who hear it.
    Shrieking,
    /// A plant that walks and wakes.
    Waking,
    /// Its horn, blood or flesh heals.
    Healing,
    /// Gathers treasure into its lair.
    Hoarding,
}
/// The conditions a species lives under.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tolerance {
    pub winter_min_c: f64,
    pub summer_max_c: f64,
    pub water: [f64; 2],
    pub salinity_max: f64,
    pub wet: bool,
}
/// Broad kinds of regime a species can live in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Family {
    Wooded,
    Open,
    Dry,
    Cold,
    Wet,
    Fungal,
    Saline,
    Shallows,
    Ocean,
    Fresh,
}
impl Family {
    pub fn of(h: Habitat) -> Self {
        use Habitat::*;
        match h {
            RainForest | SeasonalForest | NeedleleafForest | Swamp | EmberGrove | RimeForest
            | MossForest | Deepwood => Self::Wooded,
            Woodland | Grassland | CoastalHeath | FogHeath | WellMeadow | ThawMeadow
            | BarrowHeath => Self::Open,
            Scrub | Desert => Self::Dry,
            Tundra | Alpine | GlowLichenBarrens => Self::Cold,
            Marsh | Fen | Bog | WendingFen => Self::Wet,
            FungalForest | FungalMire => Self::Fungal,
            SaltMarsh | SaltPan | GlassFlat => Self::Saline,
            Shallows => Self::Shallows,
            Shelf | DeepSea => Self::Ocean,
            LakeWater => Self::Fresh,
        }
    }
}
/// A rank in the tree of living things. A lineage is a kind every reader learns once,
/// such as dragons or one world's hounds; a group gathers some of its species; a
/// species lives on its own ground; a form is a species' regional or climatic variety.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Rank {
    Lineage,
    Group,
    Species,
    Form,
}
/// The climate a form is suited to, by its winters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Climate {
    Polar,
    Cold,
    Temperate,
    Warm,
    Tropical,
}
impl Climate {
    pub fn of_winter(winter_c: f64) -> Self {
        match winter_c {
            w if w < -18. => Self::Polar,
            w if w < -4. => Self::Cold,
            w if w < 8. => Self::Temperate,
            w if w < 18. => Self::Warm,
            _ => Self::Tropical,
        }
    }
}
/// What tells a taxon apart from its kin, which its name is made from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "value")]
pub enum Epithet {
    /// Named in the speech of the land it arose in.
    Speech,
    /// The species of its lineage on one kind of ground.
    Ground(Family),
    /// A population long apart, named in the speech of its own land.
    Isolate,
    /// The variety of a species suited to a climate.
    Climate(Climate),
    /// A name every reader knows: dragon, gold, gryphon.
    Known(String),
}
/// A landscape distinctive enough to hold living things found nowhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Distinct {
    /// Land standing apart across wide water.
    Island,
    /// Ground a magical craft has made its own.
    Crafted,
    /// Country where fungi rise above everything else.
    Fungal,
    /// Salt marsh, pan and glass.
    Salt,
    /// High ground standing above the land around it.
    Heights,
    /// The heart of a great desert.
    Desert,
    /// A great wetland.
    Wetland,
}
/// A lineage that belongs to one distinctive landscape.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub lineage: Id,
    pub place: Distinct,
    /// The landscape it belongs to, shared by the signatures of one place.
    pub landscape: Id,
    pub at: Point,
}
/// One node in the tree of living things.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Taxon {
    pub id: Id,
    pub parent: Option<Id>,
    pub rank: Rank,
    pub kingdom: Kingdom,
    pub epithet: Epithet,
    /// A word for its kind: hound, tree, cap.
    pub descriptor: String,
    /// Where it arose, for the speech it is named in.
    pub origin: Point,
    #[serde(default)]
    pub voice: Option<crate::languages::Voice>,
}
/// How a creature of rare standing is counted: the square kilometres one of its kind
/// holds, and the share of the territories its ground offers that its kind fills.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Counted {
    pub territory_km2: f64,
    pub occupancy: f64,
}
impl Counted {
    /// The territories `ground_km2` of its ground has room for: one for each territory's
    /// worth, and one where half a territory's worth is all there is.
    pub fn room(&self, ground_km2: f64) -> usize {
        let room = ground_km2 / self.territory_km2;
        if room >= 0.5 {
            room.round().max(1.) as usize
        } else {
            0
        }
    }
}
/// A living kind placed on the land: a species, or one form of a species that has them.
/// Its place in the tree of living things is the taxon of the same id.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Species {
    pub id: Id,
    /// The lineage it belongs to: species of one lineage are related.
    pub lineage: Id,
    /// The winters its form keeps to, when its species has several forms.
    #[serde(default)]
    pub band: Option<[f64; 2]>,
    pub kingdom: Kingdom,
    pub role: Role,
    pub form: Form,
    pub leaf: Option<Leaf>,
    pub dispersal: Dispersal,
    pub grouping: Grouping,
    pub season: Season,
    /// Height of a plant or fungus, length of an animal, in metres.
    pub size_m: f64,
    pub traits: Vec<Trait>,
    pub tolerance: Tolerance,
    pub families: Vec<Family>,
    /// The arenas it lives in.
    pub arenas: Vec<u16>,
    /// How common it is where it lives, from one for the everyday down toward nought
    /// for a creature met once in a lifetime.
    pub abundance: f64,
    /// For a creature of rare standing, how it is counted one by one.
    #[serde(default)]
    pub counted: Option<Counted>,
    /// Where its species arose, for the speech it is named in.
    pub origin: Point,
    /// The speech of the land its lineage arose in, which names it on every map.
    #[serde(default)]
    pub voice: Option<crate::languages::Voice>,
    pub pinned: bool,
}
impl Species {
    pub fn has(&self, t: Trait) -> bool {
        self.traits.contains(&t)
    }
    /// Whether the species can live on a site of regime `h`.
    pub(super) fn lives(&self, h: Habitat, air: &Atmosphere, salinity: f64, water: f64) -> bool {
        let t = &self.tolerance;
        let aquatic = h.aquatic();
        let banded = self
            .band
            .is_none_or(|[low, high]| (low..high).contains(&air.winter_c()));
        self.families.contains(&Family::of(h))
            && (aquatic
                || banded
                    && air.winter_c() >= t.winter_min_c
                    && air.summer_c() <= t.summer_max_c
                    && (t.water[0]..=t.water[1]).contains(&water)
                    && salinity <= t.salinity_max)
    }
    /// A word for its kind, for its name.
    pub fn descriptor(&self) -> &'static str {
        descriptor(self.kingdom, self.form, self.role)
    }
}
/// A word for a kind of living thing.
pub(super) fn descriptor(kingdom: Kingdom, form: Form, role: Role) -> &'static str {
    match (kingdom, form, role) {
        (Kingdom::Plant, Form::Canopy, _) => "tree",
        (Kingdom::Plant, Form::Shrub, _) => "bush",
        (Kingdom::Plant, Form::Grass, _) => "grass",
        (Kingdom::Plant, Form::Herb, _) => "wort",
        (Kingdom::Plant, Form::Mat, _) => "moss",
        (Kingdom::Plant, Form::Emergent, _) => "reed",
        (Kingdom::Plant, _, _) => "weed",
        (Kingdom::Fungus, Form::Stalk, _) => "cap",
        (Kingdom::Fungus, Form::Shelf, _) => "bracket",
        (Kingdom::Fungus, Form::Crust | Form::Mat, _) => "lichen",
        (Kingdom::Fungus, _, _) => "mould",
        (Kingdom::Microbe, Form::Bloom, _) => "bloom",
        (Kingdom::Microbe, _, _) => "crust",
        (Kingdom::Animal, Form::Flyer, _) => "wing",
        (Kingdom::Animal, Form::Swimmer, Role::Filter) => "shell",
        (Kingdom::Animal, Form::Swimmer, _) => "fin",
        (Kingdom::Animal, _, Role::Grazer) => "grazer",
        (Kingdom::Animal, _, Role::Browser) => "browser",
        (Kingdom::Animal, _, Role::Fungivore) => "snuffler",
        (Kingdom::Animal, _, Role::Scavenger) => "carrion-eater",
        (Kingdom::Animal, _, Role::Filter) => "sifter",
        (Kingdom::Animal, _, _) => "hunter",
    }
}
/// How the living things of an arena lean: toward giant or ordinary forms, fungi,
/// light, armour.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub exaggeration: f64,
    pub fungal: f64,
    pub luminous: f64,
    pub armour: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArenaKind {
    Land,
    Sea,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Arena {
    pub id: Id,
    pub kind: ArenaKind,
    pub stations: usize,
    pub style: Style,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BiotaControls {
    /// How many lineages the world's communities hold.
    pub diversity: f64,
    /// How readily a population long apart becomes species of its own.
    pub endemism: f64,
    /// How far lineages carry across water.
    pub connectivity: f64,
    /// How far forms lean from the ordinary: giants, light, armour.
    pub exaggeration: f64,
    /// How prominent fungi are.
    pub fungi: f64,
    /// How much the world holds the creatures every reader expects, from a strange
    /// world of its own kinds at nought to the bestiary's at one.
    pub familiar: f64,
    /// Bestiary creatures an author wants in the world, by name.
    pub include: Vec<String>,
    /// Bestiary creatures an author keeps out of it.
    pub exclude: Vec<String>,
    /// Species an author asks for near a place, with any form and traits they name.
    pub requests: Vec<SpeciesRequest>,
}
impl Default for BiotaControls {
    fn default() -> Self {
        Self {
            diversity: 0.5,
            endemism: 0.5,
            connectivity: 0.5,
            exaggeration: 0.45,
            fungi: 0.5,
            familiar: 0.6,
            include: vec![],
            exclude: vec![],
            requests: vec![],
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeciesRequest {
    pub id: Id,
    pub near: Point,
    pub kingdom: Kingdom,
    pub form: Option<Form>,
    #[serde(default)]
    pub traits: Vec<Trait>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Biota {
    /// The tree of living things: lineages, groups, species and forms.
    pub taxa: Vec<Taxon>,
    /// The living kinds placed on the land, each a leaf of the tree.
    pub species: Vec<Species>,
    /// The lineages that belong to one distinctive landscape.
    #[serde(default)]
    pub signatures: Vec<Signature>,
    pub arenas: Vec<Arena>,
    grid: Option<StationGrid>,
    /// Each station's arena, one past its index; nought where it has none.
    arena: Vec<u16>,
    /// The stations of the living kinds whose ground is narrower than their regimes:
    /// a dragon's high fire country, a creature of one island.
    #[serde(default)]
    haunts: BTreeMap<Id, Vec<u32>>,
}
impl Biota {
    /// Whether station `i` lies in the ground `sp` keeps to, where it keeps to less than
    /// its regimes.
    pub fn holds(&self, sp: &Species, i: usize) -> bool {
        self.haunts
            .get(&sp.id)
            .is_none_or(|h| h.binary_search(&(i as u32)).is_ok())
    }
    /// A refined map lives with its parent's living things: it reads which of the
    /// parent's arenas and haunts each of its stations lies in. Landscapes too small for
    /// the parent to see hold signature species of their own.
    fn refined(parent: &Self, g: &Grounding<'_, '_>) -> Result<Self, String> {
        let s = g.s;
        let land = s.land;
        let arena: Vec<u16> = (0..land.len())
            .map(|i| {
                if !land.active[i] {
                    return 0;
                }
                parent.arena_near(s.point(i)).map_or(0, |a| a + 1)
            })
            .collect();
        let mut out = Self {
            taxa: parent.taxa.clone(),
            species: parent.species.clone(),
            signatures: parent.signatures.clone(),
            arenas: parent.arenas.clone(),
            grid: Some(land.grid),
            arena,
            haunts: Self::haunts_of(parent, s),
        };
        let marked: BTreeMap<Id, Distinct> = out
            .signatures
            .iter()
            .map(|g| (g.lineage, g.place))
            .collect();
        let mut held = vec![0u8; land.len()];
        for sp in &out.species {
            let Some(&place) = marked.get(&sp.lineage) else {
                continue;
            };
            for &i in out.haunts.get(&sp.id).into_iter().flatten() {
                held[i as usize] |= 1 << place as u8;
            }
        }
        let mut pool = Pool::new(g);
        pool.arenas(None)?;
        pool.signatures(&held);
        // Its new living kinds live in the parent's arenas their ground lies in.
        for mut sp in pool.species {
            let mut arenas: Vec<u16> = pool
                .haunts
                .get(&sp.id)
                .into_iter()
                .flatten()
                .filter_map(|&i| out.arena_at(i as usize))
                .collect();
            arenas.sort_unstable();
            arenas.dedup();
            sp.arenas = arenas;
            out.species.push(sp);
        }
        out.taxa.extend(pool.taxa);
        out.signatures.extend(pool.signatures);
        out.haunts.extend(pool.haunts);
        Ok(out)
    }
    /// Give each living thing without one the speech of the old family that first spoke
    /// over the land it arose in, and each living kind its lineage's.
    fn voice(&mut self, families: Option<&crate::languages::LanguageFamilies>) {
        let Some(families) = families else {
            return;
        };
        for t in self.taxa.iter_mut().filter(|t| t.voice.is_none()) {
            t.voice = families.first_at(t.origin).map(|f| f.voice.clone());
        }
        let voices: BTreeMap<Id, _> = self.taxa.iter().map(|t| (t.id, t.voice.clone())).collect();
        for sp in self.species.iter_mut().filter(|sp| sp.voice.is_none()) {
            sp.voice = voices.get(&sp.lineage).cloned().flatten();
        }
    }
    /// The haunts of `parent` read on this map's stations: each station keeps the
    /// haunts of the parent's station it lies nearest.
    fn haunts_of(parent: &Self, s: &Stations<'_>) -> BTreeMap<Id, Vec<u32>> {
        let land = s.land;
        let near: Vec<Option<u32>> = (0..land.len())
            .map(|i| {
                let c = parent.grid.as_ref()?.around(s.point(i))?;
                c.iter()
                    .copied()
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(j, _)| j as u32)
            })
            .collect();
        parent
            .haunts
            .iter()
            .map(|(id, cells)| {
                let held: Vec<u32> = (0..land.len() as u32)
                    .filter(|&i| {
                        land.active[i as usize]
                            && near[i as usize].is_some_and(|j| cells.binary_search(&j).is_ok())
                    })
                    .collect();
                (*id, held)
            })
            .collect()
    }
    /// The arena of station `i`.
    pub fn arena_at(&self, i: usize) -> Option<u16> {
        self.arena.get(i).copied().filter(|&a| a > 0).map(|a| a - 1)
    }
    /// The arena at `p`, read on this pool's own stations.
    pub fn arena_near(&self, p: Point) -> Option<u16> {
        let c = self.grid.as_ref()?.around(p)?;
        let (i, _) = c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        self.arena_at(i)
    }
    pub fn species_of(&self, id: Id) -> Option<&Species> {
        self.species.iter().find(|s| s.id == id)
    }
    /// Whether a living kind keeps to narrower ground than its regimes.
    pub fn narrowed(&self, id: Id) -> bool {
        self.haunts.contains_key(&id)
    }
    /// Whether a lineage is one of the bestiary's creatures.
    pub fn is_known(&self, lineage: Id) -> bool {
        self.taxon(lineage)
            .is_some_and(|t| matches!(t.epithet, Epithet::Known(_)))
    }
    pub fn taxon(&self, id: Id) -> Option<&Taxon> {
        self.taxa.iter().find(|t| t.id == id)
    }
    /// The taxon `id` and its ancestors, its lineage first.
    pub fn chain(&self, id: Id) -> Vec<&Taxon> {
        let mut out = vec![];
        let mut at = self.taxon(id);
        while let Some(t) = at {
            out.push(t);
            at = t.parent.and_then(|p| self.taxon(p));
        }
        out.reverse();
        out
    }
    /// Species are not places; they appear on the map in the places they live.
    pub fn features(&self) -> Vec<ProcessFeature> {
        vec![]
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &BiotaControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[
            c.diversity,
            c.endemism,
            c.connectivity,
            c.exaggeration,
            c.fungi,
            c.familiar,
        ])?;
        let soils = up.get::<Soils>()?;
        let biomes = up.get::<Biomes>()?;
        let land = soils.landscape()?;
        let s = Stations::over(d.k, land, d.lineage, d.outline.clone())?;
        let sites = super::habitats::sites(d, soils, &s)?;
        let families = up.optional::<crate::languages::LanguageFamilies>()?;
        let g = Grounding {
            d,
            s: &s,
            sites: &sites,
            biomes,
            seed,
            c,
        };
        let mut out = match parent {
            Some(parent) => Self::refined(parent, &g)?,
            None => {
                let past = up.optional::<crate::past::WorldPast>()?;
                let mut pool = Pool::new(&g);
                pool.arenas(past)?;
                pool.found();
                pool.bestiary()?;
                pool.signatures(&[]);
                pool.request()?;
                Self {
                    taxa: pool.taxa,
                    species: pool.species,
                    signatures: pool.signatures,
                    arenas: pool.arenas,
                    grid: Some(land.grid),
                    arena: pool.arena,
                    haunts: pool.haunts,
                }
            }
        };
        out.voice(families);
        Ok(out)
    }
}
/// The place in a community a lineage or species fills: a role, by a kingdom with a
/// form, on a regime.
#[derive(Clone, Copy)]
pub(super) struct Niche {
    pub habitat: Habitat,
    pub kingdom: Kingdom,
    pub role: Role,
    pub form: Form,
}
/// The typical site of some stations.
pub(super) struct Typical {
    pub air: Atmosphere,
    pub water: f64,
    pub salinity: f64,
    pub station: usize,
    pub count: usize,
}
/// Independent choices, each drawn on its own among the options a niche allows,
/// weighted by the conditions it arose under and its arena's style.
pub(super) struct Choices {
    pub draw: Chance,
    pub niche: Niche,
    pub style: Style,
}
impl Choices {
    fn pick<T: Copy>(&self, key: f64, options: &[(f64, T)]) -> T {
        let weights: Vec<f64> = options.iter().map(|o| o.0).collect();
        options[ticket(self.draw.unit([key, 0.]), &weights).unwrap_or(0)].1
    }
    /// A woody plant's leaves: evergreen in warm winters, shed where seasons swing,
    /// needles in the cold, succulent where water is short.
    pub fn leaf(&self, t: &Typical) -> Option<Leaf> {
        let n = &self.niche;
        if n.kingdom != Kingdom::Plant || !matches!(n.form, Form::Canopy | Form::Shrub) {
            return None;
        }
        let a = &t.air;
        let swing = a.seasonal_range_c > 12. || a.seasonal_contrast > 0.4;
        Some(self.pick(
            1.,
            &[
                (if a.winter_c() > 10. { 3. } else { 0.6 }, Leaf::Evergreen),
                (if swing { 2.5 } else { 0.5 }, Leaf::Deciduous),
                (if a.winter_c() < -5. { 3. } else { 0.3 }, Leaf::Needle),
                (if t.water < 0.45 { 3. } else { 0.05 }, Leaf::Succulent),
            ],
        ))
    }
    pub fn dispersal(&self) -> Dispersal {
        let n = &self.niche;
        match (n.kingdom, n.form) {
            (Kingdom::Fungus | Kingdom::Microbe, _) => Dispersal::Spores,
            (Kingdom::Animal, Form::Flyer) => Dispersal::Flight,
            (Kingdom::Animal, Form::Swimmer) => Dispersal::Swim,
            (Kingdom::Animal, _) => Dispersal::Land,
            (Kingdom::Plant, _) => {
                let watery = n.habitat.wet() || n.habitat.aquatic();
                self.pick(
                    2.,
                    &[
                        (2., Dispersal::Wind),
                        (2., Dispersal::Animal),
                        (if watery { 3. } else { 0.4 }, Dispersal::Water),
                    ],
                )
            }
        }
    }
    /// How a species lives with its own kind: grazers mostly in herds, filter-feeders
    /// in colonies, flyers in colonies or territories, hunters mostly in territories.
    pub fn grouping(&self) -> Grouping {
        use Grouping::*;
        let n = &self.niche;
        match (n.kingdom, n.role, n.form) {
            (Kingdom::Animal, Role::Grazer, _) => {
                self.pick(3., &[(4., Herd), (1., Territorial), (0.6, Solitary)])
            }
            (Kingdom::Animal, Role::Filter, _) => Colony,
            (Kingdom::Animal, _, Form::Flyer) => self.pick(3., &[(2., Colony), (1., Territorial)]),
            (Kingdom::Animal, Role::Predator, _) => {
                self.pick(3., &[(3., Territorial), (2., Solitary), (0.6, Herd)])
            }
            (Kingdom::Animal, _, _) => {
                self.pick(3., &[(2., Solitary), (2., Territorial), (1., Herd)])
            }
            (_, _, Form::Network | Form::Grass | Form::Mat | Form::Emergent) => Clonal,
            _ => self.pick(3., &[(3., Solitary), (1., Clonal)]),
        }
    }
    /// Herds and colonies of strongly seasonal country may move with the seasons.
    pub fn season(&self, grouping: Grouping, t: &Typical) -> Season {
        let seasonal = t.air.seasonal_range_c > 14. || t.air.seasonal_contrast > 0.45;
        let gathers = matches!(grouping, Grouping::Herd | Grouping::Colony);
        if self.niche.kingdom != Kingdom::Animal || !gathers || !seasonal {
            return Season::Resident;
        }
        let dry = if t.water < 0.6 { 1.5 } else { 0.2 };
        self.pick(
            4.,
            &[
                (2.5, Season::Migratory),
                (1., Season::Resident),
                (dry, Season::Nomadic),
            ],
        )
    }
    /// Every trait it carries: any an author required, and each eligible one by its
    /// own chance.
    pub fn traits(&self, t: &Typical, asked: &[Trait]) -> Vec<Trait> {
        let mut traits: Vec<Trait> = asked.to_vec();
        for tr in self
            .bodily_traits()
            .into_iter()
            .chain(self.ground_traits(t))
        {
            if !traits.contains(&tr) {
                traits.push(tr);
            }
        }
        if let Some((tr, weight)) = medium(self.niche.habitat) {
            if !traits.contains(&tr) && self.draw.unit([5., f64::from(tr as u8)]) < weight {
                traits.push(tr);
            }
        }
        traits.sort();
        traits
    }
    /// The traits of its body, shared by every species of a lineage.
    pub fn bodily_traits(&self) -> Vec<Trait> {
        let n = &self.niche;
        bodily(n.kingdom, n.role, n.form, &self.style)
            .into_iter()
            .filter(|(tr, weight)| self.draw.unit([6., f64::from(*tr as u8)]) < *weight)
            .map(|(tr, _)| tr)
            .collect()
    }
    /// The traits the ground it lives on calls for: fire, frost, salt and minerals.
    pub fn ground_traits(&self, t: &Typical) -> Vec<Trait> {
        grounded(&self.niche, t)
            .into_iter()
            .filter(|(tr, weight)| self.draw.unit([7., f64::from(*tr as u8)]) < *weight)
            .map(|(tr, _)| tr)
            .collect()
    }
    pub fn size(&self, traits: &[Trait]) -> f64 {
        let n = &self.niche;
        let (low, high) = base_size(n.kingdom, n.form, n.role);
        let size = low * (high / low).powf(self.draw.unit([8., 0.]));
        if traits.contains(&Trait::Giant) {
            size * (1.8 + 2.2 * self.style.exaggeration)
        } else {
            size
        }
    }
    /// A population long apart: its size drawn again, dwarfs where little and giants
    /// under a style that leans to them, and one trait of its body gained or lost. The
    /// share its size changes by.
    pub fn apart(&self, traits: &mut Vec<Trait>) -> f64 {
        let n = &self.niche;
        let swaps = [Trait::Luminous, Trait::Armoured, Trait::Giant, Trait::Toxic];
        let t = swaps[(self.draw.unit([9., 0.]) * swaps.len() as f64) as usize % swaps.len()];
        if traits.contains(&t) {
            traits.retain(|&x| x != t);
        } else if bodily(n.kingdom, n.role, n.form, &self.style)
            .iter()
            .any(|(e, _)| *e == t)
        {
            traits.push(t);
        }
        0.55 + 0.9 * self.draw.unit([10., 0.])
            + 0.6 * self.style.exaggeration * self.draw.unit([10., 1.])
    }
    /// The conditions it bears: those it arose under, with a breadth of its own.
    pub fn tolerance(&self, t: &Typical, traits: &[Trait]) -> Tolerance {
        let breadth = 6. + 8. * self.draw.unit([12., 0.]);
        let frost = if traits.contains(&Trait::FrostHardy) {
            15.
        } else {
            0.
        };
        let salt = if traits.contains(&Trait::SaltTolerant) {
            0.5
        } else {
            0.
        };
        let h = self.niche.habitat;
        Tolerance {
            winter_min_c: t.air.winter_c() - breadth - frost,
            summer_max_c: t.air.summer_c() + breadth,
            water: [t.water * 0.45, (t.water * 2.4).max(t.water + 0.6)],
            salinity_max: t.salinity + 0.25 + salt,
            wet: h.wet() || h.aquatic(),
        }
    }
}
pub(super) fn typical_of(
    sites: &[Option<super::habitats::Site>],
    i: usize,
    land: &Landscape,
) -> Typical {
    match &sites[i] {
        Some(site) => Typical {
            air: site.air,
            water: site.water(),
            salinity: site.soil.salinity,
            station: i,
            count: 1,
        },
        None => Typical {
            air: Atmosphere::default(),
            water: 1.,
            salinity: if land.water[i] == Water::Sea { 1. } else { 0. },
            station: i,
            count: 1,
        },
    }
}
/// The members a community on ground of `family` needs, each a kingdom with the form
/// that fills a role, the most central first.
pub(super) fn roles(family: Family, style: &Style) -> Vec<(Kingdom, Role, Form)> {
    use Family::*;
    use Form::*;
    use Kingdom::*;
    use Role::*;
    let fungal = style.fungal > 0.55;
    let mut out = match family {
        Wooded => vec![
            (Plant, Producer, Canopy),
            (Fungus, Symbiont, Network),
            (Animal, Browser, Walker),
            (Animal, Predator, Walker),
            (Plant, Producer, Shrub),
            (Fungus, Decomposer, Shelf),
            (Animal, Fungivore, Climber),
            (Animal, Predator, Flyer),
        ],
        Open => vec![
            (Plant, Producer, Grass),
            (Animal, Grazer, Walker),
            (Animal, Predator, Walker),
            (Fungus, Decomposer, Network),
            (Plant, Producer, Herb),
            (Animal, Scavenger, Flyer),
            (Animal, Grazer, Burrower),
        ],
        Dry => vec![
            (Plant, Producer, Shrub),
            (Animal, Browser, Walker),
            (Animal, Predator, Walker),
            (Plant, Producer, Herb),
            (Animal, Grazer, Burrower),
            (Fungus, Decomposer, Crust),
        ],
        Cold => vec![
            (Plant, Producer, Mat),
            (Animal, Grazer, Walker),
            (Animal, Predator, Walker),
            (Fungus, Symbiont, Crust),
            (Plant, Producer, Herb),
            (Animal, Predator, Flyer),
        ],
        Wet => vec![
            (Plant, Producer, Emergent),
            (Animal, Grazer, Wader),
            (Animal, Predator, Wader),
            (Fungus, Decomposer, Network),
            (Plant, Producer, Mat),
            (Animal, Predator, Flyer),
        ],
        Fungal => vec![
            (Fungus, Decomposer, Stalk),
            (Fungus, Symbiont, Network),
            (Animal, Fungivore, Walker),
            (Animal, Predator, Walker),
            (Plant, Producer, Herb),
            (Animal, Fungivore, Flyer),
            (Microbe, Producer, Bloom),
        ],
        Saline => vec![
            (Plant, Producer, Shrub),
            (Microbe, Producer, Crust),
            (Animal, Filter, Wader),
            (Animal, Predator, Flyer),
        ],
        Shallows => vec![
            (Plant, Producer, Aquatic),
            (Animal, Filter, Swimmer),
            (Animal, Grazer, Swimmer),
            (Animal, Predator, Swimmer),
            (Animal, Predator, Flyer),
        ],
        Ocean => vec![(Animal, Filter, Swimmer), (Animal, Predator, Swimmer)],
        Fresh => vec![
            (Plant, Producer, Aquatic),
            (Animal, Grazer, Swimmer),
            (Animal, Predator, Swimmer),
        ],
    };
    // Where fungi lean strong, they rise into wooded and wet ground's tallest growth too.
    if fungal && matches!(family, Wooded | Wet) {
        out.insert(1, (Fungus, Decomposer, Stalk));
        out.push((Animal, Fungivore, Walker));
    }
    out
}
pub(super) fn defaults(family: Family, kingdom: Kingdom) -> (Role, Form) {
    let plain = Style {
        exaggeration: 0.,
        fungal: 0.,
        luminous: 0.,
        armour: 0.,
    };
    roles(family, &plain)
        .into_iter()
        .find(|(k, _, _)| *k == kingdom)
        .map_or((Role::Producer, Form::Herb), |(_, r, f)| (r, f))
}
/// The range of size a form takes, metres.
fn base_size(kingdom: Kingdom, form: Form, role: Role) -> (f64, f64) {
    match (kingdom, form) {
        (Kingdom::Plant, Form::Canopy) => (12., 45.),
        (Kingdom::Plant, Form::Shrub) => (0.8, 5.),
        (Kingdom::Plant, Form::Herb) => (0.2, 2.),
        (Kingdom::Plant, Form::Grass) => (0.2, 1.8),
        (Kingdom::Plant, Form::Mat) => (0.01, 0.15),
        (Kingdom::Plant, Form::Emergent) => (0.8, 4.),
        (Kingdom::Plant, _) => (0.3, 8.),
        (Kingdom::Fungus, Form::Stalk) => (2., 14.),
        (Kingdom::Fungus, Form::Shelf) => (0.1, 1.2),
        (Kingdom::Fungus, _) => (0.01, 0.2),
        (Kingdom::Microbe, _) => (0.001, 0.05),
        (Kingdom::Animal, _) => match role {
            Role::Grazer | Role::Browser => (0.4, 4.),
            Role::Predator => (0.3, 3.5),
            Role::Filter => (0.02, 0.6),
            _ => (0.1, 2.),
        },
    }
}
/// Traits of the body alone: size, light, armour, venom and what it yields.
fn bodily(kingdom: Kingdom, role: Role, form: Form, style: &Style) -> Vec<(Trait, f64)> {
    use Trait::*;
    let mut out = vec![];
    let e = style.exaggeration;
    if kingdom != Kingdom::Microbe && !matches!(form, Form::Mat | Form::Crust | Form::Network) {
        out.push((Giant, 0.06 + 0.45 * e * e));
    }
    let glows = matches!(kingdom, Kingdom::Fungus | Kingdom::Microbe)
        || matches!(
            form,
            Form::Emergent | Form::Mat | Form::Flyer | Form::Swimmer
        );
    if glows {
        out.push((Luminous, 0.03 + 0.5 * style.luminous));
    }
    match kingdom {
        Kingdom::Animal => {
            out.push((Armoured, 0.05 + 0.5 * style.armour));
            if role == Role::Predator || form == Form::Swimmer {
                out.push((Venomous, 0.12));
            }
        }
        Kingdom::Plant | Kingdom::Fungus => {
            out.extend([(Toxic, 0.12), (Edible, 0.3), (Medicinal, 0.12)]);
        }
        Kingdom::Microbe => {}
    }
    match (kingdom, form) {
        (Kingdom::Plant, Form::Canopy) => out.extend([(Hardwood, 0.4), (NitrogenFixing, 0.15)]),
        (Kingdom::Plant, Form::Herb | Form::Shrub) => out.push((NitrogenFixing, 0.15)),
        (Kingdom::Fungus, Form::Stalk | Form::Shelf) => out.push((SporeCloud, 0.35)),
        _ => {}
    }
    out
}
/// Traits the ground a species lives on calls for: fire, frost, salt and minerals.
fn grounded(n: &Niche, t: &Typical) -> Vec<(Trait, f64)> {
    use Trait::*;
    let mut out = vec![];
    let woody = matches!(n.form, Form::Canopy | Form::Shrub | Form::Grass);
    if n.kingdom == Kingdom::Plant && woody && t.air.seasonal_contrast > 0.35 {
        out.push((FireHardy, 0.55));
    }
    if t.air.winter_c() < -5. {
        out.push((FrostHardy, 0.5));
    }
    let salt = matches!(Family::of(n.habitat), Family::Saline | Family::Shallows);
    if t.salinity > 0.2 || salt {
        out.push((SaltTolerant, 0.8));
    }
    let mineral = t.salinity > 0.3 || matches!(n.habitat, Habitat::EmberGrove | Habitat::GlassFlat);
    if n.kingdom != Kingdom::Animal && mineral {
        out.push((MineralAccumulating, 0.4));
    }
    out
}
/// The mark a craft's medium leaves on the species of its ground.
pub(super) fn medium(h: Habitat) -> Option<(Trait, f64)> {
    use Habitat::*;
    Some(match h {
        EmberGrove | ThawMeadow => (Trait::Emberborn, 0.85),
        RimeForest | GlowLichenBarrens => (Trait::Rimebound, 0.85),
        FogHeath | MossForest => (Trait::Fogdrinker, 0.85),
        Deepwood | WendingFen | WellMeadow => (Trait::Rootsworn, 0.85),
        SaltPan | GlassFlat | BarrowHeath => (Trait::Brinebound, 0.7),
        _ => return None,
    })
}
