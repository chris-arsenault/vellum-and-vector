//! Fauna: where the world's animals live, as populations rather than individuals. Each
//! species occupies the stations of its arena it can live on, as strongly as its food
//! there allows: grazers the grass, browsers the woody edges, fungus-eaters the fungal
//! growth, filter-feeders the shallows, and hunters and scavengers the animals they can
//! take, so no hunter lives where it has nothing to eat. How a species lives with its
//! own kind shapes its range: herds hold broad grounds, territorial animals a spread of
//! good ground, solitary ones only their best, colonies a few breeding grounds with the
//! water and land they forage. A species that moves with the seasons has a summer and a
//! winter range, joined by the route across the land its kind crosses most easily.
use super::*;
use crate::geography::Upstream;
use atlas_hpc::{Direction, MultiKeyHeap};

/// Fewest stations a range holds to be one.
const RANGE_STATIONS: usize = 6;
/// Most ranges of one kind a species keeps, the largest first.
const RANGES_PER_KIND: usize = 6;
/// Metres a colony forages from its breeding ground.
const FORAGING_M: f64 = 40_000.;
/// Metres beyond which a migrant's two ranges are too far apart to join.
const MIGRATION_M: f64 = 3_000_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RangeKind {
    HerdRange,
    Territory,
    Haunt,
    Colony,
    Foraging,
    Waters,
    SummerRange,
    WinterRange,
    MigrationRoute,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WildRange {
    pub id: Id,
    pub species: Id,
    pub kind: RangeKind,
    pub geometry: Geometry,
    /// How dense the population is, relative to what its food could feed.
    pub abundance: f64,
    /// The species it hunts or scavenges.
    pub prey: Vec<Id>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FaunaControls {
    pub abundance: f64,
    /// How tightly herds and colonies gather.
    pub concentration: f64,
    /// How far migrants travel to their other range.
    pub migration: f64,
}
impl Default for FaunaControls {
    fn default() -> Self {
        Self {
            abundance: 0.6,
            concentration: 0.5,
            migration: 0.6,
        }
    }
}
/// A distinctive landscape with the living things of its own, and the bestiary's
/// creatures that keep to it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Haven {
    pub id: Id,
    pub place: Distinct,
    pub at: Point,
    pub geometry: Geometry,
    /// Square kilometres of the landscape: its salience among havens.
    pub area_km2: f64,
    pub species: Vec<Id>,
}
/// The territory one creature of rare standing holds as its own, with the lair at its
/// heart: a dragon's country, a gryphon colony's crags.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lair {
    pub id: Id,
    /// The creature's lineage, which lairs of its kind are compared within.
    pub lineage: Id,
    /// The living kind that holds it: the form of its species suited to its ground.
    pub species: Id,
    pub at: Point,
    pub geometry: Geometry,
    /// The holder's size, age and how much of a full territory its ground gives it.
    pub salience: f64,
    /// The holder's kingdom: a creature keeps a lair, a plant or fungus a grove.
    pub holder: Kingdom,
}
impl Lair {
    pub fn kind(&self) -> &'static str {
        match self.holder {
            Kingdom::Animal => "lair",
            _ => "grove",
        }
    }
}
/// The living kinds of one biome region a reader meets there: its dominant plants and
/// fungi and the animals that range it, the most widespread first.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Community {
    pub id: Id,
    /// The biome region it describes.
    pub region: Id,
    /// A station of the region; the record is shown on the region, not here.
    pub at: Point,
    pub species: Vec<Id>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wildlife {
    pub ranges: Vec<WildRange>,
    #[serde(default)]
    pub havens: Vec<Haven>,
    #[serde(default)]
    pub lairs: Vec<Lair>,
    #[serde(default)]
    pub communities: Vec<Community>,
    /// The species each published record describes, for the names publication gives.
    pub species: Vec<Species>,
}
/// Share of a biome region's stations a living kind holds to be among its community.
const COMMUNITY_SHARE: f64 = 0.05;
/// Most living kinds a community lists.
const COMMUNITY_KINDS: usize = 16;
pub struct WildlifeQuery<'a> {
    wildlife: &'a Wildlife,
    index: Box<dyn SpatialIndex + 'a>,
}
impl WildlifeQuery<'_> {
    /// The species whose ranges hold `p`, with the kind of range and its abundance.
    pub fn at(&self, p: Point) -> Result<Vec<(Id, RangeKind, f64)>, String> {
        let [x, y] = p;
        Ok(self
            .index
            .distances(Bounds(x, y, x, y), Position::XY(p))?
            .into_iter()
            .filter(|(_, d)| *d == 0.)
            .map(|(i, _)| {
                let r = &self.wildlife.ranges[i];
                (r.species, r.kind, r.abundance)
            })
            .collect())
    }
}
impl Wildlife {
    /// The havens and lairs this map holds, one by one, each with its salience.
    pub fn instances(&self) -> Vec<crate::prominence::Instance> {
        use crate::prominence::Instance;
        let havens = self.havens.iter().map(|h| Instance {
            id: h.id,
            layer: "wildlife".into(),
            kind: "haven".into(),
            class: None,
            at: h.at,
            salience: h.area_km2,
        });
        let lairs = self.lairs.iter().map(|l| Instance {
            id: l.id,
            layer: "wildlife".into(),
            kind: l.kind().into(),
            class: Some(l.lineage),
            at: l.at,
            salience: l.salience,
        });
        havens.chain(lairs).collect()
    }
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<WildlifeQuery<'a>, String> {
        let shapes: Vec<_> = self.ranges.iter().map(|r| r.geometry.clone()).collect();
        Ok(WildlifeQuery {
            wildlife: self,
            index: k.index(&shapes)?,
        })
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let records = |ids: &[Id]| -> Vec<serde_json::Value> {
            ids.iter()
                .filter_map(|id| self.species.iter().find(|s| s.id == *id))
                .map(species_record)
                .collect()
        };
        let mut out: Vec<ProcessFeature> = self
            .ranges
            .iter()
            .filter_map(|r| {
                let sp = self.species.iter().find(|s| s.id == r.species)?;
                Some(ProcessFeature {
                    id: r.id,
                    layer: "wildlife",
                    kind: class_name(r.kind),
                    geometry: r.geometry.clone(),
                    attributes: json!({
                        "abundance": r.abundance,
                        "prey": r.prey,
                        "species": [species_record(sp)],
                    }),
                })
            })
            .collect();
        out.extend(self.havens.iter().map(|h| ProcessFeature {
            id: h.id,
            layer: "wildlife",
            kind: "haven".into(),
            geometry: h.geometry.clone(),
            attributes: json!({"landscape": h.place, "salience": h.area_km2, "species": records(&h.species)}),
        }));
        out.extend(self.lairs.iter().map(|l| ProcessFeature {
            id: l.id,
            layer: "wildlife",
            kind: l.kind().into(),
            geometry: l.geometry.clone(),
            attributes: json!({"salience": l.salience, "species": records(&[l.species])}),
        }));
        out.extend(self.communities.iter().map(|c| ProcessFeature {
            id: c.id,
            layer: "wildlife",
            kind: "community".into(),
            geometry: Geometry::Point {
                coordinates: Position::XY(c.at),
            },
            attributes: json!({"region": c.region, "species": records(&c.species)}),
        }));
        out
    }
    /// A refined map's lairs are its parent's: a territory is the ground one creature
    /// holds, counted where the whole of its ground is seen. Each keeps its identity,
    /// cut to this map's frame; publication cuts it to the map's footprint.
    fn inherited_lairs(d: &Domain<'_>, parent: &Self) -> Result<Vec<Lair>, String> {
        let mut out = vec![];
        for l in &parent.lairs {
            let frame = atlas_map::regions::rectangle(d.frame);
            let cut = atlas_map::spatial::Overlay::Intersection;
            let Some(geometry) = d.k.overlay(&l.geometry, &frame, cut)? else {
                continue;
            };
            if d.k.area(&geometry)? > 0. {
                out.push(Lair {
                    geometry,
                    ..l.clone()
                });
            }
        }
        Ok(out)
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &FaunaControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[c.abundance, c.concentration, c.migration])?;
        let (soils, biomes, biota, cover) = (
            up.get::<Soils>()?,
            up.get::<Biomes>()?,
            up.get::<Biota>()?,
            up.get::<Cover>()?,
        );
        let land = soils.landscape()?;
        let s = Stations::over(d.k, land, d.lineage, d.outline.clone())?;
        let sites = super::habitats::sites(d, soils, &s)?;
        let q = cover.query(d.k)?;
        let mut stands: Vec<Option<StandSample>> = vec![None; land.len()];
        for (i, stand) in stands.iter_mut().enumerate() {
            if land.land(i) {
                *stand = q.at(s.point(i))?;
            }
        }
        let animals: Vec<&Species> = biota
            .species
            .iter()
            .filter(|sp| sp.kingdom == Kingdom::Animal)
            .collect();
        let feeding = Feeding {
            s: &s,
            sites: &sites,
            biomes,
            biota,
            stands: &stands,
        };
        let mut occupancy: Vec<Vec<f32>> = vec![vec![]; animals.len()];
        // Plant and fungus eaters first, then those that eat them.
        for (n, sp) in animals.iter().enumerate() {
            if !matches!(sp.role, Role::Predator | Role::Scavenger) {
                occupancy[n] = feeding.occupy(sp, None);
            }
        }
        let prey = feeding.hunt(&animals, &mut occupancy);
        let ground = Ranging {
            d,
            s: &s,
            sites: &sites,
            seed,
            c,
        };
        let mut ranges = vec![];
        for (n, sp) in animals.iter().enumerate() {
            let peak = occupancy[n].iter().copied().fold(0f32, f32::max);
            // A creature counted one by one is shown by its lairs, not spread over ranges.
            if peak <= 0.05 || sp.counted.is_some() {
                continue;
            }
            let population = Population {
                sp,
                rel: occupancy[n].iter().map(|&o| f64::from(o / peak)).collect(),
                prey: &prey[n],
                scale: (0.4 + 0.6 * c.abundance) * sp.abundance / (1. + sp.size_m * 0.15),
            };
            ranges.extend(ground.shape(&population)?);
        }
        let live = Living {
            d,
            s: &s,
            seed,
            biota,
            stands: &stands,
            animals: &animals,
            occupancy: &occupancy,
        };
        let havens = live.havens()?;
        let lairs = match parent {
            Some(parent) => Self::inherited_lairs(d, parent)?,
            None => live.lairs()?,
        };
        let communities = live.communities(biomes)?;
        let mut shown: std::collections::BTreeSet<Id> =
            ranges.iter().map(|r: &WildRange| r.species).collect();
        shown.extend(havens.iter().flat_map(|h| h.species.iter().copied()));
        shown.extend(lairs.iter().map(|l| l.species));
        shown.extend(communities.iter().flat_map(|c| c.species.iter().copied()));
        let mut species: Vec<Species> = biota
            .species
            .iter()
            .filter(|sp| shown.contains(&sp.id))
            .cloned()
            .collect();
        species.sort_by_key(|s| s.id);
        Ok(Self {
            ranges,
            havens,
            lairs,
            communities,
            species,
        })
    }
}
/// What lives where, as a reader meets it: the havens of distinctive landscapes and the
/// community of each biome region.
struct Living<'a> {
    d: &'a Domain<'a>,
    s: &'a Stations<'a>,
    seed: u64,
    biota: &'a Biota,
    stands: &'a [Option<StandSample>],
    animals: &'a [&'a Species],
    occupancy: &'a [Vec<f32>],
}
impl Living<'_> {
    /// The stations a living kind keeps to, where it keeps to less than its regimes.
    fn kept(&self, sp: &Species) -> Vec<usize> {
        let land = self.s.land;
        (0..land.len())
            .filter(|&i| {
                land.active[i]
                    && self.biota.holds(sp, i)
                    && self
                        .biota
                        .arena_at(i)
                        .is_some_and(|a| sp.arenas.contains(&a))
            })
            .collect()
    }
    fn havens(&self) -> Result<Vec<Haven>, String> {
        let b = self.biota;
        let mut by: std::collections::BTreeMap<Id, (Distinct, Vec<Id>)> = Default::default();
        for sig in &b.signatures {
            by.entry(sig.landscape)
                .or_insert((sig.place, vec![]))
                .1
                .push(sig.lineage);
        }
        let creatures: Vec<&Species> = b
            .species
            .iter()
            .filter(|sp| b.narrowed(sp.id) && b.is_known(sp.lineage) && sp.counted.is_none())
            .collect();
        let held: Vec<(Id, Vec<usize>)> =
            creatures.iter().map(|sp| (sp.id, self.kept(sp))).collect();
        let mut out = vec![];
        for (landscape, (place, lineages)) in by {
            let leaves: Vec<&Species> = b
                .species
                .iter()
                .filter(|sp| lineages.contains(&sp.lineage))
                .collect();
            let mut cells: Vec<usize> = leaves.iter().flat_map(|sp| self.kept(sp)).collect();
            cells.sort_unstable();
            cells.dedup();
            if cells.is_empty() {
                continue;
            }
            let mut species: Vec<Id> = leaves.iter().map(|sp| sp.id).collect();
            for (id, theirs) in &held {
                if theirs.iter().any(|i| cells.binary_search(i).is_ok()) {
                    species.push(*id);
                }
            }
            // One outline of all its stations, its separate stretches together.
            let Some(geometry) = self.s.outline(&cells, &|j| {
                if cells.binary_search(&j).is_ok() {
                    1.
                } else {
                    -1.
                }
            })?
            else {
                continue;
            };
            out.push(Haven {
                id: landscape,
                place,
                at: self.s.point(cells[cells.len() / 2]),
                geometry,
                area_km2: cells.len() as f64 * self.km2(),
                species,
            });
        }
        Ok(out)
    }
    fn km2(&self) -> f64 {
        (self.s.land.spacing() / 1_000.).powi(2)
    }
    /// The lairs of the creatures counted one by one. A creature's ground divides into as
    /// many territories as it has room for, spread evenly over it; its kind holds each
    /// as often as its rarity allows.
    fn lairs(&self) -> Result<Vec<Lair>, String> {
        let mut out = vec![];
        for sp in &self.biota.species {
            let Some(counted) = sp.counted else {
                continue;
            };
            let cells = self.kept(sp);
            let n = counted.room(cells.len() as f64 * self.km2());
            let draw = Chance::for_seed(self.seed, "territories").about(&sp.id.to_bytes());
            for (k, held) in self.territories(&cells, n, draw).into_iter().enumerate() {
                if draw.unit([k as f64, 1.]) >= counted.occupancy {
                    continue;
                }
                let Some(geometry) = self.s.outline(&held, &|j| {
                    if held.binary_search(&j).is_ok() {
                        1.
                    } else {
                        -1.
                    }
                })?
                else {
                    continue;
                };
                // The holder's age, from young to ancient, and how full its ground is.
                let age = 0.5 + draw.unit([k as f64, 2.]);
                let fill = (held.len() as f64 * self.km2() / counted.territory_km2).min(1.);
                out.push(Lair {
                    id: Id::v5(sp.id, format!("territory {k}").as_bytes()),
                    lineage: sp.lineage,
                    species: sp.id,
                    at: self.s.point(held[held.len() / 2]),
                    geometry,
                    salience: sp.size_m * age * fill,
                    holder: sp.kingdom,
                });
            }
        }
        Ok(out)
    }
    /// `cells` divided into `n` territories about centres spread evenly over them: the
    /// first drawn, each next the station farthest from those already chosen. Each
    /// territory's stations, sorted.
    fn territories(&self, cells: &[usize], n: usize, draw: Chance) -> Vec<Vec<usize>> {
        if n == 0 || cells.is_empty() {
            return vec![];
        }
        let first = cells[(draw.unit([0., 0.]) * cells.len() as f64) as usize % cells.len()];
        let mut centres = vec![first];
        let mut nearest: Vec<f64> = cells.iter().map(|&c| self.s.distance(first, c)).collect();
        while centres.len() < n {
            let (far, _) = nearest
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .unwrap();
            let next = cells[far];
            centres.push(next);
            for (d, &c) in nearest.iter_mut().zip(cells) {
                *d = d.min(self.s.distance(next, c));
            }
        }
        let mut held = vec![vec![]; centres.len()];
        for &c in cells {
            let owner = (0..centres.len())
                .min_by(|&a, &b| {
                    self.s
                        .distance(centres[a], c)
                        .total_cmp(&self.s.distance(centres[b], c))
                })
                .unwrap();
            held[owner].push(c);
        }
        for h in &mut held {
            h.sort_unstable();
        }
        held.retain(|h| !h.is_empty());
        held
    }
    fn communities(&self, biomes: &Biomes) -> Result<Vec<Community>, String> {
        let mut out = vec![];
        for (region, cells) in biomes.region_stations(self.d, self.s) {
            let mut count: std::collections::BTreeMap<Id, usize> = Default::default();
            for &i in &cells {
                if let Some(stand) = &self.stands[i] {
                    for id in [stand.canopy, stand.ground, stand.fungus]
                        .into_iter()
                        .flatten()
                        .filter(|&id| {
                            self.biota
                                .species_of(id)
                                .is_none_or(|sp| sp.counted.is_none())
                        })
                    {
                        *count.entry(id).or_default() += 1;
                    }
                }
            }
            for (n, sp) in self.animals.iter().enumerate() {
                let peak = self.occupancy[n].iter().copied().fold(0f32, f32::max);
                if peak <= 0.05 || sp.counted.is_some() {
                    continue;
                }
                let held = cells
                    .iter()
                    .filter(|&&i| self.occupancy[n].get(i).is_some_and(|&o| o > 0.15 * peak))
                    .count();
                if held > 0 {
                    *count.entry(sp.id).or_default() += held;
                }
            }
            let least = (cells.len() as f64 * COMMUNITY_SHARE).ceil().max(1.) as usize;
            let mut kinds: Vec<(usize, Id)> = count
                .into_iter()
                .filter(|&(_, n)| n >= least)
                .map(|(id, n)| (n, id))
                .collect();
            kinds.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            kinds.truncate(COMMUNITY_KINDS);
            if kinds.is_empty() {
                continue;
            }
            out.push(Community {
                id: Id::v5(region, b"community"),
                region,
                at: self.s.point(cells[cells.len() / 2]),
                species: kinds.into_iter().map(|(_, id)| id).collect(),
            });
        }
        Ok(out)
    }
}
/// What publication and naming read of a species.
pub fn species_record(sp: &Species) -> serde_json::Value {
    json!({
        "id": sp.id,
        "lineage": sp.lineage,
        "kingdom": sp.kingdom,
        "role": sp.role,
        "form": sp.form,
        "descriptor": sp.descriptor(),
        "sizeMetres": sp.size_m,
        "abundance": sp.abundance,
        "grouping": sp.grouping,
        "season": sp.season,
        "traits": sp.traits,
        "origin": sp.origin,
        "voice": sp.voice,
    })
}
/// Whether a hunter or scavenger takes another species.
fn takes(hunter: &Species, other: &Species) -> bool {
    if matches!(other.role, Role::Predator | Role::Scavenger) {
        return false;
    }
    let pack = matches!(hunter.grouping, Grouping::Herd | Grouping::Territorial);
    let ratio = other.size_m / hunter.size_m.max(0.01);
    let water = |s: &Species| matches!(s.form, Form::Swimmer | Form::Wader);
    let reach = match hunter.form {
        Form::Flyer => ratio < 0.8,
        Form::Swimmer => water(other) && ratio < 1.5,
        _ => !matches!(other.form, Form::Swimmer) && ratio < if pack { 4. } else { 1.6 },
    };
    match hunter.role {
        Role::Scavenger => ratio > 0.5 && !water(other),
        _ => reach && ratio > 0.03,
    }
}
/// What animals feed on: the stations with their soil and air, the regimes, the
/// species and the natural cover of each station.
struct Feeding<'a> {
    s: &'a Stations<'a>,
    sites: &'a [Option<super::habitats::Site>],
    biomes: &'a Biomes,
    biota: &'a Biota,
    stands: &'a [Option<StandSample>],
}
impl Feeding<'_> {
    /// Hunters and scavengers occupy ground as the animals they take there feed them;
    /// one with nothing to take occupies none. Gives back what each takes.
    fn hunt(&self, animals: &[&Species], occupancy: &mut [Vec<f32>]) -> Vec<Vec<Id>> {
        let mut prey: Vec<Vec<Id>> = vec![vec![]; animals.len()];
        for (n, sp) in animals.iter().enumerate() {
            if !matches!(sp.role, Role::Predator | Role::Scavenger) {
                continue;
            }
            let eaten: Vec<usize> = animals
                .iter()
                .enumerate()
                .filter(|(m, other)| {
                    *m != n
                        && !occupancy[*m].is_empty()
                        && other.arenas.iter().any(|a| sp.arenas.contains(a))
                        && takes(sp, other)
                })
                .map(|(m, _)| m)
                .collect();
            if eaten.is_empty() {
                continue;
            }
            let food: Vec<f32> = (0..self.s.len())
                .map(|i| eaten.iter().map(|&m| occupancy[m][i]).sum::<f32>().min(1.))
                .collect();
            prey[n] = eaten.iter().map(|&m| animals[m].id).collect();
            occupancy[n] = self.occupy(sp, Some(&food));
        }
        prey
    }
    /// How strongly a species occupies each station: where it can live, as its food
    /// there feeds it. Hunters and scavengers eat `food`, the occupancy of what they take.
    fn occupy(&self, sp: &Species, food: Option<&[f32]>) -> Vec<f32> {
        let land = self.s.land;
        (0..land.len())
            .map(|i| self.eats(sp, food, i) as f32)
            .collect()
    }
    fn eats(&self, sp: &Species, food: Option<&[f32]>, i: usize) -> f64 {
        let land = self.s.land;
        let aquatic = sp.form == Form::Swimmer;
        if !land.active[i] {
            return 0.;
        }
        // Swimmers of a land arena live in its lakes and rivers.
        let home = self
            .biota
            .arena_at(i)
            .is_some_and(|a| sp.arenas.contains(&a));
        if !home && !(aquatic && land.water[i] != Water::Sea) || !self.biota.holds(sp, i) {
            return 0.;
        }
        let Some(h) = self.biomes.at_station(i) else {
            return 0.;
        };
        let river = land.water[i] == Water::Channel;
        let lives = match &self.sites[i] {
            _ if aquatic && river => sp.families.contains(&Family::Fresh),
            Some(site) => !aquatic && sp.lives(h, &site.air, site.soil.salinity, site.water()),
            None => aquatic && sp.lives(h, &Atmosphere::default(), 0., 1.),
        };
        if !lives {
            return 0.;
        }
        let eat = match food {
            Some(f) => f64::from(f[i]),
            None => {
                let v = self.stands[i];
                match sp.role {
                    Role::Grazer if aquatic => 0.8,
                    Role::Grazer => v.map_or(0., |v| {
                        if matches!(
                            v.kind,
                            CoverKind::Grass
                                | CoverKind::Moss
                                | CoverKind::Reeds
                                | CoverKind::Shrub
                        ) {
                            v.abundance * (1. - 0.6 * v.woodland)
                        } else {
                            0.15 * v.abundance
                        }
                    }),
                    Role::Browser => v.map_or(0., |v| {
                        let shrubs = if v.kind == CoverKind::Shrub {
                            v.abundance
                        } else {
                            0.
                        };
                        v.woodland.max(shrubs) * (1.2 - 0.4 * v.maturity)
                    }),
                    Role::Fungivore => v.map_or(0., |v| {
                        (v.fungal + if v.fungus.is_some() { 0.35 } else { 0. }).min(1.)
                    }),
                    Role::Filter if h.aquatic() || h == Habitat::SaltMarsh || river => 0.9,
                    _ => 0.,
                }
            }
        };
        eat.clamp(0., 1.)
    }
}
/// What ranges are shaped on: the stations with their soil and air, and the controls.
struct Ranging<'a> {
    d: &'a Domain<'a>,
    s: &'a Stations<'a>,
    sites: &'a [Option<super::habitats::Site>],
    seed: u64,
    c: &'a FaunaControls,
}
/// One species over the stations: its occupancy relative to its best ground, what it
/// hunts, and how dense its kind lives.
struct Population<'a> {
    sp: &'a Species,
    rel: Vec<f64>,
    prey: &'a [Id],
    scale: f64,
}
/// Where a range kind holds: the ground a population's values pass a threshold on.
struct Holding<'a> {
    values: &'a [f64],
    threshold: f64,
    kind: RangeKind,
}
impl Ranging<'_> {
    /// The ranges a species' occupancy makes, by how it lives with its kind.
    fn shape(&self, pop: &Population<'_>) -> Result<Vec<WildRange>, String> {
        let sp = pop.sp;
        let tight = self.c.concentration;
        let (kind, threshold) = match (sp.form, sp.grouping) {
            (Form::Swimmer, _) => (RangeKind::Waters, 0.2),
            (_, Grouping::Herd) => (RangeKind::HerdRange, 0.2 + 0.3 * tight),
            (_, Grouping::Territorial) => (RangeKind::Territory, 0.35 + 0.2 * tight),
            (_, Grouping::Colony) => (RangeKind::Foraging, 0.3),
            _ => (RangeKind::Haunt, 0.55 + 0.2 * tight),
        };
        if sp.season == Season::Migratory && sp.form != Form::Swimmer {
            let seasonal = self.migration(pop, threshold)?;
            if !seasonal.is_empty() {
                return Ok(seasonal);
            }
        }
        let mut out = self.areas(
            pop,
            &Holding {
                values: &pop.rel,
                threshold,
                kind,
            },
        )?;
        if sp.grouping == Grouping::Colony {
            out.extend(self.colonies(pop)?);
        }
        Ok(out)
    }
    /// Connected ground where a population's values pass the holding's threshold.
    fn areas(&self, pop: &Population<'_>, at: &Holding<'_>) -> Result<Vec<WildRange>, String> {
        let s = self.s;
        let labels: Vec<u8> = at
            .values
            .iter()
            .map(|&r| u8::from(r > at.threshold))
            .collect();
        let mut groups = s.m.groups(&labels);
        groups.retain(|(_, cells)| cells.len() >= RANGE_STATIONS);
        groups.sort_by_key(|(_, cells)| std::cmp::Reverse(cells.len()));
        let mut out = vec![];
        for (n, (_, cells)) in groups.into_iter().take(RANGES_PER_KIND).enumerate() {
            let Some(geometry) = s.outline(&cells, &|j| at.values[j] - at.threshold)? else {
                continue;
            };
            let mean = cells.iter().map(|&j| at.values[j]).sum::<f64>() / cells.len() as f64;
            // A species' largest range keeps its identity across maps; the rest are
            // known by where they lie.
            let id = if n == 0 {
                Id::v5(pop.sp.id, class_name(at.kind).as_bytes())
            } else {
                let first = cells.iter().min().unwrap().to_string();
                Id::v5(
                    self.d.lineage.own(&class_name(at.kind), &first),
                    &pop.sp.id.to_bytes(),
                )
            };
            out.push(WildRange {
                id,
                species: pop.sp.id,
                kind: at.kind,
                geometry,
                abundance: (mean * pop.scale).clamp(0., 1.),
                prey: pop.prey.to_vec(),
            });
        }
        Ok(out)
    }
    /// A few breeding grounds where a colony's occupancy is high and the ground suits
    /// nesting: coasts, cliffs and wet ground.
    fn colonies(&self, pop: &Population<'_>) -> Result<Vec<WildRange>, String> {
        let (s, sp, rel) = (self.s, pop.sp, &pop.rel);
        let land = s.land;
        let draw = Chance::for_seed(self.seed, "breeding colonies").about(&sp.id.to_bytes());
        let mut spots: Vec<(usize, f64)> = (0..land.len())
            .filter(|&i| land.land(i) && rel[i] > 0.3)
            .filter_map(|i| {
                let site = self.sites[i].as_ref()?;
                let nesting =
                    site.coast_m < land.spacing() * 2. || site.slope > 0.2 || site.soil.kind.wet();
                nesting.then(|| (i, rel[i] * draw.unit([i as f64, 0.])))
            })
            .collect();
        spots.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let apart = FORAGING_M.max(land.spacing() * 2.);
        let mut chosen: Vec<usize> = vec![];
        for (i, _) in spots {
            if chosen.len() >= 4 {
                break;
            }
            if chosen.iter().all(|&j| s.distance(i, j) > apart) {
                chosen.push(i);
            }
        }
        let mut out = vec![];
        for (n, i) in chosen.into_iter().enumerate() {
            let mut cells = vec![i];
            cells.extend(s.links(i).iter().map(|&(j, _)| j).filter(|&j| land.land(j)));
            let Some(geometry) =
                s.outline(&cells, &|j| if cells.contains(&j) { 1. } else { -1. })?
            else {
                continue;
            };
            out.push(WildRange {
                id: Id::v5(sp.id, format!("colony {n}").as_bytes()),
                species: sp.id,
                kind: RangeKind::Colony,
                geometry,
                abundance: rel[i].min(1.),
                prey: pop.prey.to_vec(),
            });
        }
        Ok(out)
    }
    /// A migrant's summer and winter ranges, and the route between their hearts across
    /// the ground its kind crosses most easily.
    fn migration(&self, pop: &Population<'_>, threshold: f64) -> Result<Vec<WildRange>, String> {
        let (s, sp, rel) = (self.s, pop.sp, &pop.rel);
        let land = s.land;
        let t = &sp.tolerance;
        // In summer the species can go where winter would kill it; in winter it keeps
        // to ground whose winters it bears.
        let mut summer = vec![0.; land.len()];
        let mut winter = vec![0.; land.len()];
        let mut warm = vec![f64::NAN; land.len()];
        for i in (0..land.len()).filter(|&i| land.land(i)) {
            let Some(site) = self.sites[i].as_ref() else {
                continue;
            };
            let a = &site.air;
            warm[i] = a.winter_c();
            if a.summer_c() <= t.summer_max_c && a.growing_season() > 0.15 {
                summer[i] = rel[i] * (0.6 + a.growing_season());
            }
            if a.winter_c() >= t.winter_min_c + 6. {
                winter[i] = rel[i] * (1. - a.seasonal_contrast * 0.5);
            }
        }
        // Summer ground is the colder half of what feeds it, winter ground the warmer.
        let mut fed: Vec<f64> = (0..land.len())
            .filter(|&i| rel[i] > threshold && warm[i].is_finite())
            .map(|i| warm[i])
            .collect();
        if fed.len() < RANGE_STATIONS * 2 {
            return Ok(vec![]);
        }
        fed.sort_by(f64::total_cmp);
        let median = fed[fed.len() / 2];
        for i in (0..land.len()).filter(|&i| warm[i].is_finite()) {
            if warm[i] > median {
                summer[i] *= 0.3;
            } else {
                winter[i] *= 0.3;
            }
        }
        let held = |values: &[f64], kind| {
            self.areas(
                pop,
                &Holding {
                    values,
                    threshold,
                    kind,
                },
            )
        };
        let mut out = held(&summer, RangeKind::SummerRange)?;
        let winters = held(&winter, RangeKind::WinterRange)?;
        if out.is_empty() || winters.is_empty() {
            return Ok(vec![]);
        }
        out.extend(winters);
        let heart = |values: &[f64]| {
            (0..land.len())
                .filter(|&i| values[i] > threshold)
                .max_by(|&a, &b| values[a].total_cmp(&values[b]).then(b.cmp(&a)))
        };
        let (Some(from), Some(to)) = (heart(&summer), heart(&winter)) else {
            return Ok(out);
        };
        if s.distance(from, to) > MIGRATION_M * (0.3 + self.c.migration) {
            return Ok(out);
        }
        if let Some(path) = route(s, self.sites, sp, from, to) {
            let points: Vec<Point> = path.iter().map(|&i| s.point(i)).collect();
            if let Some(geometry) = s.m.trace(&s.d, &points)? {
                out.push(WildRange {
                    id: Id::v5(sp.id, b"migration route"),
                    species: sp.id,
                    kind: RangeKind::MigrationRoute,
                    geometry,
                    abundance: pop.scale.min(1.),
                    prey: pop.prey.to_vec(),
                });
            }
        }
        Ok(out)
    }
}
/// The cheapest way across the land from one station to another for an animal of this
/// kind: walkers pay for slope and rivers, waders less for wet ground, flyers little.
fn route(
    s: &Stations<'_>,
    sites: &[Option<super::habitats::Site>],
    sp: &Species,
    from: usize,
    to: usize,
) -> Option<Vec<usize>> {
    let land = s.land;
    let n = land.len();
    let cost = |j: usize| -> Option<f64> {
        if !land.land(j) {
            return (sp.form == Form::Flyer).then_some(2.);
        }
        let site = sites[j].as_ref()?;
        Some(match sp.form {
            Form::Flyer => 1.,
            Form::Wader => 1. + site.slope * 10. - 0.3 * site.soil.anaerobic,
            _ => {
                1. + site.slope * 25.
                    + if land.water[j] == Water::Channel {
                        1.5
                    } else {
                        0.
                    }
            }
        })
    };
    let mut dist = vec![f64::INFINITY; n];
    let mut back = vec![usize::MAX; n];
    let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
    dist[from] = 0.;
    heap.push(from as u32, [0.]);
    while let Some((q, [t])) = heap.pop() {
        let i = q as usize;
        if i == to {
            break;
        }
        if t > dist[i] {
            continue;
        }
        for &(j, step) in s.links(i) {
            let Some(c) = cost(j) else { continue };
            let next = t + step * c.max(0.2);
            if next < dist[j] {
                dist[j] = next;
                back[j] = i;
                heap.push(j as u32, [next]);
            }
        }
    }
    if !dist[to].is_finite() {
        return None;
    }
    let mut path = vec![to];
    let mut i = to;
    while i != from {
        i = back[i];
        path.push(i);
    }
    path.reverse();
    Some(path)
}
