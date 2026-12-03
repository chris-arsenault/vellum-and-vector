//! The language families of a world before any people are placed on it: where each
//! family's homeland lay and how far its speech spread over the land. Lowlands, valleys,
//! rivers and coasts carried speech; ranges, deserts and ice held it back, and seas let it
//! across only slowly. Each family speaks with its own voice. Later peoples' languages
//! descend from the family of the ground they settle, and the oldest names of rivers,
//! ranges and seas come from these families.
use crate::{
    chance::{ticket, Chance, Front},
    crafts::{lattice::Lattice, Ground},
    hydrology::{StationGrid, WaterNetwork},
    spatial::Point,
};
use atlas_map::Id;
use serde::{Deserialize, Serialize};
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
/// it back, and the sea lets it across slowly.
const ALONG_RIVERS: f64 = 1.6;
const ACROSS_SEA: f64 = 0.25;
const HIGH_GROUND_M: f64 = 1_200.;
const DRY_RAIN_MM: f64 = 250.;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LanguageControls {
    /// More families toward two, fewer toward nought.
    pub diversity: f64,
}
impl Default for LanguageControls {
    fn default() -> Self {
        Self { diversity: 1. }
    }
}

/// A language family: its homeland, the voice it speaks with, and the land its speech
/// reached.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Family {
    pub id: Id,
    pub homeland: Point,
    pub voice: Voice,
}
/// How a family sounds: an atlas naming culture, and a seed that keeps its names apart
/// from another family's on the same culture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub culture: String,
    pub seed: u64,
}
/// The language families of a map and which family each station's ground belongs to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageFamilies {
    pub families: Vec<Family>,
    pub grid: Option<StationGrid>,
    /// Each station's family, as an index into `families`: on land the family whose
    /// speech reached it first, at sea the family of its nearest shore; none where neither
    /// reached.
    pub ground: Vec<Option<u16>>,
}
impl LanguageFamilies {
    /// The family whose speech reached `p` first, or at sea the family of the nearest
    /// shore, whose speakers named its waters.
    pub fn at(&self, p: Point) -> Option<&Family> {
        let grid = self.grid.as_ref()?;
        let c = grid.around(p)?;
        let (i, _) = c.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        self.ground
            .get(*i)
            .copied()
            .flatten()
            .map(|f| &self.families[f as usize])
    }
    /// Spread the families of a world from their homelands over its ground.
    pub(crate) fn spread(
        g: &Ground<'_>,
        water: &WaterNetwork,
        c: &LanguageControls,
    ) -> Result<Self, String> {
        let l = Lattice::new(g);
        let rivers = river_stations(&l, water);
        let homelands = homelands(&l, &rivers, c);
        let first = settle(&l, &rivers, &homelands);
        let voices = voices(&l, &first, homelands.len(), g.seed);
        let families = homelands
            .iter()
            .zip(voices)
            .map(|(&home, voice)| Family {
                id: g.d.id("language family", home),
                homeland: g.m.points[home],
                voice,
            })
            .collect();
        Ok(Self {
            families,
            grid: Some(g.m.grid(g.d.wrap)),
            ground: shores(&l, first),
        })
    }
}
/// The sea's stations take the family of their nearest shore, by distance across the
/// lattice; land keeps the family that reached it.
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
    let mild = (-((s.climate.temperature_c - 15.) / 10.).powi(2)).exp();
    let watered = (s.climate.rainfall_mm_year / 800.).min(1.);
    let low = (-s.height.max(0.) / 800.).exp();
    mild * watered * low * if rivers[i] { 1.5 } else { 1. }
}
/// Homelands drawn by chance in proportion to how habitable the ground is, as many as
/// the land holds, never close to another.
fn homelands(l: &Lattice<'_, '_>, rivers: &[bool], c: &LanguageControls) -> Vec<usize> {
    let land = (0..l.len()).filter(|&i| l.land(i)).count() as f64 * l.g.m.area();
    let share = LAND_PER_FAMILY_M2 / c.diversity.max(0.05);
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
    chosen
}
/// Which homeland's speech reached each station first, on rough fronts that cross easy
/// ground fast and hard ground slowly.
fn settle(l: &Lattice<'_, '_>, rivers: &[bool], homelands: &[usize]) -> Vec<Option<u16>> {
    let sites = &l.g.m.sites;
    let pace = |_: usize, j: usize| -> Option<f64> {
        if l.sea(j) {
            return Some(ACROSS_SEA);
        }
        if !l.land(j) {
            return None;
        }
        let s = sites[j];
        let high = (1. - s.height.max(0.) / HIGH_GROUND_M).max(0.15);
        let dry = (s.climate.rainfall_mm_year / DRY_RAIN_MM).clamp(0.25, 1.);
        let cold = ((s.climate.temperature_c + 10.) / 15.).clamp(0.2, 1.);
        Some(high * dry * cold * if rivers[j] { ALONG_RIVERS } else { 1. })
    };
    let mut first = vec![None; l.len()];
    let mut best = vec![f64::INFINITY; l.len()];
    for (n, &home) in homelands.iter().enumerate() {
        let front = Front {
            chance: Chance::for_seed(l.g.seed, "language fronts").nth(n as i32),
            roughness: ROUGHNESS,
        };
        let arrival = front.arrivals(l, &[home], f64::INFINITY, pace);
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
