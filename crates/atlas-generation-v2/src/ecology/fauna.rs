//! Fauna: where the world's animals live, as populations rather than individuals, along
//! one food web from the ground up. Plant and fungus eaters live as densely as their
//! ground's growth feeds them: grazers the open growth, browsers the woody edges,
//! fungus-eaters the fungal growth, filter-feeders the shallows. Creatures of rare
//! standing then hold as many territories as their ground can feed — a dragon's country
//! is as large as its prey is thin — and those that hunt keep their prey thinner there.
//! Lesser hunters and scavengers live as densely as the prey left to them, so no hunter
//! lives where it has nothing to eat, and herds, game and hunters all fall back around a
//! dragon's lair.
//!
//! Density is a share of what the richest ground feeds a kind, the same on every map, so
//! a rare kind holds less ground than a common one. How a species lives with its own kind
//! sets the density at which it holds ground: herds where they mass, territorial animals
//! a spread of good ground, solitary ones only their best, colonies the waters they
//! forage. Ranges are whole natural regions (ranges.rs); the lairs are points, each over
//! a territory its holder hunts.
use super::*;
use crate::geography::Upstream;
use atlas_hpc::{Direction, MultiKeyHeap};
use std::collections::{BTreeMap, BTreeSet};

mod ranges;
pub use ranges::Held;

/// At nought abundance wildlife lives at this share of what its food could feed, at one
/// all of it. Hunters feel the control through their prey.
const ABUNDANCE_LEAST: f64 = 0.4;
/// A reader meets a kind where it lives at this density or more, as a share of what the
/// richest ground feeds it; a kind met over half a natural region holds it.
const MET_AT: f64 = 0.1;
/// Metres beyond which a migrant's two ranges are too far apart to join, at the least
/// and added by the migration control.
const MIGRATION_M: f64 = 3_000_000.;
const MIGRATION_LEAST: f64 = 0.3;
/// Ground a colony nests on: steeper than this, on the coast, or wet.
const NESTING_SLOPE: f64 = 0.2;

/// The map's places as fauna reads them: each one's own ground in square kilometres —
/// a region less the bodies within it — its middle, and the coast.
pub(super) struct Ground {
    pub km2: Vec<f64>,
    pub points: Vec<Point>,
    pub coast: Option<Geometry>,
}
impl Ground {
    fn new(d: &Domain<'_>, natural: &NaturalRegions) -> Result<Self, String> {
        let k = d.k;
        let places: Vec<Place> = natural.every_place().collect();
        let mut km2: Vec<f64> = places.iter().map(|&p| natural.shape(p).1).collect();
        for body in &natural.bodies {
            if let Some(r) = body.region {
                km2[r as usize] = (km2[r as usize] - body.area_km2).max(0.);
            }
        }
        let points = places
            .iter()
            .map(|&p| Ok(crate::spatial::xy(k.interior_position(natural.shape(p).0)?)))
            .collect::<Result<Vec<Point>, String>>()?;
        let land: Vec<Geometry> = natural.regions.iter().map(|r| r.geometry.clone()).collect();
        let coast = match union(k, &land)? {
            Some(g) => k.boundary(&g)?,
            None => None,
        };
        Ok(Self { km2, points, coast })
    }
    /// The place of cell `i`.
    pub fn place(&self, natural: &NaturalRegions, i: usize) -> Place {
        let n = natural.regions.len();
        if i < n {
            Place::Region(i)
        } else {
            Place::Body(i - n)
        }
    }
    pub fn len(&self) -> usize {
        self.km2.len()
    }
}
/// In an author's area favouring a creature, each territory its ground has room for is
/// held with this chance, whatever its rarity: most are taken, chance leaves some empty.
const FAVOURED_HELD: f64 = 0.8;
/// The furthest a territory reaches from its lair, in its kind's territory radii: a
/// holder ranges further over thin ground, never past this however thin.
const TERRITORY_REACH: f64 = 3.;
/// A creature of rare standing that hunts keeps its prey in its territory at this share
/// of what the ground would feed.
const PREY_KEPT: f32 = 0.5;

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
    /// How dense the population is, as a share of what the richest ground feeds its kind.
    pub abundance: f64,
    /// The species it hunts or scavenges.
    pub prey: Vec<Id>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FaunaControls {
    /// How much of what its food could feed wildlife lives on.
    pub abundance: f64,
    /// How far migrants travel to their other range.
    pub migration: f64,
}
impl Default for FaunaControls {
    fn default() -> Self {
        Self {
            abundance: 0.6,
            migration: 0.6,
        }
    }
}
impl FaunaControls {
    /// The share of what its food could feed that wildlife lives at.
    fn level(&self) -> f64 {
        ABUNDANCE_LEAST + (1. - ABUNDANCE_LEAST) * self.abundance
    }
}
/// The territory one creature of rare standing holds as its own, with the lair at its
/// heart: a dragon's country, a gryphon colony's crags. The map draws the lair; the
/// territory, a disc of the creature's territory about it, is what its holder hunts over
/// and makes dangerous.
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
    /// The species the holder hunts, kept thinner in its territory.
    #[serde(default)]
    pub prey: Vec<Id>,
    /// Whether it lies in an author's area favouring its kind.
    #[serde(default)]
    pub favoured: bool,
}
impl Lair {
    /// A creature keeps a lair, a plant or fungus a grove.
    pub fn kind(&self) -> &'static str {
        match self.holder {
            Kingdom::Animal => "lair",
            _ => "grove",
        }
    }
}
/// A wildlife place the world fixes — a lair or grove, a world range — as every map of
/// the world knows it, so each is named once among all of the world's others.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fixed {
    /// The place's identity, the same on every map that shows it.
    pub id: Id,
    /// A point of it, where the speech that names it is heard.
    pub at: Point,
    /// The kind of record it is published as: lair, grove, herd-range, colony.
    pub kind: String,
    /// The living kind it belongs to.
    pub species: Id,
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
    pub lairs: Vec<Lair>,
    #[serde(default)]
    pub communities: Vec<Community>,
    /// The species each published record describes, for the names publication gives.
    pub species: Vec<Species>,
    /// Every wildlife place the world fixes, whether this map shows it or not. A refined
    /// map carries its parent's list whole, so each is named among the same others on
    /// every map and keeps its name.
    #[serde(default)]
    pub fixed: Vec<Fixed>,
    /// Every kind that holds each natural region's ground at its way of living's level,
    /// drawn or not: what later processes hunt, fish and fear there.
    #[serde(default)]
    pub held: Vec<Held>,
    /// How likely crossing each station is to meet harm from wildlife, and from what.
    #[serde(default)]
    pub danger: Danger,
    /// The dangerous country this map draws.
    #[serde(default)]
    pub dangerous: Vec<Dangerous>,
    /// Progressive multi-scale herd-range, migration, colony, and lair subjects (`FamilyKey::Fauna`).
    #[serde(skip)]
    pub subjects: Box<crate::resolution::SubjectSet<super::FaunaDomain>>,
}
/// Share of a biome region's stations a living kind holds to be among its community.
const COMMUNITY_SHARE: f64 = 0.05;
/// Most living kinds a community lists.
const COMMUNITY_KINDS: usize = 16;
impl Wildlife {
    /// The animal lairs this map holds, one by one, each with its salience.
    pub fn instances(&self) -> Vec<crate::prominence::Instance> {
        let resolved = super::fauna_family::fauna_instances(&self.subjects);
        if !resolved.is_empty() {
            return resolved;
        }
        use crate::prominence::Instance;
        self.lairs
            .iter()
            .filter(|l| l.holder == Kingdom::Animal)
            .map(|l| Instance {
                id: l.id,
                layer: "wildlife".into(),
                kind: "lair".into(),
                class: Some(l.lineage),
                at: l.at,
                salience: l.salience,
            })
            .collect()
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let records = |ids: &[Id]| -> Vec<serde_json::Value> {
            ids.iter()
                .filter_map(|id| self.species.iter().find(|s| s.id == *id))
                .map(species_record)
                .collect()
        };
        let mut out = super::fauna_family::fauna_features(&self.subjects, &self.species);
        out.extend(self.communities.iter().map(|c| ProcessFeature {
            id: c.id,
            layer: "wildlife",
            kind: "community".into(),
            geometry: Geometry::Point {
                coordinates: Position::XY(c.at),
            },
            attributes: json!({"region": c.region, "species": records(&c.species)}),
            subject: Default::default(),
        }));
        out
    }
    /// A refined map's lairs are its parent's: a territory is the ground one creature
    /// holds, counted where the whole of its ground is seen. Each keeps its identity,
    /// cut to this map's frame; publication cuts it to the map's footprint.
    fn inherited_lairs(d: &Domain<'_>, parent: &Self) -> Result<Vec<Lair>, String> {
        let mut out = vec![];
        for l in &parent.lairs {
            if let Some(geometry) = in_frame(d, &l.geometry)? {
                out.push(Lair {
                    geometry,
                    ..l.clone()
                });
            }
        }
        Ok(out)
    }
    /// A refined map's parent's ranges, each keeping its identity and name, cut to this
    /// map's frame: a herd ground that crosses from one region into the next is the same
    /// ground in both.
    fn inherited_ranges(d: &Domain<'_>, parent: &Self) -> Result<Vec<WildRange>, String> {
        let mut out = vec![];
        for r in &parent.ranges {
            if let Some(geometry) = in_frame(d, &r.geometry)? {
                out.push(WildRange {
                    geometry,
                    ..r.clone()
                });
            }
        }
        Ok(out)
    }
    /// The places this map fixes for every map refined from it, in the order it made
    /// them: its lairs and groves and its ranges.
    fn fixing(d: &Domain<'_>, lairs: &[Lair], ranges: &[WildRange]) -> Result<Vec<Fixed>, String> {
        let mut out: Vec<Fixed> = lairs
            .iter()
            .filter(|l| l.holder == Kingdom::Animal)
            .map(|l| Fixed {
                id: l.id,
                at: l.at,
                kind: "lair".into(),
                species: l.species,
            })
            .collect();
        for r in ranges {
            if !matches!(
                r.kind,
                RangeKind::HerdRange | RangeKind::Colony | RangeKind::MigrationRoute
            ) {
                continue;
            }
            let at = match d.k.interior_position(&r.geometry)? {
                Position::XY(p) => p,
                Position::XYZ([x, y, _]) => [x, y],
            };
            out.push(Fixed {
                id: r.id,
                at,
                kind: class_name(r.kind),
                species: r.species,
            });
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
        finite_controls(&[c.abundance, c.migration])?;
        let (soils, biomes, biota, cover) = (
            up.get::<Soils>()?,
            up.get::<Biomes>()?,
            up.get::<Biota>()?,
            up.get::<Cover>()?,
        );
        let natural = up.get::<NaturalRegions>()?;
        let ground = Ground::new(d, natural)?;
        let sites: Vec<Option<super::habitats::Site>> = natural
            .every_place()
            .map(|p| super::habitats::site(natural, soils, p))
            .collect();
        let stands: Vec<Option<StandSample>> = (0..ground.len())
            .map(|i| cover.places.get(i).copied().flatten())
            .collect();
        let animals: Vec<&Species> = biota
            .species
            .iter()
            .filter(|sp| sp.kingdom == Kingdom::Animal)
            .collect();
        let feeding = Feeding {
            natural,
            ground: &ground,
            sites: &sites,
            biomes,
            biota,
            stands: &stands,
        };
        // Plant and fungus eaters first, as densely as their ground's growth feeds them.
        let level = c.level();
        let mut density: Vec<Vec<f32>> = vec![vec![]; animals.len()];
        for (n, sp) in animals.iter().enumerate() {
            if !hunts(sp) {
                let weight = (sp.abundance * level) as f32;
                density[n] = feeding.food(sp).into_iter().map(|f| f * weight).collect();
            }
        }
        let live = Living {
            d,
            natural,
            ground: &ground,
            seed,
            biota,
            stands: &stands,
            animals: &animals,
        };
        // Lesser hunters stand first on undisturbed prey so rare apex hunters (great
        // dragons, sea serpents) can prey on smaller predators as well as herbivores;
        // after rare lairs thin their prey, lesser hunters are recomputed on what remains
        // and thinned where hunted directly.
        feeding.hunt(&animals, &mut density);
        let lairs = match parent {
            Some(parent) => Self::inherited_lairs(d, parent)?,
            None => live.lairs(&feeding, &density)?,
        };
        keep_thin(d, natural, &lairs, &animals, &mut density, false)?;
        let prey = feeding.hunt(&animals, &mut density);
        keep_thin(d, natural, &lairs, &animals, &mut density, true)?;
        let communities = live.communities(biomes, &density)?;
        // Ranges and dangerous country are whole natural regions.
        let inherited = match parent {
            Some(parent) => Self::inherited_ranges(d, parent)?,
            None => vec![],
        };
        let (ranges, held) = ranges::Ranging {
            d,
            sites: &sites,
            natural,
            ground: &ground,
            stands: &stands,
            seed,
            c,
            world: parent.is_none() && d.detail == Detail::World,
        }
        .all(&animals, &density, &prey, inherited)?;
        let menace = super::danger::Menace {
            d,
            natural,
            ground: &ground,
            biota,
            animals: &animals,
            density: &density,
            lairs: &lairs,
        };
        let danger = menace.danger()?;
        let dangerous = menace.country(&danger)?;
        let subjects = Box::new(super::fauna_family::resolve_fauna(
            super::fauna_family::FaunaContext {
                d,
                scale: d.scale(),
                seed,
                controls: c,
                natural,
                biota,
                ranges: &ranges,
                lairs: &lairs,
                held: &held,
                parent: parent.map(|p| p.subjects.as_ref()),
            },
        )?);
        let mut shown: std::collections::BTreeSet<Id> =
            ranges.iter().map(|r: &WildRange| r.species).collect();
        shown.extend(dangerous.iter().map(|x| x.species));
        shown.extend(lairs.iter().map(|l| l.species));
        shown.extend(communities.iter().flat_map(|c| c.species.iter().copied()));
        for subj in subjects.all()? {
            if !subj.is_distribution() && !subj.domain.is_tract {
                shown.insert(subj.domain.species);
            }
        }
        let mut species: Vec<Species> = biota
            .species
            .iter()
            .filter(|sp| shown.contains(&sp.id))
            .cloned()
            .collect();
        species.sort_by_key(|s| s.id);
        let mut fixed = match parent {
            Some(parent) => parent
                .fixed
                .iter()
                .filter(|f| f.kind != "grove")
                .cloned()
                .collect(),
            None => Self::fixing(d, &lairs, &ranges)?,
        };
        for subj in subjects.all()? {
            if !subj.is_distribution()
                && !subj.domain.is_tract
                && !fixed.iter().any(|f| f.id == subj.place_id)
            {
                fixed.push(Fixed {
                    id: subj.place_id,
                    at: subj.locus_point(),
                    kind: subj.kind.clone(),
                    species: subj.domain.species,
                });
            }
        }
        Ok(Self {
            ranges,
            lairs,
            communities,
            species,
            fixed,
            held,
            danger,
            dangerous,
            subjects,
        })
    }
}
/// The part of a parent's place this map's frame holds, if any of it.
fn in_frame(d: &Domain<'_>, g: &Geometry) -> Result<Option<Geometry>, String> {
    let frame = atlas_map::regions::rectangle(d.frame);
    let cut = atlas_map::spatial::Overlay::Intersection;
    match d.k.overlay(g, &frame, cut)? {
        Some(part) if d.k.area(&part)? > 0. => Ok(Some(part)),
        _ => Ok(None),
    }
}
/// The prey of each hunting lair's holder, kept thin over its territory: in each place
/// by the share of its ground the territory covers.
fn keep_thin(
    d: &Domain<'_>,
    natural: &NaturalRegions,
    lairs: &[Lair],
    animals: &[&Species],
    density: &mut [Vec<f32>],
    hunters_only: bool,
) -> Result<(), String> {
    let shapes: Vec<Geometry> = natural
        .every_place()
        .map(|p| natural.shape(p).0.clone())
        .collect();
    let shape_bounds: Vec<Bounds> = shapes
        .iter()
        .map(|g| d.k.bounds(g))
        .collect::<Result<_, _>>()?;
    let areas: Vec<f64> = natural
        .every_place()
        .map(|p| natural.shape(p).1 * 1e6)
        .collect();
    for l in lairs.iter().filter(|l| !l.prey.is_empty()) {
        let lb = d.k.bounds(&l.geometry)?;
        let mut indices = vec![];
        let mut hits = vec![];
        for (i, sb) in shape_bounds.iter().enumerate() {
            if lb.2 >= sb.0 && sb.2 >= lb.0 && lb.3 >= sb.1 && sb.3 >= lb.1 {
                indices.push(i);
                hits.push(shapes[i].clone());
            }
        }
        if hits.is_empty() {
            continue;
        }
        let under = d.k.intersection_areas(&l.geometry, &hits)?;
        for (n, sp) in animals.iter().enumerate() {
            if hunts(sp) == hunters_only && l.prey.contains(&sp.id) && !density[n].is_empty() {
                for (pos, &a) in under.iter().enumerate() {
                    let i = indices[pos];
                    if a > 0. && areas[i] > 0. {
                        let share = (a / areas[i]).min(1.) as f32;
                        density[n][i] *= 1. - (1. - PREY_KEPT) * share;
                    }
                }
            }
        }
    }
    Ok(())
}
/// Whether a species eats other animals, alive or dead.
fn hunts(sp: &Species) -> bool {
    matches!(sp.role, Role::Predator | Role::Scavenger)
}
struct HeldSite {
    turn: usize,
    at: Point,
    cell: usize,
    favoured: bool,
}

/// What lives where, as a reader meets it: the lairs of creatures of rare standing and
/// the community of each biome region the map draws.
struct Living<'a> {
    d: &'a Domain<'a>,
    natural: &'a NaturalRegions,
    ground: &'a Ground,
    seed: u64,
    biota: &'a Biota,
    stands: &'a [Option<StandSample>],
    animals: &'a [&'a Species],
}
impl Living<'_> {
    /// The places a living kind lives in: its arenas, on the ground it keeps to.
    fn kept(&self, sp: &Species) -> Vec<usize> {
        (0..self.ground.len())
            .filter(|&i| {
                self.biota.holds_place(sp, i)
                    && self
                        .biota
                        .arena_of(i)
                        .is_some_and(|a| sp.arenas.contains(&a))
            })
            .collect()
    }
    /// The author's areas favouring a lineage.
    fn favoured(&self, lineage: Id) -> Vec<Geometry> {
        self.biota
            .favoured
            .iter()
            .filter(|z| z.kind == lineage)
            .map(|z| z.geometry.clone())
            .collect()
    }
    /// The lairs of the creatures counted one by one. Each place of a creature's ground
    /// gives it a share of a full territory for its ground — a hunter by the prey it
    /// takes there, a plant-eater by its food, a plant or fungus by the ground's growth —
    /// so its ground has room for the territories those shares add up to. Its lairs are
    /// set in its best-fed places first, each at least two territories' reach from every
    /// other, so territories never overlap however the land is divided. Its kind holds
    /// each as often as its rarity allows, or as an author's favour asks.
    fn lairs(&self, feeding: &Feeding<'_>, density: &[Vec<f32>]) -> Result<Vec<Lair>, String> {
        let places = self.natural.places(self.d.k)?;
        let mut out = vec![];
        for sp in &self.biota.species {
            let Some(counted) = sp
                .counted
                .filter(|_| sp.kingdom != Kingdom::Animal || sp.peril().is_some())
            else {
                continue;
            };
            out.extend(self.species_lairs(&places, (sp, counted), (feeding, density))?);
        }
        Ok(out)
    }
    fn species_lairs(
        &self,
        places: &Places<'_>,
        (sp, counted): (&Species, Counted),
        (feeding, density): (&Feeding<'_>, &[Vec<f32>]),
    ) -> Result<Vec<Lair>, String> {
        let km2 = &self.ground.km2;
        let (food, prey) = match sp.kingdom {
            Kingdom::Animal if hunts(sp) => feeding.prey(sp, self.animals, density),
            Kingdom::Animal => (feeding.food(sp), vec![]),
            _ => (feeding.growth(), vec![]),
        };
        let prey: Vec<Id> = prey.iter().map(|&m| self.animals[m].id).collect();
        let cells: Vec<usize> = self
            .kept(sp)
            .into_iter()
            .filter(|&i| food[i] > 0.)
            .collect();
        let draw = Chance::for_seed(self.seed, "territories").about(&sp.id.to_bytes());
        let held = self.held_lair_sites((sp, counted), (&cells, &food), &draw)?;
        let sites: Vec<Point> = held.iter().map(|h| h.at).collect();
        let grounds = if sites.is_empty() {
            vec![]
        } else {
            self.territories(places, sp, &food, &sites, counted.territory_km2)?
        };
        let mut out = vec![];
        for (site, geometry) in held.into_iter().zip(grounds) {
            let Some(geometry) = geometry else {
                continue;
            };
            let t = site.turn;
            let age = 0.5 + draw.unit([t as f64, 2.]);
            let fill =
                f64::from(food[site.cell]) * (km2[site.cell] / counted.territory_km2).min(1.);
            out.push(Lair {
                id: Id::v5(sp.id, format!("territory {t}").as_bytes()),
                lineage: sp.lineage,
                species: sp.id,
                at: site.at,
                geometry,
                salience: sp.size_m * age * fill,
                holder: sp.kingdom,
                prey: prey.clone(),
                favoured: site.favoured,
            });
        }
        Ok(out)
    }
    fn held_lair_sites(
        &self,
        (sp, counted): (&Species, Counted),
        (cells, food): (&[usize], &[f32]),
        draw: &Chance,
    ) -> Result<Vec<HeldSite>, String> {
        let fed: f64 = cells
            .iter()
            .map(|&i| f64::from(food[i]) * self.ground.km2[i])
            .sum();
        let n = counted.room(fed);
        let k = self.d.k;
        let favoured = self.favoured(sp.lineage);
        let reach = (counted.territory_km2 * 1e6 / std::f64::consts::PI).sqrt();
        let mut held = vec![];
        for (t, (at, i)) in self
            .sites(cells, food, n, reach, *draw)?
            .into_iter()
            .enumerate()
        {
            let mut favour = false;
            for z in &favoured {
                favour |= k.covers_points(z, &[Position::XY(at)])?[0];
            }
            let chance = if favour {
                FAVOURED_HELD
            } else {
                counted.occupancy
            };
            if draw.unit([t as f64, 1.]) < chance {
                held.push(HeldSite {
                    turn: t,
                    at,
                    cell: i,
                    favoured: favour,
                });
            }
        }
        Ok(held)
    }
    /// The territories held from `sites`: each the halo (`crate::forming::halo`) of its
    /// lair, reaching in each direction until it has crossed a territory's radius of
    /// food — a holder's best-fed ground counting whole, thinner ground in its share — so
    /// a holder on thin ground ranges further, and none past three radii. Never drawn:
    /// what the holder hunts over.
    fn territories(
        &self,
        places: &Places<'_>,
        sp: &Species,
        food: &[f32],
        sites: &[Point],
        territory_km2: f64,
    ) -> Result<Vec<Option<Geometry>>, String> {
        use crate::forming::halo;
        let k = self.d.k;
        let most = f64::from(food.iter().copied().fold(0f32, f32::max)).max(f64::MIN_POSITIVE);
        let regions = self.natural.regions.len();
        let fed = |p: Point| -> f64 {
            match places.at(p) {
                Ok(Some(Place::Region(r))) => f64::from(food[r]) / most,
                Ok(Some(Place::Body(b))) => f64::from(food[regions + b]) / most,
                _ => 0.,
            }
        };
        let mesh_m = self.d.fidelity();
        let radius = (territory_km2 * 1e6 / std::f64::consts::PI).sqrt();
        let step = (radius / 12.).min(mesh_m).max(1.);
        let edge = self.d.edge(id_seed(sp.id), "territories");
        let mut out = vec![];
        for &at in sites {
            // Out along a ray until a radius of food is crossed, or three radii.
            let reach = |dir: Point| {
                let (mut gone, mut gathered) = (0., 0.);
                while gathered < radius && gone < TERRITORY_REACH * radius {
                    gone += step;
                    gathered += step * fed([at[0] + dir[0] * gone, at[1] + dir[1] * gone]);
                }
                gone
            };
            out.push(halo(k, at, &reach, &edge)?);
        }
        Ok(out)
    }
    /// Up to `n` lair sites in `cells`, each with its place: points drawn evenly inside
    /// each place, as many as its ground could hold territories of `reach`, taken from
    /// the best-fed places first and kept only where they lie at least two reaches from
    /// every site already kept.
    fn sites(
        &self,
        cells: &[usize],
        food: &[f32],
        n: usize,
        reach: f64,
        draw: Chance,
    ) -> Result<Vec<(Point, usize)>, String> {
        let k = self.d.k;
        let territory_km2 = std::f64::consts::PI * reach * reach / 1e6;
        let mut order = cells.to_vec();
        order.sort_by(|&a, &b| food[b].total_cmp(&food[a]).then(a.cmp(&b)));
        let mut kept: Vec<(Point, usize)> = vec![];
        for i in order {
            if kept.len() >= n {
                break;
            }
            let place = self.ground.place(self.natural, i);
            let (g, _, id) = self.natural.shape(place);
            let room = (self.ground.km2[i] / territory_km2).ceil().max(1.) as usize;
            let b = k.bounds(g)?;
            let local = draw.about(&id.to_bytes());
            let tries: Vec<Point> = (0..room * 8)
                .map(|t| {
                    [
                        b.0 + (b.2 - b.0) * local.unit([t as f64, 1.]),
                        b.1 + (b.3 - b.1) * local.unit([t as f64, 2.]),
                    ]
                })
                .collect();
            let probes: Vec<Position> = tries.iter().map(|&p| Position::XY(p)).collect();
            let inside = k.covers_points(g, &probes)?;
            for (p, on) in tries.into_iter().zip(inside) {
                if kept.len() >= n {
                    break;
                }
                let apart = kept
                    .iter()
                    .all(|(q, _)| (q[0] - p[0]).hypot(q[1] - p[1]) >= 2. * reach);
                if on && apart {
                    kept.push((p, i));
                }
            }
        }
        Ok(kept)
    }
    /// Each kind by the ground it holds over `cells`: the stands' species where they hold
    /// a layer, the animals where a reader meets them; kinds counted one by one aside.
    fn held(&self, cells: &[usize], density: &[Vec<f32>]) -> BTreeMap<Id, f64> {
        let km2 = &self.ground.km2;
        let ordinary = |id: Id| {
            self.biota
                .species_of(id)
                .is_none_or(|sp| sp.counted.is_none())
        };
        let mut held: BTreeMap<Id, f64> = Default::default();
        for &i in cells {
            let layers = self.stands[i].map_or([None; 3], |s| [s.canopy, s.ground, s.fungus]);
            for id in layers.into_iter().flatten().filter(|&id| ordinary(id)) {
                *held.entry(id).or_default() += km2[i];
            }
        }
        for (n, sp) in self.animals.iter().enumerate() {
            let met: f64 = cells
                .iter()
                .filter(|&&i| density[n].get(i).is_some_and(|&o| f64::from(o) >= MET_AT))
                .map(|&i| km2[i])
                .sum();
            if sp.counted.is_none() && met > 0. {
                *held.entry(sp.id).or_default() += met;
            }
        }
        held
    }
    fn communities(&self, biomes: &Biomes, density: &[Vec<f32>]) -> Result<Vec<Community>, String> {
        let mut out = vec![];
        // Only the biome regions the map draws carry their living things.
        let drawn: BTreeSet<Id> = biomes
            .regions
            .iter()
            .filter(|r| r.value.shown)
            .map(|r| r.id)
            .collect();
        for (r, region) in biomes.regions.iter().enumerate() {
            if !drawn.contains(&region.id) {
                continue;
            }
            let cells: Vec<usize> = (0..self.ground.len())
                .filter(|&i| biomes.place_region.get(i).copied().flatten() == Some(r as u32))
                .collect();
            let km2 = &self.ground.km2;
            let ground: f64 = cells.iter().map(|&i| km2[i]).sum();
            if ground <= 0. {
                continue;
            }
            let least = ground * COMMUNITY_SHARE;
            let mut kinds: Vec<(f64, Id)> = self
                .held(&cells, density)
                .into_iter()
                .filter(|&(_, a)| a >= least)
                .map(|(id, a)| (a, id))
                .collect();
            kinds.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
            kinds.truncate(COMMUNITY_KINDS);
            if kinds.is_empty() {
                continue;
            }
            out.push(Community {
                id: Id::v5(region.id, b"community"),
                region: region.id,
                at: crate::spatial::xy(self.d.k.interior_position(&region.geometry)?),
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
        "peril": sp.peril(),
        "yields": sp.yields(),
        "tame": sp.tame(),
    })
}
/// The size of prey, against the hunter's own, a hunter takes: a flyer what it can
/// carry, a swimmer what swims or wades up to half again its size, a pack hunter on land
/// up to four times its size and one hunting alone up to 1.6, none what is too small
/// to be worth the chase; a scavenger the carcasses of anything half its size or more.
const FLYER_TAKES: f64 = 0.8;
const SWIMMER_TAKES: f64 = 1.5;
const PACK_TAKES: f64 = 4.;
const ALONE_TAKES: f64 = 1.6;
const TOO_SMALL: f64 = 0.03;
const SHOAL_LEAST: f64 = 0.001;
const APEX_HUNTER_M: f64 = 10.;
const APEX_TAKES_HUNTER: f64 = 0.25;
const CARCASS_LEAST: f64 = 0.5;
/// Whether a hunter or scavenger takes another species.
fn takes(hunter: &Species, other: &Species) -> bool {
    let apex_takes_hunter =
        hunter.size_m >= APEX_HUNTER_M && other.size_m <= APEX_TAKES_HUNTER * hunter.size_m;
    if hunts(other) && !apex_takes_hunter {
        return false;
    }
    let pack = matches!(hunter.grouping, Grouping::Herd | Grouping::Territorial);
    let ratio = other.size_m / hunter.size_m.max(0.01);
    let water = |s: &Species| matches!(s.form, Form::Swimmer | Form::Wader);
    let reach = match hunter.form {
        Form::Flyer => ratio < FLYER_TAKES,
        Form::Swimmer => water(other) && ratio < SWIMMER_TAKES,
        _ => {
            !matches!(other.form, Form::Swimmer)
                && ratio < if pack { PACK_TAKES } else { ALONE_TAKES }
        }
    };
    let least = if hunter.form == Form::Swimmer && other.role == Role::Filter {
        SHOAL_LEAST
    } else {
        TOO_SMALL
    };
    match hunter.role {
        Role::Scavenger => ratio > CARCASS_LEAST && !water(other),
        _ => reach && ratio > least,
    }
}
/// What each feeding role finds in a station's cover, as a share of the richest
/// ground's. A grazer the living cover of open ground, of which a closed woody canopy
/// shades out this much, and this much of it in tall growth, its glades and edges.
const CANOPY_SHADES: f64 = 0.6;
const GLADES: f64 = 0.15;
/// A browser the woods and shrubs, young growth best: browse falls from the first to
/// the first less the second share as the woods mature.
const BROWSE: [f64; 2] = [1.2, 0.4];
/// A fungus-eater the fungal canopy, and this much more where a fungus holds the ground.
const GROUND_FUNGUS: f64 = 0.35;
/// Water plants feed swimming grazers this well, plankton filter-feeders this well.
const WATER_PLANTS: f64 = 0.8;
const PLANKTON: f64 = 0.9;
/// What animals feed on: the places with their soil and air, the regimes, the species
/// and the natural cover of each place.
struct Feeding<'a> {
    natural: &'a NaturalRegions,
    ground: &'a Ground,
    sites: &'a [Option<super::habitats::Site>],
    biomes: &'a Biomes,
    biota: &'a Biota,
    stands: &'a [Option<StandSample>],
}
impl Feeding<'_> {
    /// Lesser hunters and scavengers live as densely as the animals they take feed them;
    /// one with nothing to take lives nowhere. Gives back what each takes.
    fn hunt(&self, animals: &[&Species], density: &mut [Vec<f32>]) -> Vec<Vec<Id>> {
        let mut prey: Vec<Vec<Id>> = vec![vec![]; animals.len()];
        let mut order: Vec<usize> = (0..animals.len())
            .filter(|&n| hunts(animals[n]) && animals[n].counted.is_none())
            .collect();
        for &n in &order {
            density[n].clear();
        }
        order.sort_by(|&a, &b| animals[a].size_m.total_cmp(&animals[b].size_m));
        for n in order {
            let sp = animals[n];
            let (food, eaten) = self.prey(sp, animals, density);
            if eaten.is_empty() {
                continue;
            }
            prey[n] = eaten.iter().map(|&m| animals[m].id).collect();
            let weight = sp.abundance as f32;
            density[n] = food.into_iter().map(|f| f * weight).collect();
        }
        prey
    }
    /// What a hunter finds at each place — the animals it takes that share its arenas,
    /// eaten as a hunter eats: more prey feeds it more, levelling off toward all it can
    /// eat, 1 − e^−(their summed density) — and which animals they are.
    fn prey(
        &self,
        sp: &Species,
        animals: &[&Species],
        density: &[Vec<f32>],
    ) -> (Vec<f32>, Vec<usize>) {
        let eaten: Vec<usize> = animals
            .iter()
            .enumerate()
            .filter(|(m, other)| {
                !density[*m].is_empty()
                    && other.id != sp.id
                    && other.arenas.iter().any(|a| sp.arenas.contains(a))
                    && takes(sp, other)
            })
            .map(|(m, _)| m)
            .collect();
        let taken: Vec<f32> = (0..self.ground.len())
            .map(|i| 1. - (-eaten.iter().map(|&m| density[m][i]).sum::<f32>()).exp())
            .collect();
        let food = (0..self.ground.len())
            .map(|i| if self.lives(sp, i) { taken[i] } else { 0. })
            .collect();
        (food, eaten)
    }
    /// The growth of each place's cover, what a plant or fungus of rare standing needs.
    fn growth(&self) -> Vec<f32> {
        self.stands
            .iter()
            .map(|v| v.map_or(0., |v| v.abundance as f32))
            .collect()
    }
    /// What a plant or fungus eater finds at each place it can live in.
    fn food(&self, sp: &Species) -> Vec<f32> {
        (0..self.ground.len())
            .map(|i| {
                if self.lives(sp, i) {
                    self.grows(sp, i) as f32
                } else {
                    0.
                }
            })
            .collect()
    }
    /// The body place `i` is, if it is one.
    fn body(&self, i: usize) -> Option<BodyKind> {
        match self.ground.place(self.natural, i) {
            Place::Body(b) => Some(self.natural.bodies[b].kind),
            Place::Region(_) => None,
        }
    }
    /// Whether a species can live at place `i`: in one of its arenas (a swimmer of a
    /// land arena in its lakes and rivers), on ground it keeps to, under air, soil and
    /// water it bears.
    fn lives(&self, sp: &Species, i: usize) -> bool {
        let aquatic = sp.form == Form::Swimmer;
        let body = self.body(i);
        let sea = body.is_some_and(BodyKind::sea);
        let home = self
            .biota
            .arena_of(i)
            .is_some_and(|a| sp.arenas.contains(&a));
        if !home && !(aquatic && !sea) || !self.biota.holds_place(sp, i) {
            return false;
        }
        let Some(h) = self.biomes.places.get(i).copied().flatten() else {
            return false;
        };
        let river = body == Some(BodyKind::RiverPlain);
        match &self.sites[i] {
            _ if aquatic && river => sp.families.contains(&Family::Fresh),
            Some(site) => !aquatic && sp.lives(h, &site.air, site.soil.salinity, site.water()),
            None => aquatic && sp.lives(h, &Atmosphere::default(), 0., 1.),
        }
    }
    /// What a plant or fungus eater's role finds in the cover of place `i`.
    fn grows(&self, sp: &Species, i: usize) -> f64 {
        let aquatic = sp.form == Form::Swimmer;
        let river = self.body(i) == Some(BodyKind::RiverPlain);
        let v = self.stands[i];
        let open = |k: CoverKind| {
            matches!(
                k,
                CoverKind::Grass | CoverKind::Moss | CoverKind::Reeds | CoverKind::Shrub
            )
        };
        let eat = match sp.role {
            Role::Grazer if aquatic => WATER_PLANTS,
            // Under tall growth, its glades and the young ground scars left in grass.
            Role::Grazer => v.map_or(0., |v| {
                if open(v.kind) {
                    v.abundance * (1. - CANOPY_SHADES * v.woodland)
                } else {
                    v.abundance * (GLADES * (1. - v.young) + v.young)
                }
            }),
            // Shrubs, and under tall growth the young ground scars left in shrubs.
            Role::Browser => v.map_or(0., |v| {
                let shrubs = if v.kind == CoverKind::Shrub {
                    v.abundance
                } else {
                    v.young * v.abundance
                };
                v.woodland.max(shrubs) * (BROWSE[0] - BROWSE[1] * v.maturity)
            }),
            Role::Fungivore => v.map_or(0., |v| {
                v.fungal
                    + if v.fungus.is_some() {
                        GROUND_FUNGUS
                    } else {
                        0.
                    }
            }),
            Role::Filter
                if river
                    || self
                        .biomes
                        .places
                        .get(i)
                        .copied()
                        .flatten()
                        .is_some_and(|h| h.aquatic() || h == Habitat::SaltMarsh) =>
            {
                PLANKTON
            }
            _ => 0.,
        };
        eat.clamp(0., 1.)
    }
}
impl RangeKind {
    /// The kind of range a species' way of living makes: fish fill waters, herds of
    /// plant and fungus eaters hold herd grounds, territorial animals and hunters living
    /// together — a pack defends its hunting ground — territories, colonies the ground
    /// they forage, and solitary animals their haunts.
    pub fn of(sp: &Species) -> Self {
        match (sp.form, sp.grouping) {
            (Form::Swimmer, _) => Self::Waters,
            (_, Grouping::Herd) if hunts(sp) => Self::Territory,
            (_, Grouping::Herd) => Self::HerdRange,
            (_, Grouping::Territorial) => Self::Territory,
            (_, Grouping::Colony) => Self::Foraging,
            _ => Self::Haunt,
        }
    }
}
/// What a climb costs an animal crossing the land, per unit of grade, beside a level
/// step at one: a walker so much that a 4% climb doubles a step — herds keep to valley
/// floors and passes — a wader less.
const WALK_SLOPE: f64 = 25.;
const WADE_SLOPE: f64 = 10.;

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_species(role: Role, form: Form, size_m: f64) -> Species {
        Species {
            id: Id::from_name(&format!("{role:?}-{form:?}-{size_m}")),
            lineage: Id::from_name("lin"),
            band: None,
            kingdom: Kingdom::Animal,
            role,
            form,
            leaf: None,
            dispersal: Dispersal::Swim,
            grouping: Grouping::Solitary,
            season: Season::Resident,
            size_m,
            traits: vec![],
            tolerance: Tolerance {
                winter_min_c: -30.,
                summer_max_c: 45.,
                water: [0., 2.],
                salinity_max: 2.,
                wet: true,
            },
            families: vec![Family::Ocean],
            arenas: vec![0],
            abundance: 1.,
            counted: None,
            origin: [0., 0.],
            voice: None,
            pinned: false,
            favoured: false,
        }
    }

    #[test]
    fn apex_hunters_take_shoaling_filter_swimmers_and_lesser_predators() {
        let sea_serpent = mock_species(Role::Predator, Form::Swimmer, 45.);
        let shoal_fish = mock_species(Role::Filter, Form::Swimmer, 0.25);
        let pelagic_shark = mock_species(Role::Predator, Form::Swimmer, 2.8);
        let reef_hunter = mock_species(Role::Predator, Form::Swimmer, 1.1);

        assert!(
            takes(&sea_serpent, &shoal_fish),
            "sea serpent must feed on shoaling filter swimmers"
        );
        assert!(
            takes(&sea_serpent, &pelagic_shark),
            "sea serpent must take lesser marine predators"
        );
        assert!(
            !takes(&pelagic_shark, &reef_hunter),
            "ordinary meso-predators still do not take other predators"
        );

        let great_dragon = mock_species(Role::Predator, Form::Flyer, 36.);
        let small_hare = mock_species(Role::Grazer, Form::Walker, 0.8);
        let wolf = mock_species(Role::Predator, Form::Walker, 1.6);
        assert!(!takes(&great_dragon, &small_hare));
        assert!(
            takes(&great_dragon, &wolf),
            "great dragon must take lesser land predators when small grazers are beneath chase size"
        );
    }
}
