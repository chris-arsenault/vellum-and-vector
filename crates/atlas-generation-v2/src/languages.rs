//! The language families of a world before any people are placed on it, as a short
//! history of its ground. What it makes, how many, and why:
//!
//! - **An old layer of families**, about one for every `LAND_PER_FAMILY_M2` of land,
//!   more as `diversity` rises. Each homeland lies on livable ground (mild, watered, low,
//!   best of all by a river), never nearer another than `HOMELAND_SPACING` of a family's
//!   share, and keeps the ground that made it livable. Speech spread from each homeland
//!   on a rough front: fastest along rivers and over low ground, slower over high, dry or
//!   cold ground, slowest across the sea. The first speech to arrive holds the ground.
//! - **A few expansions**, as many as `expansions` asks where families can reach one
//!   another's ground. Before each, the family with the most livable ground of other
//!   families within its reach is likeliest to expand next; the first is the oldest. An
//!   expansion carries its speech `EXPANSION_REACH` homeland-widths over
//!   easy ground from all the ground it holds, overrunning older speech. An expanding
//!   people moves with its fields and herds, so heights, drylands, cold and sea slow it
//!   far more than they slowed the first spread (`EXPANSION_CONTRAST`). Each expansion
//!   keeps the families it overran and how much of their ground it took.
//! - **Pockets**: where an expansion stalled in highland, desert, cold or across water,
//!   the older family survives as a relict and keeps the refuge that sheltered it. A
//!   pocket smaller than `SPEECH_KM2` does not survive: its speakers took up the speech
//!   around them.
//! - **Branches**: a family parts into about one branch (dialect) for every
//!   `branches::SHARE` of a family's share of land it holds, and one more for each piece
//!   of its ground cut off from the rest. Branches part where travel between them is
//!   longest, across water and heights. Each keeps what set it apart: a strait, a
//!   range, a refuge, or distance alone, on its own family's ground or on ground an
//!   expansion took.
//!
//! The sea takes the speech of its nearest shore. Beside the speech each ground holds
//! now, it keeps the old family that first spoke there, so the land's own places keep
//! their oldest names. Later peoples descend from the family and branch of the ground
//! they settle. A refined map speaks its parent's languages.
use crate::{
    chance::{order, ticket, Chance, Front},
    crafts::{lattice::Lattice, Ground},
    hydrology::{Site, StationGrid, WaterNetwork},
    spatial::Point,
};
use atlas_map::Id;
use serde::{Deserialize, Serialize};
mod branches;
mod history;
#[cfg(test)]
mod tests;

/// The voices language families speak with: the atlas naming cultures, each built on a
/// corpus of real place names.
pub const VOICES: [&str; 5] = ["marches", "costa", "fjords", "wadis", "isles"];
/// Square metres of land a family's homeland stands for, before the diversity control,
/// and how near another homeland may lie, as a share of the side of that much land.
const LAND_PER_FAMILY_M2: f64 = 7.0e11;
const HOMELAND_SPACING: f64 = 0.6;
/// How unevenly speech advances: toward one it runs ahead along easy ground and hangs
/// back elsewhere, so borders wander.
const ROUGHNESS: f64 = 0.5;
/// How readily speech crosses ground: rivers carry it, height, dry ground and cold hold
/// it back, and the sea lets it across slowly. A river is one station wide, so speech
/// running along it has no quicker cells to choose, while a rough front over open
/// ground finds its quickest way through many; this pace carries speech along a river
/// about half again as fast as over open plain.
const ALONG_RIVERS: f64 = 2.4;
const ACROSS_SEA: f64 = 0.25;
const HIGH_GROUND_M: f64 = 1_200.;
const DRY_RAIN_MM: f64 = 250.;
/// Livable ground for a homeland. The mean warmth of the temperate lands, best for
/// fields and herds, falling off over this many degrees either side.
const MILD_C: f64 = 15.;
const MILD_SPAN_C: f64 = 10.;
/// Rain enough to farm without leading water to the fields; less is livable in
/// proportion.
const WATERED_MM: f64 = 800.;
/// Each this many metres of height makes ground about a third as livable: shorter
/// seasons, thinner soils, harder going.
const LOW_M: f64 = 800.;
/// A river's water, fish and passage make its banks half again as livable.
const BY_RIVER: f64 = 1.5;
/// Families that expand, unless an author asks otherwise: a few, so that most stay put.
const EXPANSIONS: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LanguageControls {
    /// More, smaller families and branches toward two and beyond, fewer toward nought.
    pub diversity: f64,
    /// How many families expanded over older speech.
    pub expansions: u32,
}
impl Default for LanguageControls {
    fn default() -> Self {
        Self {
            diversity: 1.,
            expansions: EXPANSIONS,
        }
    }
}

/// A language family: its homeland, the voice it speaks with, its history and how much
/// of the land it first held it holds still.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Family {
    pub id: Id,
    pub homeland: Point,
    pub voice: Voice,
    /// The ground that made its homeland livable.
    pub homeground: Homeground,
    /// Its expansion over older speech, if it expanded.
    pub expansion: Option<Expansion>,
    /// The share of the land it first held that it holds now.
    pub kept: f64,
}
/// The ground of a homeland: what made it livable.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Homeground {
    pub temperature_c: f64,
    pub rainfall_mm: f64,
    pub height_m: f64,
    pub river: bool,
}
/// A family's expansion: when, how far, and whose speech it overran.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expansion {
    /// First, second… among the world's expansions, oldest first.
    pub order: u32,
    pub years_ago: f64,
    /// Metres of easy ground its speech was carried over.
    pub reach_m: f64,
    pub overran: Vec<Overrun>,
}
/// A family an expansion overran, and the share of the ground it held then that the
/// expansion took.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overrun {
    pub family: Id,
    pub share: f64,
}
/// A branch of a family's speech, a dialect: where its centre lies, its own voice and
/// what set it apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub id: Id,
    /// The family it belongs to, as an index into `families`.
    pub family: u16,
    pub centre: Point,
    pub voice: Voice,
    pub cause: BranchCause,
}
/// What set a branch apart from the rest of its family.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BranchCause {
    /// The speech of the homeland.
    Core,
    /// Distance: ground far from every other branch. `over` is the family whose speech
    /// it replaced, where the ground was taken in an expansion.
    Frontier { over: Option<Id> },
    /// Ground across the sea from the rest of the family.
    AcrossSea,
    /// Ground beyond a range, with the height of the heights between.
    Range { height_m: f64 },
    /// What is left of a family an expansion overran, kept by a refuge.
    Relict { refuge: Refuge },
}
/// What sheltered a relict speech from an expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refuge {
    Highland,
    Desert,
    Cold,
    Island,
    /// Nothing in the ground: the expansion's reach ran out there.
    Holdout,
}
/// How a family sounds: an atlas naming culture, and a seed that keeps its names apart
/// from another family's on the same culture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub culture: String,
    pub seed: u64,
}
/// The language families of a map, their branches, and which family and branch each
/// station's ground speaks.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageFamilies {
    pub families: Vec<Family>,
    pub branches: Vec<Branch>,
    /// How many families the land called for; fewer were made where homelands found
    /// no room apart.
    pub wanted: u32,
    pub grid: Option<StationGrid>,
    /// Each station's family now, as an index into `families`; at sea, its nearest
    /// shore's; none where no speech reached.
    pub ground: Vec<Option<u16>>,
    /// The old family that first spoke at each station.
    pub oldest: Vec<Option<u16>>,
    /// Each station's branch, as an index into `branches`.
    pub speech: Vec<Option<u16>>,
}
impl LanguageFamilies {
    fn station(&self, p: Point) -> Option<usize> {
        let c = self.grid.as_ref()?.around(p)?;
        c.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|v| v.0)
    }
    fn family(&self, of: &[Option<u16>], p: Point) -> Option<&Family> {
        let i = self.station(p)?;
        of.get(i)
            .copied()
            .flatten()
            .map(|f| &self.families[f as usize])
    }
    /// The family spoken at `p` now, or at sea the family of the nearest shore.
    pub fn at(&self, p: Point) -> Option<&Family> {
        self.family(&self.ground, p)
    }
    /// The old family that first spoke at `p`, whose speakers named its land and waters.
    pub fn first_at(&self, p: Point) -> Option<&Family> {
        self.family(&self.oldest, p)
    }
    /// The branch of its family spoken at `p`.
    pub fn branch_at(&self, p: Point) -> Option<&Branch> {
        let i = self.station(p)?;
        self.speech
            .get(i)
            .copied()
            .flatten()
            .map(|b| &self.branches[b as usize])
    }
    /// The families of a world laid down from their homelands, expanded, and parted into
    /// branches over its ground.
    pub(crate) fn spread(
        g: &Ground<'_>,
        water: &WaterNetwork,
        c: &LanguageControls,
    ) -> Result<Self, String> {
        if !(c.diversity.is_finite() && c.diversity > 0.) {
            return Err("Language diversity must be above nought".into());
        }
        let l = Lattice::new(g);
        let rivers = river_stations(&l, water);
        let share = share_m2(c);
        let (homelands, wanted) = homelands(&l, &rivers, share);
        let mut oldest = settle(&l, &rivers, &homelands);
        history::absorb(&l, &mut oldest);
        let voices = voices(&l, &oldest, homelands.len(), g.seed);
        let mut families: Vec<Family> = homelands
            .iter()
            .zip(voices)
            .map(|(&home, voice)| Family {
                id: g.d.id("language family", home),
                homeland: g.m.points[home],
                voice,
                homeground: homeground(&l, &rivers, home),
                expansion: None,
                kept: 1.,
            })
            .collect();
        let mut ground = oldest.clone();
        history::expand(&l, &rivers, &mut ground, &mut families, c, share);
        let (branches, speech) = branches::part(
            &l,
            &rivers,
            &ground,
            &oldest,
            &families,
            branches::SHARE * share,
        );
        Ok(Self {
            families,
            branches,
            wanted,
            grid: Some(g.m.grid(g.d.wrap)),
            ground: shores(&l, ground),
            oldest: shores(&l, oldest),
            speech: shores(&l, speech),
        })
    }
}
/// Square metres of land one old family stands for at this diversity.
fn share_m2(c: &LanguageControls) -> f64 {
    LAND_PER_FAMILY_M2 / c.diversity.max(0.05)
}
/// The sea's stations take the speech of their nearest shore, by distance across the
/// lattice; land keeps its own.
fn shores(l: &Lattice<'_, '_>, mut ground: Vec<Option<u16>>) -> Vec<Option<u16>> {
    use std::{cmp::Reverse, collections::BinaryHeap};
    let mut best = vec![f64::INFINITY; l.len()];
    let mut queue = BinaryHeap::new();
    for (i, f) in ground.iter().enumerate() {
        if f.is_some() {
            best[i] = 0.;
            queue.push((Reverse(Metres(0.)), i));
        }
    }
    while let Some((Reverse(Metres(d)), i)) = queue.pop() {
        if d > best[i] {
            continue;
        }
        for (j, step) in l.neighbors(i) {
            if l.sea(j) && d + step < best[j] {
                best[j] = d + step;
                ground[j] = ground[i];
                queue.push((Reverse(Metres(d + step)), j));
            }
        }
    }
    ground
}
/// A distance ordered for the shore search.
#[derive(PartialEq)]
struct Metres(f64);
impl Eq for Metres {}
impl PartialOrd for Metres {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Metres {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}
fn river_stations(l: &Lattice<'_, '_>, water: &WaterNetwork) -> Vec<bool> {
    let mut on = vec![false; l.len()];
    for r in water.reaches.iter().filter(|r| r.perennial) {
        for i in l.along(&r.geometry) {
            on[i] = true;
        }
    }
    on
}
/// How well a station's ground suits a people to settle and multiply: mild, watered,
/// low, by a river.
fn habitable(l: &Lattice<'_, '_>, rivers: &[bool], i: usize) -> f64 {
    if !l.land(i) {
        return 0.;
    }
    let s = l.g.m.sites[i];
    let mild = (-((s.climate.temperature_c - MILD_C) / MILD_SPAN_C).powi(2)).exp();
    let watered = (s.climate.rainfall_mm_year / WATERED_MM).min(1.);
    let low = (-s.height.max(0.) / LOW_M).exp();
    mild * watered * low * if rivers[i] { BY_RIVER } else { 1. }
}
fn homeground(l: &Lattice<'_, '_>, rivers: &[bool], i: usize) -> Homeground {
    let s = l.g.m.sites[i];
    Homeground {
        temperature_c: s.climate.temperature_c,
        rainfall_mm: s.climate.rainfall_mm_year,
        height_m: s.height,
        river: rivers[i],
    }
}
/// Homelands drawn by chance in proportion to how habitable the ground is, as many as
/// the land holds, never close to another; and how many the land called for.
fn homelands(l: &Lattice<'_, '_>, rivers: &[bool], share: f64) -> (Vec<usize>, u32) {
    let land = (0..l.len()).filter(|&i| l.land(i)).count() as f64 * l.g.m.area();
    let count = (land / share).round().max(1.) as usize;
    let spacing = HOMELAND_SPACING * share.sqrt();
    let mut weights: Vec<f64> = (0..l.len()).map(|i| habitable(l, rivers, i)).collect();
    let draw = Chance::for_seed(l.g.seed, "language homelands");
    let mut chosen = vec![];
    for n in 0..count {
        let Some(home) = ticket(draw.unit([n as f64, 0.]), &weights) else {
            break;
        };
        chosen.push(home);
        for (i, w) in weights.iter_mut().enumerate() {
            if l.distance(home, i) < spacing {
                *w = 0.;
            }
        }
    }
    (chosen, count as u32)
}
/// How readily speech enters a station's ground, by what holds it back: height,
/// drought and cold, each from nought to one.
#[derive(Clone, Copy)]
struct Going {
    high: f64,
    dry: f64,
    cold: f64,
}
impl Going {
    fn of(s: &Site) -> Self {
        Self {
            high: (1. - s.height.max(0.) / HIGH_GROUND_M).max(0.15),
            dry: (s.climate.rainfall_mm_year / DRY_RAIN_MM).clamp(0.25, 1.),
            cold: ((s.climate.temperature_c + 10.) / 15.).clamp(0.2, 1.),
        }
    }
    fn pace(self) -> f64 {
        self.high * self.dry * self.cold
    }
}
/// How fast speech crosses into station `j`, in distance a unit of time: nothing where
/// it cannot.
fn pace(l: &Lattice<'_, '_>, rivers: &[bool], j: usize) -> Option<f64> {
    if l.sea(j) {
        return Some(ACROSS_SEA);
    }
    if !l.land(j) {
        return None;
    }
    let going = Going::of(&l.g.m.sites[j]).pace();
    Some(going * if rivers[j] { ALONG_RIVERS } else { 1. })
}
/// Which homeland's speech reached each station first, on rough fronts that cross easy
/// ground fast and hard ground slowly.
fn settle(l: &Lattice<'_, '_>, rivers: &[bool], homelands: &[usize]) -> Vec<Option<u16>> {
    let mut first = vec![None; l.len()];
    let mut best = vec![f64::INFINITY; l.len()];
    for (n, &home) in homelands.iter().enumerate() {
        let front = Front {
            chance: Chance::for_seed(l.g.seed, "language fronts").nth(n as i32),
            roughness: ROUGHNESS,
        };
        let arrival = front.arrivals(l, &[home], f64::INFINITY, |_, j| pace(l, rivers, j));
        for i in (0..l.len()).filter(|&i| l.land(i)) {
            if arrival[i] < best[i] {
                best[i] = arrival[i];
                first[i] = Some(n as u16);
            }
        }
    }
    first
}
/// A voice for each family, drawn by chance from the naming cultures so that families
/// whose lands touch sound different where the cultures allow.
fn voices(l: &Lattice<'_, '_>, first: &[Option<u16>], count: usize, seed: u64) -> Vec<Voice> {
    let mut touching = vec![std::collections::BTreeSet::new(); count];
    for i in 0..l.len() {
        let Some(a) = first[i] else { continue };
        for (j, _) in l.neighbors(i) {
            if let Some(b) = first[j].filter(|&b| b != a) {
                touching[a as usize].insert(b as usize);
            }
        }
    }
    let draw = Chance::for_seed(seed, "language voices");
    let mut voices: Vec<Voice> = vec![];
    for (n, neighbours) in touching.iter().enumerate() {
        let taken: Vec<&str> = neighbours
            .iter()
            .filter_map(|&m| voices.get(m).map(|v| v.culture.as_str()))
            .collect();
        let weights: Vec<f64> = VOICES
            .iter()
            .map(|v| if taken.contains(v) { 0.05 } else { 1. })
            .collect();
        let pick = ticket(draw.unit([n as f64, 1.]), &weights).unwrap_or(0);
        voices.push(Voice {
            culture: VOICES[pick].into(),
            seed: seed ^ (n as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        });
    }
    voices
}
/// The groups of land stations joined to one another through stations `member` holds.
fn components(l: &Lattice<'_, '_>, member: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
    let mut seen = vec![false; l.len()];
    let mut out = vec![];
    for start in 0..l.len() {
        if seen[start] || !l.land(start) || !member(start) {
            continue;
        }
        seen[start] = true;
        let mut group = vec![start];
        let mut k = 0;
        while k < group.len() {
            let i = group[k];
            k += 1;
            for (j, _) in l.neighbors(i) {
                if !seen[j] && l.land(j) && member(j) {
                    seen[j] = true;
                    group.push(j);
                }
            }
        }
        out.push(group);
    }
    out
}
/// Stations a speech needs to survive on its own.
fn least_stations(l: &Lattice<'_, '_>) -> usize {
    (history::SPEECH_KM2 * 1e6 / l.g.m.area()).ceil() as usize
}
/// Families ranked by `weight`, with chance: the heaviest likeliest first.
fn ranked(weights: &[f64], draw: Chance) -> Vec<usize> {
    let mut keyed: Vec<(usize, f64)> = weights
        .iter()
        .enumerate()
        .map(|(f, &w)| (f, order(w, draw.unit([f as f64, 2.]))))
        .collect();
    keyed.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    keyed.into_iter().map(|(f, _)| f).collect()
}
