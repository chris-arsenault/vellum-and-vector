//! Danger: how likely people crossing a place are to meet harm from its wildlife, and
//! from what. Each dangerous kind adds the chance of meeting it, by how thickly it lives
//! there and how dangerous it is: a harmful kind where it is thickest harms about one
//! crossing in four, a deadly one every crossing. A creature of legend is met across its
//! territory, surely at its lair and less toward the territory's edge: a place takes its
//! mean over the ground the territory covers — a third, the mean of a cone over its disc,
//! times the share of the place it covers — and a point its own, by its distance from
//! the lair. Chances combine as independent meetings, so ground with a dragon over it is
//! dangerous whatever else lives there, and ground with many lesser dangers adds up. The
//! kind most to fear in a place is the one most likely met there.
//!
//! A natural region where harm is more likely than not under one kind is dangerous
//! country; such regions of one kind that meet are one stretch of it, edged by the
//! regions' edges.
use super::*;

/// The share of crossings that meet a harmful kind where it lives most thickly: one in
/// four meets a wolf pack or a viper where the land is full of them.
const HARMS_MET: f64 = 0.25;
/// The share that meet a deadly one there: every crossing meets something that kills.
const KILLS_MET: f64 = 1.;
/// The chance of meeting harm from which ground is dangerous country: more likely than not.
const DANGEROUS_AT: f64 = 0.5;
/// The mean of a cone over its disc: a lair's danger, sure at its centre and none at its
/// territory's edge, spread over the territory.
const CONE_MEAN: f64 = 1. / 3.;

/// A lair as danger reads it: where it is, how far its holder ranges, how surely it is
/// met at its centre, and its kind.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Den {
    at: Point,
    reach: f64,
    met: f64,
    kind: u16,
}
/// The chance of meeting harm crossing some ground, and the kind most to fear there.
pub type Threat = (f64, Option<Id>);
/// How dangerous each place of a map is, and from what.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Danger {
    /// The chance, nought to one, that crossing each place meets harm, in the order of
    /// the map's places.
    how: Vec<f32>,
    /// The kind most to fear in each place, one past its place in `kinds`; nought where
    /// nothing is.
    from: Vec<u16>,
    /// The dangerous kinds of the map.
    kinds: Vec<Id>,
    /// The lairs of creatures of legend, met by distance.
    #[serde(default)]
    dens: Vec<Den>,
}
impl Danger {
    /// The chance of meeting harm crossing the ground at `p`, and the kind most to fear
    /// there: the place's wildlife, and each lair by the distance from it.
    pub fn at(
        &self,
        places: &Places<'_>,
        natural: &NaturalRegions,
        p: Point,
    ) -> Result<Option<Threat>, String> {
        let Some(place) = places.at(p)? else {
            return Ok(None);
        };
        let i = match place {
            Place::Region(r) => r,
            Place::Body(b) => natural.regions.len() + b,
        };
        let mut spared = 1. - f64::from(self.how.get(i).copied().unwrap_or(0.));
        let mut worst = (0., self.from.get(i).copied().unwrap_or(0));
        for den in &self.dens {
            let near = 1. - (den.at[0] - p[0]).hypot(den.at[1] - p[1]) / den.reach;
            let chance = den.met * near.max(0.);
            spared *= 1. - chance.min(1.);
            if chance > worst.0 {
                worst = (chance, den.kind);
            }
        }
        let from = Some(worst.1).filter(|&k| k > 0);
        Ok(Some((
            1. - spared,
            from.map(|k| self.kinds[k as usize - 1]),
        )))
    }
}
/// Ground where harm is more likely than not, and the kind most to fear in it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dangerous {
    pub id: Id,
    pub species: Id,
    pub peril: Peril,
    /// The mean chance of meeting harm crossing it.
    pub how: f64,
    pub geometry: Geometry,
}
/// The share of crossings that meet a kind of `peril` where it lives most thickly.
fn met(peril: Peril) -> f64 {
    match peril {
        Peril::Harms => HARMS_MET,
        Peril::Kills => KILLS_MET,
    }
}
/// What danger is laid from: the map's places, its animals and how thickly each lives,
/// and its lairs.
pub(super) struct Menace<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub ground: &'a super::fauna::Ground,
    pub biota: &'a Biota,
    pub animals: &'a [&'a Species],
    pub density: &'a [Vec<f32>],
    pub lairs: &'a [Lair],
}
impl Menace<'_> {
    /// The danger of each place.
    pub fn danger(&self) -> Result<Danger, String> {
        let n = self.ground.len();
        let mut kinds: Vec<Id> = vec![];
        // The chance of not meeting harm, and the most likely kind met and its chance.
        let mut spared = vec![1f64; n];
        let mut worst: Vec<(f64, u16)> = vec![(0., 0); n];
        let mark = |kinds: &mut Vec<Id>, id: Id| -> u16 {
            match kinds.iter().position(|&x| x == id) {
                Some(k) => k as u16 + 1,
                None => {
                    kinds.push(id);
                    kinds.len() as u16
                }
            }
        };
        let mut add = |i: usize, chance: f64, kind: u16| {
            if chance <= 0. {
                return;
            }
            spared[i] *= 1. - chance.min(1.);
            if chance > worst[i].0 {
                worst[i] = (chance, kind);
            }
        };
        for (k, sp) in self.animals.iter().enumerate() {
            let Some(peril) = sp.peril() else {
                continue;
            };
            if sp.counted.is_some() || self.density[k].is_empty() {
                continue;
            }
            let kind = mark(&mut kinds, sp.id);
            for (i, &d) in self.density[k].iter().enumerate() {
                add(i, f64::from(d) * met(peril), kind);
            }
        }
        let shapes: Vec<Geometry> = self
            .natural
            .every_place()
            .map(|p| self.natural.shape(p).0.clone())
            .collect();
        let mut dens = vec![];
        for l in self.lairs {
            let Some(sp) = self.biota.species_of(l.species) else {
                continue;
            };
            let (Some(peril), Some(counted)) = (sp.peril(), sp.counted) else {
                continue;
            };
            let kind = mark(&mut kinds, sp.id);
            // Sure at the lair, less toward the edge of a territory of its size.
            let reach = (counted.territory_km2 * 1e6 / std::f64::consts::PI).sqrt();
            let under = self.d.k.intersection_areas(&l.geometry, &shapes)?;
            for (i, &a) in under.iter().enumerate() {
                let km2 = self.natural.shape(self.ground.place(self.natural, i)).1;
                if a > 0. && km2 > 0. {
                    let share = (a / 1e6 / km2).min(1.);
                    add(i, met(peril) * CONE_MEAN * share, kind);
                }
            }
            dens.push(Den {
                at: l.at,
                reach,
                met: met(peril),
                kind,
            });
        }
        Ok(Danger {
            how: spared.iter().map(|s| (1. - s) as f32).collect(),
            from: worst.iter().map(|w| w.1).collect(),
            kinds,
            dens,
        })
    }
    /// The dangerous country of `danger`: natural regions where harm is more likely than
    /// not under one kind, those of one kind that meet joined, where the stretch is at
    /// least the map's least region. Its edges are the regions' edges.
    pub fn country(&self, danger: &Danger) -> Result<Vec<Dangerous>, String> {
        let k = self.d.k;
        let regions = &self.natural.regions;
        let mut by_kind = std::collections::BTreeMap::<u16, Vec<usize>>::new();
        for n in 0..regions.len() {
            if danger.from[n] > 0 && f64::from(danger.how[n]) >= DANGEROUS_AT {
                by_kind.entry(danger.from[n]).or_default().push(n);
            }
        }
        let mut out = vec![];
        for (mark, held) in by_kind {
            let id = danger.kinds[mark as usize - 1];
            let Some(peril) = self.biota.species_of(id).and_then(Species::peril) else {
                continue;
            };
            let shapes: Vec<Geometry> = held.iter().map(|&n| regions[n].geometry.clone()).collect();
            let Some(whole) = union(k, &shapes)?.and_then(atlas_map::regions::polygon) else {
                continue;
            };
            for part in polygons(whole) {
                let inside: Vec<usize> = held
                    .iter()
                    .copied()
                    .filter(|&n| {
                        k.interior_position(&regions[n].geometry)
                            .and_then(|p| k.covers_points(&part, &[p]))
                            .is_ok_and(|c| c[0])
                    })
                    .collect();
                let Some(&largest) = inside
                    .iter()
                    .max_by(|&&a, &&b| regions[a].area_km2.total_cmp(&regions[b].area_km2))
                else {
                    continue;
                };
                let ground: f64 = inside.iter().map(|&n| regions[n].area_km2).sum();
                // A stretch smaller than the map's least region is below what it maps.
                if ground < self.natural.least_km2 {
                    continue;
                }
                let how = inside
                    .iter()
                    .map(|&n| f64::from(danger.how[n]) * regions[n].area_km2)
                    .sum::<f64>()
                    / ground.max(f64::MIN_POSITIVE);
                // The country is where harm is surest across its regions.
                let at = Id::v5(regions[largest].id, &id.to_bytes());
                let harm = |n: usize| f64::from(danger.how[n]);
                let Some(geometry) = super::heart(self.d, self.natural, &part, &inside, &harm, at)?
                else {
                    continue;
                };
                out.push(Dangerous {
                    id: at,
                    species: id,
                    peril,
                    how,
                    geometry,
                });
            }
        }
        Ok(out)
    }
}
/// The polygons of an area.
fn polygons(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        Geometry::Polygon { .. } => vec![g],
        _ => vec![],
    }
}
