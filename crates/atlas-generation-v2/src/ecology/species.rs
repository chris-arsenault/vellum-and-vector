//! Biogeography: the world's own living things. Land and sea divide into arenas, each a
//! connected body of land or water. Lineages are founded in the regimes of the larger
//! arenas, one for each ecological role a regime needs and no lineage already there
//! fills. A lineage spreads to other arenas as far as its means of dispersal carry it
//! across the water between them: spores and flyers far, seeds on the wind or the sea
//! less far, walkers only over narrow straits. Where it crossed a wide gap its new
//! population has been apart long enough to be a species of its own, related to the one
//! it came from but different in size or habit. A species is composed from independent
//! choices: its form, how it feeds, how it spreads, how it lives with its own kind,
//! whether it moves with the seasons, and a few traits, each with its own conditions and
//! effects, weighted by the style of the arena it arose in. Species are named at
//! publication from the speech of the land they arose in.
use super::*;
use crate::chance::ticket;
use crate::geography::Upstream;
use crate::hydrology::StationGrid;
use std::collections::BTreeMap;

/// Stations an arena needs to found lineages of its own; smaller ones are colonised.
const FOUNDING_STATIONS: usize = 60;
/// A regime needs this many stations in an arena to call for lineages of its own.
const REGIME_STATIONS: usize = 12;
/// A crossing longer than this share of a lineage's reach isolates its new population
/// into a species of its own, before the endemism control.
const ISOLATING: f64 = 0.3;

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
    fn reach_m(self) -> f64 {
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
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Species {
    pub id: Id,
    /// The lineage it belongs to: species of one lineage are related.
    pub lineage: Id,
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
    /// Where its lineage arose, for the speech it is named in.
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
        self.families.contains(&Family::of(h))
            && (aquatic
                || air.winter_c() >= t.winter_min_c
                    && air.summer_c() <= t.summer_max_c
                    && (t.water[0]..=t.water[1]).contains(&water)
                    && salinity <= t.salinity_max)
    }
    /// A word for its kind, for its name.
    pub fn descriptor(&self) -> &'static str {
        match (self.kingdom, self.form, self.role) {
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
    /// How many lineages each arena founds.
    pub diversity: f64,
    /// How readily an isolated population becomes a species of its own.
    pub endemism: f64,
    /// How far lineages carry across water.
    pub connectivity: f64,
    /// How far forms lean from the ordinary: giants, light, armour.
    pub exaggeration: f64,
    /// How prominent fungi are.
    pub fungi: f64,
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
    pub species: Vec<Species>,
    pub arenas: Vec<Arena>,
    grid: Option<StationGrid>,
    /// Each station's arena, one past its index; nought where it has none.
    arena: Vec<u16>,
}
impl Biota {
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
        ])?;
        let soils = up.get::<Soils>()?;
        let biomes = up.get::<Biomes>()?;
        let land = soils.landscape()?;
        let s = Stations::over(d.k, land, d.lineage, d.outline.clone())?;
        // A refined map lives with its parent's species: it reads which of the parent's
        // arenas each of its stations belongs to.
        if let Some(parent) = parent {
            let arena = (0..land.len())
                .map(|i| {
                    if !land.active[i] {
                        return 0;
                    }
                    parent.arena_near(s.point(i)).map_or(0, |a| a + 1)
                })
                .collect();
            return Ok(Self {
                species: parent.species.clone(),
                arenas: parent.arenas.clone(),
                grid: Some(land.grid),
                arena,
            });
        }
        let sites = super::habitats::sites(d, soils, &s)?;
        let mut pool = Pool::new(d, &s, seed, c);
        pool.arenas();
        pool.found(biomes, &sites);
        pool.request(biomes, &sites)?;
        if let Some(families) = up.optional::<crate::languages::LanguageFamilies>()? {
            for sp in &mut pool.species {
                sp.voice = families.at(sp.origin).map(|f| f.voice.clone());
            }
        }
        Ok(Self {
            species: pool.species,
            arenas: pool.arenas,
            grid: Some(land.grid),
            arena: pool.arena,
        })
    }
}
/// The pool while it is built.
struct Pool<'a, 's> {
    d: &'a Domain<'a>,
    s: &'a Stations<'s>,
    seed: u64,
    c: &'a BiotaControls,
    species: Vec<Species>,
    arenas: Vec<Arena>,
    arena: Vec<u16>,
    /// Metres of water between each pair of neighbouring land arenas.
    gaps: BTreeMap<(u16, u16), f64>,
}
/// The place in a community a lineage is founded to fill: a role, by a kingdom with a
/// form, in a regime of an arena.
#[derive(Clone, Copy)]
struct Niche {
    arena: u16,
    habitat: Habitat,
    kingdom: Kingdom,
    role: Role,
    form: Form,
}
/// The typical site of a regime in an arena.
struct Typical {
    air: Atmosphere,
    water: f64,
    salinity: f64,
    station: usize,
    count: usize,
}
impl<'a, 's> Pool<'a, 's> {
    fn new(d: &'a Domain<'a>, s: &'a Stations<'s>, seed: u64, c: &'a BiotaControls) -> Self {
        Self {
            d,
            s,
            seed,
            c,
            species: vec![],
            arenas: vec![],
            arena: vec![0; s.len()],
            gaps: BTreeMap::new(),
        }
    }
    /// Connected land and sea, each an arena with a style of its own, and the water
    /// between neighbouring land arenas.
    fn arenas(&mut self) {
        let land = self.s.land;
        let labels: Vec<u8> = (0..land.len())
            .map(|i| {
                if !land.active[i] {
                    0
                } else if land.water[i] == Water::Sea {
                    2
                } else {
                    1
                }
            })
            .collect();
        let draw = Chance::for_seed(self.seed, "arena style");
        let mut groups = self.s.m.groups(&labels);
        groups.sort_by_key(|(_, cells)| std::cmp::Reverse(cells.len()));
        for (n, (label, cells)) in groups.into_iter().enumerate() {
            let first = *cells.iter().min().unwrap();
            let id = self.d.id("biogeographic arena", first);
            let key = [id_seed(id) as f64 % 1e6, 0.];
            let e = self.c.exaggeration;
            let style = Style {
                exaggeration: (e + (draw.unit(key) - 0.5) * 0.8 * e.max(0.2)).clamp(0., 1.),
                fungal: (self.c.fungi + (draw.unit([key[0], 1.]) - 0.5) * 0.9).clamp(0., 1.),
                luminous: (draw.unit([key[0], 2.]) * e * 1.4).clamp(0., 1.),
                armour: draw.unit([key[0], 3.]) * 0.7,
            };
            for &i in &cells {
                self.arena[i] = n as u16 + 1;
            }
            self.arenas.push(Arena {
                id,
                kind: if label == 2 {
                    ArenaKind::Sea
                } else {
                    ArenaKind::Land
                },
                stations: cells.len(),
                style,
            });
        }
        self.gaps = self.gaps();
    }
    /// The open water between land arenas that face each other across it.
    fn gaps(&self) -> BTreeMap<(u16, u16), f64> {
        let n = self.s.land.len();
        let (owner, dist) = self.nearest_shores();
        let mut gaps = BTreeMap::new();
        for i in 0..n {
            if owner[i] == 0 {
                continue;
            }
            for &(j, step) in self.s.links(i) {
                let (a, b) = (owner[i], owner[j]);
                if b == 0 || a == b {
                    continue;
                }
                let g = dist[i] + step + dist[j];
                let key = (a.min(b) - 1, a.max(b) - 1);
                let e = gaps.entry(key).or_insert(f64::INFINITY);
                *e = f64::min(*e, g);
            }
        }
        gaps
    }
    /// Each station's nearest land arena, one past its index, and the metres of water to
    /// it, spreading out over the sea from every shore.
    fn nearest_shores(&self) -> (Vec<u16>, Vec<f64>) {
        use atlas_hpc::{Direction, MultiKeyHeap};
        let land = self.s.land;
        let n = land.len();
        let mut owner = vec![0u16; n];
        let mut dist = vec![f64::INFINITY; n];
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        for i in (0..n).filter(|&i| land.land(i) && self.arena[i] > 0) {
            owner[i] = self.arena[i];
            dist[i] = 0.;
            heap.push(i as u32, [0.]);
        }
        while let Some((q, [t])) = heap.pop() {
            let i = q as usize;
            if t > dist[i] {
                continue;
            }
            for &(j, step) in self.s.links(i) {
                if !land.land(j) && t + step < dist[j] {
                    dist[j] = t + step;
                    owner[j] = owner[i];
                    heap.push(j as u32, [t + step]);
                }
            }
        }
        (owner, dist)
    }
    /// Found lineages in each regime of each arena large enough, where no lineage that
    /// reached the arena already fills the role.
    fn found(&mut self, biomes: &Biomes, sites: &[Option<super::habitats::Site>]) {
        let draw = Chance::for_seed(self.seed, "lineage founding");
        for a in 0..self.arenas.len() as u16 {
            let founding = self.arenas[a as usize].stations >= FOUNDING_STATIONS
                || draw.unit([f64::from(a), 0.]) < 0.25 * self.c.endemism;
            if founding {
                for (h, typical) in self.regimes(a, biomes, sites) {
                    self.found_in(a, h, &typical, draw);
                }
            }
        }
    }
    /// The lineages regime `h` of arena `a` founds: one for each role no species there
    /// fills, the first few always and the rest as diversity allows.
    fn found_in(&mut self, a: u16, h: Habitat, typical: &Typical, draw: Chance) {
        let needs = roles(h, &self.arenas[a as usize].style);
        for (n, (kingdom, role, form)) in needs.into_iter().enumerate() {
            if self.filled(a, h, kingdom, role, form) {
                continue;
            }
            let key = [f64::from(a), f64::from(h as u8) * 32. + n as f64];
            if n > 2 && draw.unit(key) > 0.35 + 0.65 * self.c.diversity {
                continue;
            }
            let niche = Niche {
                arena: a,
                habitat: h,
                kingdom,
                role,
                form,
            };
            let founder = self.compose(niche, typical, &[]);
            self.spread(founder);
        }
    }
    /// Species an author asked for, founded where they asked.
    fn request(
        &mut self,
        biomes: &Biomes,
        sites: &[Option<super::habitats::Site>],
    ) -> Result<(), String> {
        for r in self.c.requests.clone() {
            let land = self.s.land;
            let i = land
                .station(r.near)
                .ok_or("A requested species needs a place on this map")?;
            let h = biomes
                .at_station(i)
                .ok_or("A requested species needs a habitat to live in")?;
            let a = self.arena[i]
                .checked_sub(1)
                .ok_or("A requested species needs land or water")?;
            let typical = typical_of(sites, i, land);
            let (role, form) = defaults(h, r.kingdom);
            let niche = Niche {
                arena: a,
                habitat: h,
                kingdom: r.kingdom,
                role,
                form: r.form.unwrap_or(form),
            };
            let mut founder = self.compose(niche, &typical, &r.traits);
            founder.id = r.id;
            founder.lineage = r.id;
            founder.pinned = true;
            self.spread(founder);
        }
        Ok(())
    }
    /// The regimes of an arena that call for lineages, with their typical sites.
    fn regimes(
        &self,
        a: u16,
        biomes: &Biomes,
        sites: &[Option<super::habitats::Site>],
    ) -> Vec<(Habitat, Typical)> {
        let land = self.s.land;
        let mut found: BTreeMap<Habitat, Typical> = BTreeMap::new();
        for i in (0..land.len()).filter(|&i| self.arena[i] == a + 1) {
            let Some(h) = biomes.at_station(i) else {
                continue;
            };
            let t = typical_of(sites, i, land);
            let e = found.entry(h).or_insert(Typical {
                air: Atmosphere::default(),
                water: 0.,
                salinity: 0.,
                station: i,
                count: 0,
            });
            e.count += 1;
            let w = 1. / e.count as f64;
            let mix = |x: f64, y: f64| x + (y - x) * w;
            e.air.mean_c = mix(e.air.mean_c, t.air.mean_c);
            e.air.seasonal_range_c = mix(e.air.seasonal_range_c, t.air.seasonal_range_c);
            e.air.annual_mm = mix(e.air.annual_mm, t.air.annual_mm);
            e.air.demand_mm = mix(e.air.demand_mm, t.air.demand_mm);
            e.air.seasonal_contrast = mix(e.air.seasonal_contrast, t.air.seasonal_contrast);
            e.air.fog = mix(e.air.fog, t.air.fog);
            e.water = mix(e.water, t.water);
            e.salinity = mix(e.salinity, t.salinity);
            // The station the lineage arose at: one drawn among the regime's own.
            if Chance::for_seed(self.seed, "lineage origin").unit([i as f64, f64::from(h as u8)])
                < w
            {
                e.station = i;
            }
        }
        found
            .into_iter()
            .filter(|(_, t)| t.count >= REGIME_STATIONS)
            .collect()
    }
    /// Whether a species already in arena `a` fills this role in regime `h`.
    fn filled(&self, a: u16, h: Habitat, kingdom: Kingdom, role: Role, form: Form) -> bool {
        let family = Family::of(h);
        self.species.iter().any(|s| {
            s.kingdom == kingdom
                && s.role == role
                && s.form == form
                && s.families.contains(&family)
                && s.arenas.contains(&a)
        })
    }
    /// A new founding species for a niche, its choices drawn under its arena's style;
    /// `asked` are traits an author required.
    fn compose(&self, niche: Niche, t: &Typical, asked: &[Trait]) -> Species {
        let arena = &self.arenas[niche.arena as usize];
        let id = Id::v5(
            arena.id,
            format!(
                "lineage {:?} {:?} {:?} {:?} {}",
                niche.habitat,
                niche.kingdom,
                niche.role,
                niche.form,
                self.species.len()
            )
            .as_bytes(),
        );
        let choose = Choices {
            draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
            niche,
            style: arena.style,
        };
        let grouping = choose.grouping();
        let traits = choose.traits(t, asked);
        Species {
            id,
            lineage: id,
            kingdom: niche.kingdom,
            role: niche.role,
            form: niche.form,
            leaf: choose.leaf(t),
            dispersal: choose.dispersal(),
            grouping,
            season: choose.season(grouping, t),
            size_m: choose.size(&traits),
            tolerance: choose.tolerance(t, &traits),
            traits,
            families: choose.families(),
            arenas: vec![niche.arena],
            origin: self.s.point(t.station),
            voice: None,
            pinned: false,
        }
    }
    /// Carry a founding species out over the arenas its dispersal reaches; across a wide
    /// gap the new population becomes a related species of its own.
    fn spread(&mut self, founder: Species) {
        let home = founder.arenas[0];
        let reach = founder.dispersal.reach_m() * (0.4 + 1.2 * self.c.connectivity);
        if self.arenas[home as usize].kind == ArenaKind::Sea || reach <= 0. {
            self.species.push(founder);
            return;
        }
        // Arenas the lineage reaches, nearest crossing first, each with the population
        // it came from.
        let mut best: BTreeMap<u16, f64> = BTreeMap::from([(home, 0.)]);
        let mut came: BTreeMap<u16, usize> = BTreeMap::new();
        let mut members: Vec<Species> = vec![founder];
        came.insert(home, 0);
        let mut frontier = vec![home];
        let isolating = reach * ISOLATING * (1.6 - self.c.endemism);
        while let Some(a) = frontier.pop() {
            let from = came[&a];
            let neighbours: Vec<(u16, f64)> = self
                .gaps
                .iter()
                .filter_map(|(&(x, y), &g)| {
                    if x == a {
                        Some((y, g))
                    } else if y == a {
                        Some((x, g))
                    } else {
                        None
                    }
                })
                .collect();
            for (b, gap) in neighbours {
                if gap > reach || best.get(&b).is_some_and(|&d| d <= best[&a] + gap) {
                    continue;
                }
                best.insert(b, best[&a] + gap);
                let index = if gap > isolating {
                    let daughter = self.daughter(&members[from], b);
                    members.push(daughter);
                    members.len() - 1
                } else {
                    if !members[from].arenas.contains(&b) {
                        members[from].arenas.push(b);
                    }
                    from
                };
                came.insert(b, index);
                frontier.push(b);
            }
        }
        self.species.extend(members);
    }
    /// A population long apart: the same lineage, a new species, its size and one trait
    /// drawn again.
    fn daughter(&self, parent: &Species, arena: u16) -> Species {
        let id = Id::v5(parent.id, &arena.to_le_bytes());
        let draw = Chance::for_seed(self.seed, "speciation").about(&id.to_bytes());
        let style = self.arenas[arena as usize].style;
        let mut child = parent.clone();
        child.id = id;
        child.arenas = vec![arena];
        // Island populations shrink or grow: dwarfs where little, giants under a style
        // that leans to them.
        child.size_m *=
            0.55 + 0.9 * draw.unit([0., 0.]) + 0.6 * style.exaggeration * draw.unit([1., 0.]);
        let swaps = [Trait::Luminous, Trait::Armoured, Trait::Giant, Trait::Toxic];
        let t = swaps[(draw.unit([2., 0.]) * swaps.len() as f64) as usize % swaps.len()];
        if child.traits.contains(&t) {
            child.traits.retain(|&x| x != t);
        } else if bodily(child.kingdom, child.role, child.form, &style)
            .iter()
            .any(|(e, _)| *e == t)
        {
            child.traits.push(t);
            child.traits.sort();
        }
        child.tolerance.winter_min_c += 3. * draw.signed([3., 0.]);
        child.tolerance.summer_max_c += 3. * draw.signed([4., 0.]);
        child
    }
}
/// One species' independent choices, each drawn on its own among the options its niche
/// allows, weighted by the conditions it arose under and its arena's style.
struct Choices {
    draw: Chance,
    niche: Niche,
    style: Style,
}
impl Choices {
    fn pick<T: Copy>(&self, key: f64, options: &[(f64, T)]) -> T {
        let weights: Vec<f64> = options.iter().map(|o| o.0).collect();
        options[ticket(self.draw.unit([key, 0.]), &weights).unwrap_or(0)].1
    }
    /// A woody plant's leaves: evergreen in warm winters, shed where seasons swing,
    /// needles in the cold, succulent where water is short.
    fn leaf(&self, t: &Typical) -> Option<Leaf> {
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
    fn dispersal(&self) -> Dispersal {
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
    fn grouping(&self) -> Grouping {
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
    fn season(&self, grouping: Grouping, t: &Typical) -> Season {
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
    /// The traits it carries: any an author required, and each eligible one by its own
    /// chance.
    fn traits(&self, t: &Typical, asked: &[Trait]) -> Vec<Trait> {
        let n = &self.niche;
        let mut traits: Vec<Trait> = asked.to_vec();
        for (k, (tr, weight)) in eligible(n, t, &self.style).into_iter().enumerate() {
            let key = [5. + k as f64, f64::from(tr as u8)];
            if !traits.contains(&tr) && self.draw.unit(key) < weight {
                traits.push(tr);
            }
        }
        traits.sort();
        traits
    }
    fn size(&self, traits: &[Trait]) -> f64 {
        let n = &self.niche;
        let (low, high) = base_size(n.kingdom, n.form, n.role);
        let size = low * (high / low).powf(self.draw.unit([6., 0.]));
        if traits.contains(&Trait::Giant) {
            size * (1.8 + 2.2 * self.style.exaggeration)
        } else {
            size
        }
    }
    /// The conditions it bears: those it arose under, with a breadth of its own.
    fn tolerance(&self, t: &Typical, traits: &[Trait]) -> Tolerance {
        let breadth = 6. + 8. * self.draw.unit([7., 0.]);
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
    /// Its regime's family, and for broad lineages a neighbouring one too.
    fn families(&self) -> Vec<Family> {
        let own = Family::of(self.niche.habitat);
        let mut families = vec![own];
        if let Some(next) = neighbour_family(own, self.niche.role) {
            if self.draw.unit([8., 0.]) < 0.45 {
                families.push(next);
            }
        }
        families
    }
}
fn typical_of(sites: &[Option<super::habitats::Site>], i: usize, land: &Landscape) -> Typical {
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
/// The roles a regime's community needs, each with the kingdom and form that fills it.
fn roles(h: Habitat, style: &Style) -> Vec<(Kingdom, Role, Form)> {
    use Family::*;
    use Form::*;
    use Kingdom::*;
    use Role::*;
    let fungal = style.fungal > 0.55;
    let mut out = match Family::of(h) {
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
    if fungal && matches!(Family::of(h), Wooded | Wet) {
        out.insert(1, (Fungus, Decomposer, Stalk));
        out.push((Animal, Fungivore, Walker));
    }
    out
}
fn defaults(h: Habitat, kingdom: Kingdom) -> (Role, Form) {
    roles(
        h,
        &Style {
            exaggeration: 0.,
            fungal: 0.,
            luminous: 0.,
            armour: 0.,
        },
    )
    .into_iter()
    .find(|(k, _, _)| *k == kingdom)
    .map_or((Role::Producer, Form::Herb), |(_, r, f)| (r, f))
}
/// The regime family a broad lineage also reaches.
fn neighbour_family(f: Family, role: Role) -> Option<Family> {
    use Family::*;
    if matches!(role, Role::Producer | Role::Symbiont) && f != Open {
        return None;
    }
    Some(match f {
        Wooded => Open,
        Open => Dry,
        Dry => Open,
        Cold => Open,
        Wet => Open,
        Fungal => Wooded,
        Saline => Dry,
        Shallows => Ocean,
        Ocean => Shallows,
        Fresh => Wet,
    })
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
/// The traits a species of this niche may carry, each with its chance under the style:
/// those of its body, those of the ground it arose on, and its medium's mark.
fn eligible(n: &Niche, t: &Typical, style: &Style) -> Vec<(Trait, f64)> {
    let mut out = bodily(n.kingdom, n.role, n.form, style);
    out.extend(grounded(n, t));
    out.extend(medium(n.habitat));
    out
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
/// Traits the ground a lineage arose on calls for: fire, frost, salt and minerals.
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
fn medium(h: Habitat) -> Option<(Trait, f64)> {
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
