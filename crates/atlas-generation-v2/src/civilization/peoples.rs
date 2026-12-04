//! Peoples: the societies of a world, before any town is placed. Each language family
//! is the trunk of a tree of peoples: its folk belong to one ancestry, and as they
//! spread over the land from their homeland they parted into peoples, each holding its
//! own stretch of ground, and where a people's land offers a different living, a
//! regional tradition of it. A people's ways follow from its ground and its ancestry on
//! separate axes: how it gets its living, how it settles, how much it gathers into
//! towns, how it governs, reckons kin, builds and keeps its dead, and which crafts it
//! practises. Faiths are their own tree: each family keeps an ancestral faith, peoples
//! break from it, and a few faiths carried from a holy place spread over every people
//! they reach. One past is kept: expanding peoples overran their neighbours, whose folk
//! stay beneath them as minorities, and along every border neighbours live among each
//! other.
use super::ancestries::Ancestry;
use super::country::{smooth, Country, Living, Mode, CRAFTS};
use super::*;
use crate::{
    chance::{order, ticket, Front},
    crafts::Craft,
    hydrology::StationGrid,
    languages::{self, Branch, LanguageFamilies, Voice, VOICES},
};

/// Square kilometres of land one people holds, before the diversity control.
const PEOPLE_KM2: f64 = 450_000.;
/// The least share of a people's land a different living must hold to make a tradition.
const TRADITION_SHARE: f64 = 0.18;
/// Metres of travel over which a neighbour's folk thin out across a border, at the
/// contact control's middle.
const CONTACT_M: f64 = 220_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Affiliation {
    Culture,
    Language,
    /// A branch of a language family's speech.
    Dialect,
    Faith,
}
/// A branch of a language family's speech as the peoples on its ground speak it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialect {
    pub branch: Branch,
    /// The language family it belongs to.
    pub family: Id,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolkRank {
    /// The folk of a language family, before it parted.
    Family,
    People,
    /// A people's folk on ground that offers a different living.
    Tradition,
}
/// How a people lives on its land.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pattern {
    /// Villages and market towns.
    Nucleated,
    /// Farmsteads and hamlets spread over the land.
    Dispersed,
    /// Camps that move with the herds or the seasons.
    Mobile,
    /// Life gathered on cities.
    Urban,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Governance {
    Kingship,
    Council,
    Merchants,
    Temple,
    Clans,
    Khanate,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kinship {
    Clan,
    Lineage,
    Household,
    Guild,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Building {
    Stone,
    Timber,
    Earth,
    Hide,
    Living,
}
/// How a people keeps its dead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Rite {
    Burial,
    Pyre,
    /// Laid in Salt pans and barrows, under the rakers' care.
    Salt,
    /// Given to the charged ice, where readers can still find them.
    Ice,
    Exposure,
}
/// A craft a people practises, and how central it is to their lives.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub craft: Craft,
    pub depth: f64,
}
/// A people's ways, each on its own axis.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ways {
    /// The share of its living from fields, herds, fish, foraging and fungal beds.
    pub livings: [f64; 5],
    pub pattern: Pattern,
    /// The share of its folk living in towns.
    pub urbanism: f64,
    pub governance: Governance,
    pub kinship: Kinship,
    pub building: Building,
    pub rite: Rite,
    pub crafts: Vec<Practice>,
    /// Whether it terraces hillsides and leads water to its fields.
    pub terraces: bool,
    pub irrigation: bool,
    /// How readily it takes to the sea, nought to one.
    pub seafaring: f64,
}
impl Ways {
    pub fn living(&self, l: Living) -> f64 {
        self.livings[l as usize]
    }
    pub fn practises(&self, c: Craft) -> f64 {
        self.crafts
            .iter()
            .find(|p| p.craft == c)
            .map_or(0., |p| p.depth)
    }
    /// The living it leans on most.
    pub fn chief(&self) -> Living {
        Living::ALL
            .into_iter()
            .max_by(|a, b| self.living(*a).total_cmp(&self.living(*b)))
            .unwrap_or(Living::Cultivation)
    }
}
/// A node of the tree of peoples.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folk {
    pub id: Id,
    pub parent: Option<Id>,
    pub rank: FolkRank,
    /// The language family it descends from.
    pub family: Id,
    pub ancestry: Ancestry,
    pub origin: Point,
    pub voice: Voice,
    pub ways: Ways,
    /// For a tradition, the living that sets it apart.
    pub focus: Option<Living>,
    pub name: Option<String>,
    /// The branch of its family's speech its language descends from: the branch spoken
    /// where the people arose.
    pub branch: Option<Id>,
}
/// What a faith turns to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Devotion {
    /// The kept fire of the hearth and forge.
    Hearth,
    /// The past held in the charged ice.
    Memory,
    /// The voice of the deep.
    Deep,
    /// The Salt's witness of the dead and of oaths.
    Witness,
    /// The living grove and its springs.
    Grove,
    /// The keepers of the thresholds between places.
    Threshold,
    /// The walked bounds of holy ground.
    Walk,
    Ancestors,
    Sky,
    Land,
}
impl Devotion {
    pub fn of(c: Craft) -> Self {
        match c {
            Craft::Fire => Self::Hearth,
            Craft::Aurora => Self::Memory,
            Craft::Pressure => Self::Deep,
            Craft::Salt => Self::Witness,
            Craft::Greenwood => Self::Grove,
            Craft::Veil => Self::Threshold,
            Craft::Hallowed => Self::Walk,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Faith {
    pub id: Id,
    pub parent: Option<Id>,
    pub devotion: Devotion,
    /// The holy place it was carried from, or its family's homeland.
    pub origin: Point,
    pub voice: Voice,
    /// Whether its faithful keep the vow that walks holy ground into being.
    pub vow: bool,
    /// Whether it spread beyond the family it arose in.
    pub spreading: bool,
    pub name: Option<String>,
}
/// The ground a people, a language family or a faith holds, for publication.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Extent {
    pub id: Id,
    pub kind: Affiliation,
    pub geometry: Geometry,
}
/// Who lives at a point: the people, a minority among them and its share, the people
/// that held the ground before, and the faith kept there.
#[derive(Clone, Copy, Debug)]
pub struct Folkways<'a> {
    pub people: &'a Folk,
    pub minority: Option<(&'a Folk, f64)>,
    pub former: Option<&'a Folk>,
    pub faith: Option<&'a Faith>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Homeland {
    pub id: Id,
    pub name: String,
    pub at: Point,
    #[serde(default)]
    pub ancestry: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CultureControls {
    /// More peoples to a language family toward one.
    pub diversity: f64,
    /// How readily the familiar ancestries appear beside humans.
    pub familiar: f64,
    /// Ancestries asked for or kept out, by key: human, dwarf, elf, halfling, orc,
    /// gnome, goblin.
    pub ancestries: Vec<String>,
    pub excluded: Vec<String>,
    /// How far expanding peoples overran their neighbours.
    pub expansion: f64,
    /// How deep neighbours live among each other across borders.
    pub contact: f64,
    /// How far faiths carried from a holy place spread.
    pub faith_reach: f64,
    pub homelands: Vec<Homeland>,
}
impl Default for CultureControls {
    fn default() -> Self {
        Self {
            diversity: 0.5,
            familiar: 0.6,
            ancestries: vec![],
            excluded: vec![],
            expansion: 0.5,
            contact: 0.5,
            faith_reach: 0.5,
            homelands: vec![],
        }
    }
}
const NONE: u16 = u16::MAX;
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cultures {
    /// The tree of peoples: families, peoples and traditions.
    pub folk: Vec<Folk>,
    pub faiths: Vec<Faith>,
    pub extents: Vec<Extent>,
    /// The language families the peoples descend from, with their histories, and the
    /// branches of their speech.
    pub languages: Vec<languages::Family>,
    pub dialects: Vec<Dialect>,
    grid: Option<StationGrid>,
    /// Each station's people or tradition, as an index into `folk`.
    people: Vec<u16>,
    minority: Vec<u16>,
    share: Vec<u8>,
    former: Vec<u16>,
    faith: Vec<u16>,
    /// Each station's dialect, as an index into `dialects`.
    dialect: Vec<u16>,
}
impl Cultures {
    fn folk_at(&self, i: u16) -> Option<&Folk> {
        (i != NONE).then(|| self.folk.get(i as usize)).flatten()
    }
    fn station(&self, p: Point) -> Option<usize> {
        let c = self.grid.as_ref()?.around(p)?;
        let (i, _) = c
            .iter()
            .copied()
            .filter(|(i, _)| self.people.get(*i).is_some_and(|&v| v != NONE))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(i)
    }
    /// Who lives at `p`, if any people does.
    pub fn at(&self, p: Point) -> Option<Folkways<'_>> {
        let i = self.station(p)?;
        Some(Folkways {
            people: self.folk_at(self.people[i])?,
            minority: self
                .folk_at(self.minority[i])
                .map(|f| (f, f64::from(self.share[i]) / 255.)),
            former: self.folk_at(self.former[i]),
            faith: (self.faith[i] != NONE)
                .then(|| self.faiths.get(self.faith[i] as usize))
                .flatten(),
        })
    }
    pub fn get_folk(&self, id: Id) -> Option<&Folk> {
        self.folk.iter().find(|f| f.id == id)
    }
    pub fn get_faith(&self, id: Id) -> Option<&Faith> {
        self.faiths.iter().find(|f| f.id == id)
    }
    /// The people a folk node belongs to: itself, or a tradition's people.
    pub fn people_of<'a>(&'a self, f: &'a Folk) -> &'a Folk {
        match f.rank {
            FolkRank::Tradition => f.parent.and_then(|p| self.get_folk(p)).unwrap_or(f),
            _ => f,
        }
    }
    /// The speech places at `p` are named in: the language of the people living there,
    /// a daughter of its family's, with its family's voice and a seed of its own.
    pub fn speech_at(&self, p: Point) -> Option<(&str, u64)> {
        let here = self.at(p)?;
        let people = self.people_of(here.people);
        Some((&people.voice.culture, (people.id.0 >> 64) as u64))
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out = vec![];
        for e in &self.extents {
            let (kind, facts) = match e.kind {
                Affiliation::Culture => {
                    let Some(f) = self.get_folk(e.id) else {
                        continue;
                    };
                    let kind = if f.rank == FolkRank::Tradition {
                        "regional-tradition"
                    } else {
                        "cultural-region"
                    };
                    (kind, self.folk_facts(f))
                }
                Affiliation::Language => ("language-region", self.language_facts(e.id)),
                Affiliation::Dialect => {
                    let Some(d) = self.dialects.iter().find(|d| d.branch.id == e.id) else {
                        continue;
                    };
                    (
                        "language-branch",
                        json!({"family": d.family, "cause": d.branch.cause, "voice": d.branch.voice.culture}),
                    )
                }
                Affiliation::Faith => {
                    let Some(f) = self.get_faith(e.id) else {
                        continue;
                    };
                    (
                        "faith-region",
                        json!({"devotion": f.devotion, "vow": f.vow, "spreading": f.spreading, "parent": f.parent}),
                    )
                }
            };
            out.push(feature(e.id, "cultures", kind, e.geometry.clone(), facts));
        }
        out
    }
    /// A language family's history: the ground of its homeland, its expansion and the
    /// share of the land it first held that it holds now.
    fn language_facts(&self, id: Id) -> Value {
        match self.languages.iter().find(|f| f.id == id) {
            Some(f) => json!({
                "family": id, "voice": f.voice.culture, "homeground": f.homeground,
                "expansion": f.expansion, "kept": (f.kept * 100.).round() / 100.,
            }),
            None => json!({ "family": id }),
        }
    }
    /// The dialect spoken at `p`, as an index into `dialects`.
    fn dialect_index(&self, families: &LanguageFamilies, p: Point) -> u16 {
        families
            .branch_at(p)
            .and_then(|b| self.dialects.iter().position(|d| d.branch.id == b.id))
            .map_or(NONE, |k| k as u16)
    }
    fn folk_facts(&self, f: &Folk) -> Value {
        let w = &f.ways;
        let livings: BTreeMap<_, _> = Living::ALL
            .into_iter()
            .map(|l| {
                (
                    format!("{l:?}").to_lowercase(),
                    (w.living(l) * 100.).round() / 100.,
                )
            })
            .collect();
        json!({
            "rank": f.rank, "parent": f.parent, "family": f.family, "ancestry": f.ancestry,
            "livings": livings, "pattern": w.pattern, "urbanism": (w.urbanism * 100.).round() / 100.,
            "governance": w.governance, "kinship": w.kinship, "building": w.building, "rite": w.rite,
            "crafts": w.crafts.iter().map(|p| p.craft).collect::<Vec<_>>(),
            "terraces": w.terraces, "irrigation": w.irrigation, "focus": f.focus,
            "branch": f.branch,
        })
    }
    pub fn generate(
        c: &Country<'_>,
        lineage: Lineage,
        up: &Upstream<'_>,
        seed: u64,
        controls: &CultureControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.diversity,
            controls.familiar,
            controls.expansion,
            controls.contact,
            controls.faith_reach,
        ])?;
        let families = up.optional::<LanguageFamilies>()?;
        if let Some(parent) = parent {
            return Ok(Self::inherited(c, parent, families));
        }
        let mut b = Builder::new(c, lineage, seed, controls);
        b.families(families)?;
        b.peoples();
        b.traditions();
        b.past();
        b.mixing();
        b.faiths();
        b.finish()
    }
    /// A refined map lives among its parent's peoples: each station takes what the
    /// parent holds at its point, and speaks the branch its languages give it.
    fn inherited(c: &Country<'_>, parent: &Self, families: Option<&LanguageFamilies>) -> Self {
        let n = c.len();
        let mut out = Self {
            folk: parent.folk.clone(),
            faiths: parent.faiths.clone(),
            extents: vec![],
            languages: parent.languages.clone(),
            dialects: parent.dialects.clone(),
            grid: Some(c.s.land.grid),
            people: vec![NONE; n],
            minority: vec![NONE; n],
            share: vec![0; n],
            former: vec![NONE; n],
            faith: vec![NONE; n],
            dialect: vec![NONE; n],
        };
        let index = |id: Id| {
            out.folk
                .iter()
                .position(|f| f.id == id)
                .map_or(NONE, |i| i as u16)
        };
        for i in 0..n {
            if !c.land(i) {
                continue;
            }
            let Some(here) = parent.at(c.point(i)) else {
                continue;
            };
            out.people[i] = index(here.people.id);
            if let Some((m, s)) = here.minority {
                out.minority[i] = index(m.id);
                out.share[i] = (s * 255.).round() as u8;
            }
            out.former[i] = here.former.map_or(NONE, |f| index(f.id));
            out.faith[i] = here
                .faith
                .and_then(|f| out.faiths.iter().position(|g| g.id == f.id))
                .map_or(NONE, |v| v as u16);
            if let Some(families) = families {
                out.dialect[i] = out.dialect_index(families, c.point(i));
            }
        }
        out.extents = Builder::extents_of(c, &out).unwrap_or_default();
        out
    }
}
/// The working state of a world's peoples as they are laid down.
struct Builder<'c, 'a> {
    c: &'c Country<'a>,
    lineage: Lineage,
    draw: Chance,
    controls: &'c CultureControls,
    out: Cultures,
    /// Each station's family, as an index into the family folk.
    family: Vec<u16>,
    families: Vec<usize>,
}
impl<'c, 'a> Builder<'c, 'a> {
    fn new(c: &'c Country<'a>, lineage: Lineage, seed: u64, controls: &'c CultureControls) -> Self {
        let n = c.len();
        Self {
            c,
            lineage,
            draw: Chance::for_seed(seed, "peoples"),
            controls,
            out: Cultures {
                grid: Some(c.s.land.grid),
                people: vec![NONE; n],
                minority: vec![NONE; n],
                share: vec![0; n],
                former: vec![NONE; n],
                faith: vec![NONE; n],
                dialect: vec![NONE; n],
                ..Default::default()
            },
            family: vec![NONE; n],
            families: vec![],
        }
    }
    fn land_stations(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.c.len()).filter(|&i| self.c.land(i) && !self.c.ice.has(i))
    }
    /// The branch of speech spoken at station `i`.
    fn branch_at(&self, i: usize) -> Option<Id> {
        let d = self.out.dialect[i];
        (d != NONE).then(|| self.out.dialects[d as usize].branch.id)
    }
    /// The family folk: one for each language family holding land here, with the
    /// ancestry whose ground its homeland is; and the branch of its speech each station
    /// speaks.
    fn families(&mut self, families: Option<&LanguageFamilies>) -> Result<(), String> {
        if let Some(f) = families {
            self.out.languages = f.families.clone();
            self.out.dialects = f
                .branches
                .iter()
                .map(|b| Dialect {
                    branch: b.clone(),
                    family: f.families[b.family as usize].id,
                })
                .collect();
        }
        let mut index: BTreeMap<Id, u16> = BTreeMap::new();
        let stations: Vec<usize> = self.land_stations().collect();
        for &i in &stations {
            let p = self.c.point(i);
            if let Some(f) = families {
                self.out.dialect[i] = self.out.dialect_index(f, p);
            }
            let (id, homeland, voice) = match families.and_then(|f| f.at(p)) {
                Some(f) => (f.id, f.homeland, f.voice.clone()),
                None => (
                    self.lineage.own("language family", "0"),
                    p,
                    Voice {
                        culture: VOICES[0].into(),
                        seed: 0,
                    },
                ),
            };
            let slot = match index.get(&id) {
                Some(&s) => s,
                None => {
                    let s = self.out.folk.len() as u16;
                    index.insert(id, s);
                    self.out.folk.push(Folk {
                        id: child(id, "folk"),
                        parent: None,
                        rank: FolkRank::Family,
                        family: id,
                        ancestry: Ancestry::Human,
                        origin: homeland,
                        voice,
                        ways: placeholder_ways(),
                        focus: None,
                        name: None,
                        branch: None,
                    });
                    self.families.push(s as usize);
                    s
                }
            };
            self.family[i] = slot;
        }
        self.ancestries(&stations)
    }
    /// Each family's ancestry, drawn in proportion to how well its land suits each
    /// ancestry present in the world. Asked-for ancestries are present and take the
    /// family whose land suits them best.
    fn ancestries(&mut self, stations: &[usize]) -> Result<(), String> {
        let c = self.controls;
        let present: Vec<Ancestry> = Ancestry::ALL
            .into_iter()
            .filter(|a| !c.excluded.iter().any(|k| k == a.key()))
            .filter(|a| {
                *a == Ancestry::Human
                    || c.ancestries.iter().any(|k| k == a.key())
                    || self.draw.unit([*a as usize as f64, 11.]) < a.leaning().presence * c.familiar
            })
            .collect();
        for key in c.ancestries.iter().chain(&c.excluded) {
            Ancestry::from_key(key).ok_or_else(|| format!("No ancestry called {key}"))?;
        }
        let mut suit = vec![vec![0f64; present.len()]; self.out.folk.len()];
        let mut count = vec![0usize; self.out.folk.len()];
        for &i in stations.iter().step_by(3) {
            let f = self.family[i] as usize;
            count[f] += 1;
            for (k, a) in present.iter().enumerate() {
                suit[f][k] += a.affinity(self.c, i);
            }
        }
        // Each familiar ancestry present takes the family whose land is most plainly its
        // own, asked-for ancestries first; the families left are human.
        let mean = |f: usize, k: usize| suit[f][k] / count[f].max(1) as f64;
        let mut order_of: Vec<usize> = (0..present.len())
            .filter(|&k| present[k] != Ancestry::Human)
            .collect();
        order_of.sort_by_key(|&k| !c.ancestries.iter().any(|key| key == present[k].key()));
        let mut taken = BTreeSet::new();
        for k in order_of {
            let asked = c.ancestries.iter().any(|key| key == present[k].key());
            let best = (0..suit.len())
                .filter(|f| !taken.contains(f) && count[*f] > 0)
                .max_by(|x, y| mean(*x, k).total_cmp(&mean(*y, k)));
            let Some(f) = best else { continue };
            if asked || mean(f, k) > 0.55 {
                self.out.folk[f].ancestry = present[k];
                taken.insert(f);
            }
        }
        Ok(())
    }
    /// The peoples of each family: seeds spaced over its land by travel, each holding
    /// the ground its front reaches first.
    fn peoples(&mut self) {
        let mut seeds: Vec<(usize, usize)> = vec![]; // (station, family folk)
        for &f in &self.families.clone() {
            seeds.extend(self.seeds_of(f).into_iter().map(|s| (s, f)));
        }
        let first = self.found(&mut seeds);
        self.divide(&seeds, first);
    }
    /// A family's peoples' seeds: its homeland, then stations spaced by travel over its
    /// land, as many as its land holds.
    fn seeds_of(&self, f: usize) -> Vec<usize> {
        let land: Vec<usize> = self
            .land_stations()
            .filter(|&i| self.family[i] as usize == f)
            .collect();
        if land.is_empty() {
            return vec![];
        }
        let count = ((land.len() as f64 * self.c.area_km2() / PEOPLE_KM2)
            * (0.4 + 1.2 * self.controls.diversity))
            .round()
            .clamp(1., 6.) as usize;
        let home = self
            .c
            .station(self.out.folk[f].origin)
            .filter(|i| self.family[*i] as usize == f)
            .unwrap_or(land[land.len() / 2]);
        let mut chosen = vec![home];
        for n in 1..count {
            let reach = self.within_family(&chosen, f);
            let pick = land
                .iter()
                .copied()
                .filter(|&i| reach.cost[i].is_finite())
                .map(|i| {
                    let room = reach.cost[i];
                    let living: f64 = self.c.capacity[i].iter().map(|v| f64::from(*v)).sum();
                    (
                        i,
                        order(
                            room * room * (0.2 + living),
                            self.draw.unit([i as f64, 13. + n as f64]),
                        ),
                    )
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            match pick {
                Some((i, _)) => chosen.push(i),
                None => break,
            }
        }
        chosen
    }
    /// The peoples of `seeds` and of the authors' homelands, returning where they begin
    /// among the folk.
    fn found(&mut self, seeds: &mut Vec<(usize, usize)>) -> usize {
        for &(s, f) in seeds.iter() {
            let family = self.out.folk[f].clone();
            let id = child(
                family.id,
                &format!(
                    "people {}",
                    self.c
                        .point(s)
                        .map(|v| v.round() as i64)
                        .iter()
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            );
            let branch = self.branch_at(s);
            self.out.folk.push(Folk {
                id,
                parent: Some(family.id),
                rank: FolkRank::People,
                origin: self.c.point(s),
                branch,
                ..family
            });
        }
        let first = self.out.folk.len() - seeds.len();
        let homeland_names: Vec<&Homeland> = self.controls.homelands.iter().collect();
        for h in homeland_names {
            if let Some(i) = self.c.station(h.at) {
                let f = self.family[i];
                if f == NONE {
                    continue;
                }
                let family = self.out.folk[f as usize].clone();
                let branch = self.branch_at(i);
                self.out.folk.push(Folk {
                    id: h.id,
                    parent: Some(family.id),
                    rank: FolkRank::People,
                    origin: h.at,
                    name: Some(h.name.clone()),
                    branch,
                    ancestry: h
                        .ancestry
                        .as_deref()
                        .and_then(Ancestry::from_key)
                        .unwrap_or(family.ancestry),
                    ..family
                });
                seeds.push((i, f as usize));
            }
        }
        first
    }
    /// Each people holds the ground of its family its front reaches first, faster for
    /// an ancestry that spreads fast, and takes its ways from it.
    fn divide(&mut self, seeds: &[(usize, usize)], first: usize) {
        let sources: Vec<(usize, f64)> = seeds.iter().map(|&(s, _)| (s, 0.)).collect();
        let front = Front {
            chance: self.draw.nth(2),
            roughness: 0.5,
        };
        let family = &self.family;
        let folk = &self.out.folk;
        let claims = front.claims(self.c, &sources, f64::INFINITY, |from, _, next| {
            let f = seeds[from].1;
            (family[next] as usize == f).then(|| folk[first + from].ancestry.leaning().pace)
        });
        for i in 0..self.c.len() {
            if let Some(k) = claims.holder(i) {
                self.out.people[i] = (first + k) as u16;
            }
        }
        let ways: Vec<Ways> = (first..first + seeds.len())
            .map(|k| self.ways_of(k as u16))
            .collect();
        for (folk, w) in self.out.folk[first..].iter_mut().zip(ways) {
            folk.ways = w;
        }
        // A family's folk keep the ways of the people of its homeland.
        for &f in &self.families {
            let id = self.out.folk[f].id;
            if let Some(home) = self
                .out
                .folk
                .iter()
                .find(|p| p.parent == Some(id))
                .map(|p| p.ways.clone())
            {
                self.out.folk[f].ways = home;
            }
        }
    }
    fn within_family(&self, from: &[usize], f: usize) -> super::country::Reach {
        let family = &self.family;
        let sources: Vec<(usize, f64)> = from.iter().map(|&s| (s, 0.)).collect();
        self.c.reach(&sources, f64::INFINITY, &|l| {
            family[l.to as usize] as usize == f
        })
    }
    /// A people's ways, from the ground it holds and its ancestry, with chance.
    fn ways_of(&self, p: u16) -> Ways {
        let folk = &self.out.folk[p as usize];
        let a = folk.ancestry;
        let draw = self.draw.about(&folk.id.to_bytes());
        let family_draw = self.draw.about(&folk.family.to_bytes());
        let land: Vec<usize> = (0..self.c.len())
            .filter(|&i| self.out.people[i] == p)
            .collect();
        let ground = Homeground::of(self.c, &land);
        let livings = self.livings(&land, a, draw);
        let fishing = livings[Living::Fishing as usize];
        let (pattern, urbanism) = settling(&livings, ground.slope, a, draw);
        let crafts = self.practices(&land, a, draw);
        let governance = governance(
            pattern,
            urbanism,
            fishing,
            family_draw.unit([3., 0.]) * 0.7 + draw.unit([3., 1.]) * 0.3,
        );
        let practised = |k: Craft| crafts.iter().find(|p| p.craft == k).map_or(0., |p| p.depth);
        let building = ground.building(pattern, practised(Craft::Greenwood), a, draw);
        let rite = ground.rite(pattern, &practised, draw);
        Ways {
            livings,
            pattern,
            urbanism,
            governance,
            kinship: kinship(pattern, draw),
            building,
            rite,
            terraces: ground.slope > 0.06 && livings[0] > 0.3,
            irrigation: ground.moist < 0.8 && livings[0] > 0.3,
            seafaring: (ground.shore * 2.).min(1.) * (0.4 + fishing),
            crafts,
        }
    }
    /// A people lives as most of its land is lived on: each stretch of its ground by
    /// the living that feeds most there, as its ancestry takes to it, with chance.
    fn livings(&self, land: &[usize], a: Ancestry, draw: Chance) -> [f64; 5] {
        let n = land.len().max(1) as f64;
        let lean: [f64; 5] = std::array::from_fn(|k| {
            a.living(Living::ALL[k]) * (0.4 * draw.signed([k as f64, 0.])).exp()
        });
        let mut livings = [0f64; 5];
        for &i in land {
            let food =
                |l: Living| self.c.supports_living(i, l) * l.density_km2() * lean[l as usize];
            let best = Living::ALL
                .into_iter()
                .max_by(|x, y| food(*x).total_cmp(&food(*y)));
            if let Some(best) = best.filter(|b| food(*b) > 0.) {
                livings[best as usize] += 1.;
            }
        }
        for (k, v) in livings.iter_mut().enumerate() {
            *v += 0.02 * n * lean[k];
        }
        let total: f64 = livings.iter().sum::<f64>().max(1e-9);
        livings.map(|v| v / total)
    }
    /// The crafts a people takes up: those whose medium its land holds, more readily
    /// the more of its land they reach and the more its ancestry is drawn to them.
    /// Keepers need a door; the vow belongs to faith, not to ground.
    fn practices(&self, land: &[usize], a: Ancestry, draw: Chance) -> Vec<Practice> {
        let mut out = vec![];
        for (slot, &craft) in CRAFTS.iter().enumerate() {
            if craft == Craft::Hallowed {
                continue;
            }
            let reached = land
                .iter()
                .filter(|&&i| {
                    if craft == Craft::Veil {
                        self.c.landscape[i][slot] == Some(crate::crafts::LandscapeKind::Door)
                    } else {
                        self.c.craft[i][slot] > 0.15
                    }
                })
                .count() as f64;
            let presence = reached / land.len().max(1) as f64;
            if reached == 0. {
                continue;
            }
            let odds = ((0.3 + 2.5 * presence) * a.craft(craft)).min(0.92);
            if draw.unit([6., slot as f64]) < odds {
                out.push(Practice {
                    craft,
                    depth: (presence.sqrt() * 1.5 * a.craft(craft)).clamp(0.1, 1.),
                });
            }
        }
        out
    }
    /// Where a people's land offers a living it does not lean on, the folk there make a
    /// regional tradition of their own.
    fn traditions(&mut self) {
        let peoples: Vec<u16> = (0..self.out.folk.len() as u16)
            .filter(|&p| self.out.folk[p as usize].rank == FolkRank::People)
            .collect();
        for p in peoples {
            let ways = self.out.folk[p as usize].ways.clone();
            let chief = ways.chief();
            let land: Vec<usize> = (0..self.c.len())
                .filter(|&i| self.out.people[i] == p)
                .collect();
            let mut by: BTreeMap<Living, Vec<usize>> = BTreeMap::new();
            for &i in &land {
                let best = Living::ALL
                    .into_iter()
                    .max_by(|a, b| {
                        (self.c.supports_living(i, *a) * ways.living(*a).max(0.05))
                            .total_cmp(&(self.c.supports_living(i, *b) * ways.living(*b).max(0.05)))
                    })
                    .unwrap_or(chief);
                by.entry(best).or_default().push(i);
            }
            for (living, cells) in by {
                if living == chief
                    || (cells.len() as f64) < TRADITION_SHARE * land.len() as f64
                    || cells.len() < 12
                {
                    continue;
                }
                let people = self.out.folk[p as usize].clone();
                let mut w = people.ways.clone();
                w.livings[living as usize] *= 3.;
                let total: f64 = w.livings.iter().sum();
                w.livings.iter_mut().for_each(|v| *v /= total);
                if living == Living::Herding {
                    w.pattern = Pattern::Mobile;
                    w.building = Building::Hide;
                    w.urbanism *= 0.4;
                }
                let t = self.out.folk.len() as u16;
                self.out.folk.push(Folk {
                    id: child(people.id, &format!("{living:?} tradition")),
                    parent: Some(people.id),
                    rank: FolkRank::Tradition,
                    focus: Some(living),
                    ways: w,
                    name: None,
                    origin: self.c.point(cells[cells.len() / 2]),
                    ..people
                });
                for i in cells {
                    self.out.people[i] = t;
                }
            }
        }
    }
    /// The people of a station's folk node: itself or its tradition's people.
    fn people_slot(&self, f: u16) -> u16 {
        let folk = &self.out.folk[f as usize];
        match folk.rank {
            FolkRank::Tradition => folk
                .parent
                .and_then(|p| self.out.folk.iter().position(|g| g.id == p))
                .map_or(f, |v| v as u16),
            _ => f,
        }
    }
    /// One past: the peoples that grew strong overran their neighbours by land, as far
    /// as their reach held, and the folk they overran stayed beneath them.
    fn past(&mut self) {
        if self.controls.expansion <= 0. {
            return;
        }
        let peoples: Vec<u16> = (0..self.out.folk.len() as u16)
            .filter(|&p| self.out.folk[p as usize].rank == FolkRank::People)
            .collect();
        let size = |p: u16| {
            (0..self.c.len())
                .filter(|&i| self.people_slot_at(i) == Some(p))
                .count()
        };
        let mut ranked: Vec<(u16, f64)> = peoples
            .iter()
            .map(|&p| {
                let w = &self.out.folk[p as usize].ways;
                let drive = match w.governance {
                    Governance::Khanate | Governance::Kingship => 1.,
                    Governance::Temple => 0.6,
                    _ => 0.3,
                };
                (
                    p,
                    order(
                        size(p) as f64 * drive * (0.4 + w.living(Living::Herding)),
                        self.draw.unit([p as f64, 21.]),
                    ),
                )
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let count =
            ((peoples.len() as f64 * 0.3 * self.controls.expansion).round() as usize).max(1);
        let mut expanders = BTreeSet::new();
        for &(p, _) in ranked.iter().take(count) {
            expanders.insert(p);
            self.overrun(p, &expanders);
        }
    }
    fn people_slot_at(&self, i: usize) -> Option<u16> {
        let f = self.out.people[i];
        (f != NONE).then(|| self.people_slot(f))
    }
    fn overrun(&mut self, p: u16, expanders: &BTreeSet<u16>) {
        let own: Vec<usize> = (0..self.c.len())
            .filter(|&i| self.people_slot_at(i) == Some(p))
            .collect();
        let budget = self.controls.expansion * (own.len() as f64 * self.c.s.m.area()).sqrt() * 0.9;
        let sources: Vec<(usize, f64)> = own.iter().map(|&i| (i, 0.)).collect();
        let pace = self.out.folk[p as usize].ancestry.leaning().pace;
        let reach = self.c.reach(&sources, budget, &|l| l.mode == Mode::Land);
        let _ = pace;
        for i in 0..self.c.len() {
            if !reach.cost[i].is_finite() || reach.cost[i] > budget {
                continue;
            }
            let Some(q) = self.people_slot_at(i) else {
                continue;
            };
            if q == p || expanders.contains(&q) {
                continue;
            }
            self.out.former[i] = q;
            self.out.people[i] = p;
            let depth = 1. - reach.cost[i] / budget;
            self.out.minority[i] = q;
            self.out.share[i] = ((0.25 + 0.3 * (1. - depth)) * 255.) as u8;
        }
    }
    /// Along every border the neighbours' folk live among each other, thinning with
    /// travel from the border.
    fn mixing(&mut self) {
        let n = self.c.len();
        let mut sources = vec![];
        let mut foreign = vec![];
        for i in 0..n {
            let Some(p) = self.people_slot_at(i) else {
                continue;
            };
            for l in self.c.links(i) {
                let j = l.to as usize;
                if let Some(q) = self.people_slot_at(j) {
                    if q != p && l.mode == Mode::Land {
                        sources.push((i, 0.));
                        foreign.push(q);
                        break;
                    }
                }
            }
        }
        let scale = CONTACT_M * (0.3 + 1.4 * self.controls.contact);
        let reach = self
            .c
            .reach(&sources, 4. * scale, &|l| l.mode != Mode::Door);
        for i in 0..n {
            let Some(p) = self.people_slot_at(i) else {
                continue;
            };
            let Some(k) = reach.holder(i) else { continue };
            let q = foreign[k];
            if q == p {
                continue;
            }
            let share = 0.45 * (-reach.cost[i] / scale).exp();
            if share * 255. > f64::from(self.out.share[i]) && share > 0.03 {
                self.out.minority[i] = q;
                self.out.share[i] = (share * 255.) as u8;
            }
        }
    }
    /// Each family keeps an ancestral faith turned to what its homeland holds; some
    /// peoples break from it; and faiths carried from a holy place spread over every
    /// people they reach, less far among peoples ruled by their own temples.
    fn faiths(&mut self) {
        let mut faith_of_folk: BTreeMap<u16, u16> = BTreeMap::new();
        for &f in &self.families.clone() {
            let folk = self.out.folk[f].clone();
            let devotion = self.devotion(folk.origin, self.draw.about(&folk.id.to_bytes()));
            let slot = self.out.faiths.len() as u16;
            self.out.faiths.push(Faith {
                id: child(folk.id, "ancestral faith"),
                parent: None,
                devotion,
                origin: folk.origin,
                voice: folk.voice.clone(),
                vow: devotion == Devotion::Walk || self.draw.unit([f as f64, 31.]) < 0.2,
                spreading: false,
                name: None,
            });
            faith_of_folk.insert(f as u16, slot);
        }
        let peoples: Vec<u16> = (0..self.out.folk.len() as u16)
            .filter(|&p| self.out.folk[p as usize].rank == FolkRank::People)
            .collect();
        for (n, &p) in peoples.iter().enumerate() {
            let folk = self.out.folk[p as usize].clone();
            let family = self
                .out
                .folk
                .iter()
                .position(|g| Some(g.id) == folk.parent)
                .unwrap_or(0) as u16;
            let ancestral = faith_of_folk.get(&family).copied().unwrap_or(0);
            let slot = if self.draw.unit([n as f64, 32.]) < 0.3 {
                let parent = self.out.faiths[ancestral as usize].clone();
                let s = self.out.faiths.len() as u16;
                self.out.faiths.push(Faith {
                    id: child(folk.id, "faith"),
                    parent: Some(parent.id),
                    origin: folk.origin,
                    voice: folk.voice.clone(),
                    devotion: self
                        .devotion(folk.origin, self.draw.about(&folk.id.to_bytes()).nth(1)),
                    ..parent
                });
                s
            } else {
                ancestral
            };
            faith_of_folk.insert(p, slot);
        }
        for i in 0..self.c.len() {
            if let Some(p) = self.people_slot_at(i) {
                self.out.faith[i] = faith_of_folk.get(&p).copied().unwrap_or(NONE);
            }
        }
        self.spreading_faiths();
    }
    fn devotion(&self, at: Point, draw: Chance) -> Devotion {
        let mut options = vec![
            (Devotion::Ancestors, 0.6),
            (Devotion::Sky, 0.4),
            (Devotion::Land, 0.4),
            (Devotion::Walk, 0.2),
        ];
        if let Some(i) = self.c.station(at) {
            let near: Vec<usize> = std::iter::once(i)
                .chain(self.c.links(i).iter().map(|l| l.to as usize))
                .collect();
            for (slot, &craft) in CRAFTS.iter().enumerate() {
                let s = near
                    .iter()
                    .map(|&j| f64::from(self.c.craft[j][slot]))
                    .fold(0., f64::max);
                if s > 0.05 {
                    options.push((Devotion::of(craft), 2. * s));
                }
            }
            if self.c.shore(i) {
                options.push((Devotion::Deep, 0.3));
            }
        }
        let weights: Vec<f64> = options.iter().map(|o| o.1).collect();
        options[ticket(draw.unit([0., 33.]), &weights).unwrap_or(0)].0
    }
    fn spreading_faiths(&mut self) {
        if self.controls.faith_reach <= 0. || self.families.len() < 2 {
            return;
        }
        let count =
            ((self.families.len() as f64 * 0.25 * (0.5 + self.controls.faith_reach)).round()
                as usize)
                .max(1);
        let land: Vec<usize> = self.land_stations().collect();
        let mut origins = vec![];
        for n in 0..count {
            let pick = land
                .iter()
                .copied()
                .map(|i| {
                    let holy: f64 = self.c.craft[i].iter().map(|v| f64::from(*v)).sum();
                    let living: f64 = self.c.capacity[i].iter().map(|v| f64::from(*v)).sum();
                    (
                        i,
                        order(
                            (0.15 + holy) * (0.1 + living),
                            self.draw.unit([i as f64, 40. + n as f64]),
                        ),
                    )
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            let Some((i, _)) = pick else { break };
            origins.push(i);
            let Some(p) = self.people_slot_at(i) else {
                continue;
            };
            let folk = self.out.folk[p as usize].clone();
            let devotion = self.devotion(self.c.point(i), self.draw.nth(50 + n as i32));
            self.out.faiths.push(Faith {
                id: child(folk.id, &format!("carried faith {n}")),
                parent: None,
                devotion,
                origin: self.c.point(i),
                voice: folk.voice,
                vow: devotion == Devotion::Walk || self.draw.unit([n as f64, 34.]) < 0.35,
                spreading: true,
                name: None,
            });
        }
        let first = self.out.faiths.len() - origins.len();
        // A carried faith reaches a few peoples beyond its own, not the world: the
        // ancestral faiths hold the rest.
        let span = (land.len() as f64 * self.c.s.m.area()).sqrt();
        let budget = span * (0.05 + 0.3 * self.controls.faith_reach);
        let sources: Vec<(usize, f64)> = origins.iter().map(|&i| (i, 0.)).collect();
        let front = Front {
            chance: self.draw.nth(60),
            roughness: 0.6,
        };
        let c = self.c;
        let claims = front.claims(c, &sources, budget, |_, a, b| {
            let sea = c.link_between(a, b).is_some_and(|l| l.mode == Mode::Sea);
            Some(if sea { 0.5 } else { 1. })
        });
        for i in 0..c.len() {
            let Some(k) = claims.holder(i) else { continue };
            let Some(p) = self.people_slot_at(i) else {
                continue;
            };
            let temple = self.out.folk[p as usize].ways.governance == Governance::Temple;
            let held = if temple { 0.5 } else { 1. };
            if claims.arrival[i] < budget * held {
                self.out.faith[i] = (first + k) as u16;
            }
        }
    }
    fn finish(mut self) -> Result<Cultures, String> {
        // Families whose every station was overrun keep no ground; the tree keeps them
        // as the ancestors of their peoples.
        self.out.extents = Self::extents_of(self.c, &self.out)?;
        Ok(self.out)
    }
    /// The outlines of each people and tradition, language family and faith.
    fn extents_of(c: &Country<'_>, out: &Cultures) -> Result<Vec<Extent>, String> {
        let mut groups: BTreeMap<(Affiliation, Id), Vec<usize>> = BTreeMap::new();
        for i in 0..c.len() {
            let Some(f) = out.folk_at(out.people[i]) else {
                continue;
            };
            let people = out.people_of(f);
            groups
                .entry((Affiliation::Culture, people.id))
                .or_default()
                .push(i);
            if f.rank == FolkRank::Tradition {
                groups
                    .entry((Affiliation::Culture, f.id))
                    .or_default()
                    .push(i);
            }
            groups
                .entry((Affiliation::Language, people.family))
                .or_default()
                .push(i);
            if let Some(d) = out.dialects.get(out.dialect[i] as usize) {
                groups
                    .entry((Affiliation::Dialect, d.branch.id))
                    .or_default()
                    .push(i);
            }
            if let Some(faith) = out.faiths.get(out.faith[i] as usize) {
                groups
                    .entry((Affiliation::Faith, faith.id))
                    .or_default()
                    .push(i);
            }
        }
        let mut extents = vec![];
        for ((kind, id), cells) in groups {
            if let Some(geometry) = c.outline(&cells)? {
                extents.push(Extent { id, kind, geometry });
            }
        }
        Ok(extents)
    }
}
/// A people's land on average: how steep, how near the sea, how wooded, how high, how
/// wet and how cold.
struct Homeground {
    slope: f64,
    shore: f64,
    wood: f64,
    height: f64,
    moist: f64,
    cold: f64,
}
impl Homeground {
    fn of(c: &Country<'_>, land: &[usize]) -> Self {
        let n = land.len().max(1) as f64;
        let mean = |f: &dyn Fn(usize) -> f64| land.iter().map(|&i| f(i)).sum::<f64>() / n;
        Self {
            slope: mean(&|i| f64::from(c.s.land.slope[i])),
            shore: mean(&|i| f64::from(c.shore(i))),
            wood: mean(&|i| f64::from(c.woodland[i])),
            height: mean(&|i| c.height(i)),
            moist: mean(&|i| c.air[i].moisture()),
            cold: mean(&|i| c.air[i].winter_c()),
        }
    }
    /// How a people builds: hides for those who move, living wood for elves who tend
    /// groves, earth in dry country, stone in the hills and for dwarves, timber where
    /// woods are near.
    fn building(&self, pattern: Pattern, greenwood: f64, a: Ancestry, draw: Chance) -> Building {
        if pattern == Pattern::Mobile {
            Building::Hide
        } else if greenwood > 0.4 && a == Ancestry::Elf {
            Building::Living
        } else if self.moist < 0.55 {
            Building::Earth
        } else if self.height > 700. || a == Ancestry::Dwarf {
            Building::Stone
        } else if self.wood > 0.35 || draw.unit([4., 1.]) < 0.4 {
            Building::Timber
        } else {
            Building::Stone
        }
    }
    /// How a people keeps its dead: by the craft it practises deepest that has a rite
    /// for them, or by its way of life and its land's cold.
    fn rite(&self, pattern: Pattern, practised: &dyn Fn(Craft) -> f64, draw: Chance) -> Rite {
        if practised(Craft::Salt) > 0.25 {
            Rite::Salt
        } else if practised(Craft::Aurora) > 0.35 {
            Rite::Ice
        } else if practised(Craft::Fire) > 0.3 || draw.unit([4., 0.]) < 0.2 {
            Rite::Pyre
        } else if pattern == Pattern::Mobile && self.cold < -5. {
            Rite::Exposure
        } else {
            Rite::Burial
        }
    }
}
/// How a people settles and how many of its folk live in towns: herders and foragers
/// move; fisherfolk and most farmers gather into villages, others spread over their
/// fields; a people that gathers enough into towns lives on its cities.
fn settling(livings: &[f64; 5], slope: f64, a: Ancestry, draw: Chance) -> (Pattern, f64) {
    let mobile = smooth(
        0.35,
        0.75,
        livings[Living::Herding as usize] + 0.8 * livings[Living::Foraging as usize],
    );
    let pattern = if draw.unit([1., 0.]) < mobile {
        Pattern::Mobile
    } else if livings[Living::Fishing as usize] > 0.3 || draw.unit([1., 1.]) < 0.55 - slope {
        Pattern::Nucleated
    } else {
        Pattern::Dispersed
    };
    let base = match pattern {
        Pattern::Mobile => 0.03,
        Pattern::Dispersed => 0.08,
        _ => 0.14,
    };
    let urbanism =
        (base * a.leaning().urbanism * (0.5 * draw.signed([2., 0.])).exp()).clamp(0.01, 0.45);
    if urbanism > 0.22 && pattern == Pattern::Nucleated {
        (Pattern::Urban, urbanism)
    } else {
        (pattern, urbanism)
    }
}
fn kinship(pattern: Pattern, draw: Chance) -> Kinship {
    match pattern {
        Pattern::Mobile => Kinship::Clan,
        Pattern::Dispersed => Kinship::Lineage,
        Pattern::Nucleated if draw.unit([5., 0.]) < 0.5 => Kinship::Lineage,
        Pattern::Nucleated => Kinship::Household,
        Pattern::Urban if draw.unit([5., 1.]) < 0.5 => Kinship::Guild,
        Pattern::Urban => Kinship::Household,
    }
}
fn governance(pattern: Pattern, urbanism: f64, fishing: f64, draw: f64) -> Governance {
    use Governance::*;
    let options: &[(Governance, f64)] = match pattern {
        Pattern::Mobile => &[(Khanate, 3.), (Clans, 2.), (Temple, 0.4)],
        Pattern::Dispersed => &[(Clans, 2.), (Council, 2.), (Kingship, 1.), (Temple, 0.5)],
        Pattern::Nucleated => &[
            (Kingship, 2.5),
            (Council, 1.),
            (Temple, 1.),
            (Merchants, 0.4),
        ],
        Pattern::Urban => &[
            (Merchants, 2.),
            (Kingship, 2.),
            (Temple, 1.),
            (Council, 0.6),
        ],
    };
    let weights: Vec<f64> = options
        .iter()
        .map(|(g, w)| {
            if *g == Merchants {
                w + 4. * fishing + 3. * urbanism
            } else {
                *w
            }
        })
        .collect();
    options[ticket(draw, &weights).unwrap_or(0)].0
}
/// The ways a family's folk are given before their peoples part: its homeland people's
/// ways replace them once the peoples are laid down.
fn placeholder_ways() -> Ways {
    Ways {
        livings: [0.2; 5],
        pattern: Pattern::Nucleated,
        urbanism: 0.1,
        governance: Governance::Council,
        kinship: Kinship::Lineage,
        building: Building::Timber,
        rite: Rite::Burial,
        crafts: vec![],
        terraces: false,
        irrigation: false,
        seafaring: 0.,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecology::{Landscape, Soils};
    use atlas_gis::geometry::NativeGeos;

    /// One family's folk over farmland farm and stay put; its people on herding range
    /// beside them herd and move with the herds, and the two peoples hold their own land.
    #[test]
    fn a_people_lives_as_its_land_is_lived_on() {
        let k = NativeGeos::new(0.001).unwrap();
        let land = Landscape::flat(40, 6, 2_000.);
        let soils = Soils::default();
        let mut c = Country::laid(&k, &land, &soils).unwrap();
        for (i, cap) in c.capacity.iter_mut().enumerate() {
            *cap = if i % 40 < 20 {
                [0.9, 0.3, 0., 0.2, 0.]
            } else {
                [0.02, 0.9, 0., 0.1, 0.]
            };
        }
        let steppe = Id::from_name("steppe folk");
        let controls = CultureControls {
            diversity: 0.,
            homelands: vec![Homeland {
                id: steppe,
                name: "Steppe".into(),
                at: c.point(3 * 40 + 35),
                ancestry: None,
            }],
            ..Default::default()
        };
        let mut b = Builder::new(&c, Lineage::of_world(42), 7, &controls);
        b.families(None).unwrap();
        b.peoples();
        let peoples: Vec<&Folk> = b
            .out
            .folk
            .iter()
            .filter(|f| f.rank == FolkRank::People)
            .collect();
        assert_eq!(peoples.len(), 2);
        let herders = peoples.iter().find(|f| f.id == steppe).unwrap();
        let farmers = peoples.iter().find(|f| f.id != steppe).unwrap();
        assert_eq!(herders.ways.chief(), Living::Herding);
        assert_eq!(herders.ways.pattern, Pattern::Mobile);
        assert_eq!(farmers.ways.chief(), Living::Cultivation);
        assert_ne!(farmers.ways.pattern, Pattern::Mobile);
        let held = |id: Id, east: bool| {
            (0..c.len())
                .filter(|&i| {
                    (i % 40 >= 20) == east && b.out.folk[b.out.people[i] as usize].id == id
                })
                .count()
        };
        assert!(
            held(steppe, true) > 3 * held(steppe, false),
            "the herders hold the range"
        );
    }
}
