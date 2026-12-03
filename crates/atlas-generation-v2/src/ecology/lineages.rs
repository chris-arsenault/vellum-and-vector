//! The world's lineages and how they came to live where they do. Land and sea divide
//! into arenas, each a connected body of land or water. Each kind of member a community
//! needs (a canopy tree, a herd grazer, a hunting flyer) arises once as a lineage in one
//! arena and spreads from there as far as its dispersal carried it over the land's
//! history: across the water that stayed open when the glacial sea was low, and between
//! blocks that were one before they rifted apart. Large land it never reached grows a
//! lineage of its own for the role. A lineage holds one species on each kind of ground
//! it lives on; a population long apart across a wide crossing or a rift is a group of
//! its own species. A species living across several climates takes a form for each.
use super::bestiary::{Entry, Known, Need, Rarity, BESTIARY};
use super::species::*;
use super::*;
use crate::chance::ticket;
use crate::continents::LandOrigin;
use crate::past::{EpisodeKind, WorldPast};
use atlas_hpc::{Direction, MultiKeyHeap};
use std::collections::{BTreeMap, BTreeSet};

/// Stations a large arena needs to grow its own lineage for a role no lineage reached
/// it with; smaller land is left to what reaches it.
const FOUNDING_STATIONS: usize = 60;
/// Stations of one ground a species needs in its range, and a form in its climate.
const RANGE_STATIONS: usize = 12;
/// How far up the familiar control a world holds the bestiary as fully as each
/// creature's rarity allows: past a little over half, a reader's every expectation.
const FAMILIAR_FULL: f64 = 1.8;
/// A crossing longer than this share of a lineage's reach isolates its new population
/// into species of their own, before the endemism control.
const ISOLATING: f64 = 0.3;

/// A kind of member a community needs: a kingdom with a body plan in a role.
pub(super) type Kind = (Kingdom, Role, Form);

/// Open water between two land arenas as it stood when the sea was lowest, or a rift
/// between blocks that were once one.
pub(super) struct Link {
    pub a: u16,
    pub b: u16,
    pub water_m: f64,
    pub rift: bool,
}
/// A lineage's draws, shared by its species.
struct Founder {
    id: Id,
    kind: Kind,
    dispersal: Dispersal,
    grouping: Grouping,
    size_m: f64,
    traits: Vec<Trait>,
}
/// What biogeography works on: the map's domain and stations, the soil, air and regime
/// of each station, and the seed and controls it draws under.
pub(super) struct Grounding<'a, 's> {
    pub d: &'a Domain<'a>,
    pub s: &'a Stations<'s>,
    pub sites: &'a [Option<super::habitats::Site>],
    pub biomes: &'a Biomes,
    pub seed: u64,
    pub c: &'a BiotaControls,
}
/// The pool while it is built.
pub(super) struct Pool<'a, 's> {
    pub d: &'a Domain<'a>,
    pub s: &'a Stations<'s>,
    pub seed: u64,
    pub c: &'a BiotaControls,
    pub sites: &'a [Option<super::habitats::Site>],
    pub habitat: Vec<Option<Habitat>>,
    pub arenas: Vec<Arena>,
    /// Each station's arena, one past its index; nought where it has none.
    pub arena: Vec<u16>,
    pub links: Vec<Link>,
    /// The stations of each kind of ground in each arena.
    census: BTreeMap<(u16, Family), Vec<usize>>,
    pub taxa: Vec<Taxon>,
    pub species: Vec<Species>,
    /// The stations of living kinds kept to narrower ground than their regimes.
    pub haunts: BTreeMap<Id, Vec<u32>>,
    /// The lineages that belong to one distinctive landscape.
    pub signatures: Vec<Signature>,
}
/// Where each condition of the ground holds, worked out once for the bestiary.
struct Grounds {
    /// Stations within reach of each kind of landscape, by kind and metres.
    near: BTreeMap<(SupportKind, u64), Vec<bool>>,
}
impl Grounds {
    fn new(pool: &Pool<'_, '_>) -> Result<Self, String> {
        let mut near = BTreeMap::new();
        for entry in BESTIARY {
            for k in entry.species {
                for need in k.ground {
                    if let Need::Near(kind, metres) = *need {
                        if let std::collections::btree_map::Entry::Vacant(e) =
                            near.entry((kind, metres as u64))
                        {
                            e.insert(pool.within(kind, metres)?);
                        }
                    }
                }
            }
        }
        Ok(Self { near })
    }
    /// The active stations where every need holds.
    fn meeting(&self, pool: &Pool<'_, '_>, needs: &[Need]) -> Vec<usize> {
        let land = pool.s.land;
        (0..land.len())
            .filter(|&i| land.active[i] && pool.habitat[i].is_some())
            .filter(|&i| needs.iter().all(|n| self.meets(pool, *n, i)))
            .collect()
    }
    fn meets(&self, pool: &Pool<'_, '_>, need: Need, i: usize) -> bool {
        let land = pool.s.land;
        let height = f64::from(land.height[i]);
        match need {
            Need::Families(f) => pool.habitat[i].is_some_and(|h| f.contains(&Family::of(h))),
            Need::Above(m) => land.land(i) && height >= m,
            Need::Coast(m) => land.land(i) && f64::from(land.coast[i]) <= m,
            Need::Winter(low, high) => pool.sites[i]
                .as_ref()
                .is_some_and(|s| (low..high).contains(&s.air.winter_c())),
            Need::Near(kind, m) => self.near[&(kind, m as u64)][i],
            Need::Deep(m) => !land.land(i) && height <= -m,
        }
    }
}
impl<'a, 's> Pool<'a, 's> {
    /// The stations within `metres` of a landscape of `kind`, over the land.
    fn within(&self, kind: SupportKind, metres: f64) -> Result<Vec<bool>, String> {
        let n = self.s.len();
        let mut dist = vec![f64::INFINITY; n];
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        for sup in self.d.supports(&[kind]) {
            for i in self.s.covered(&sup.geometry)? {
                dist[i] = 0.;
                heap.push(i as u32, [0.]);
            }
        }
        while let Some((q, [t])) = heap.pop() {
            let i = q as usize;
            if t > dist[i] {
                continue;
            }
            for &(j, step) in self.s.links(i) {
                if t + step < dist[j] && t + step <= metres {
                    dist[j] = t + step;
                    heap.push(j as u32, [t + step]);
                }
            }
        }
        Ok(dist.into_iter().map(|d| d <= metres).collect())
    }
    pub fn new(g: &Grounding<'a, 's>) -> Self {
        let s = g.s;
        Self {
            d: g.d,
            s,
            seed: g.seed,
            c: g.c,
            sites: g.sites,
            habitat: (0..s.len()).map(|i| g.biomes.at_station(i)).collect(),
            arenas: vec![],
            arena: vec![0; s.len()],
            links: vec![],
            census: BTreeMap::new(),
            taxa: vec![],
            species: vec![],
            haunts: BTreeMap::new(),
            signatures: vec![],
        }
    }
    /// Connected land and sea, each an arena with a style of its own, the kinds of
    /// ground each holds, and the crossings between land arenas.
    pub fn arenas(&mut self, past: Option<&WorldPast>) -> Result<(), String> {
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
                if let Some(h) = self.habitat[i] {
                    self.census
                        .entry((n as u16, Family::of(h)))
                        .or_default()
                        .push(i);
                }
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
        // The sea fell furthest in the last great cold; ground it bared joined land.
        let low = past
            .and_then(|p| p.episode(EpisodeKind::GlacialMaximum))
            .map_or(0., |e| e.sea_level_m.min(0.));
        self.links = self.crossings(low);
        self.links.extend(self.rifts()?);
        Ok(())
    }
    /// The water between land arenas that face each other across it, counting only the
    /// sea that stayed when it stood at `low`.
    fn crossings(&self, low: f64) -> Vec<Link> {
        let land = self.s.land;
        let (owner, dist) = self.shores(low);
        let mut gaps: BTreeMap<(u16, u16), f64> = BTreeMap::new();
        for i in (0..land.len()).filter(|&i| owner[i] > 0) {
            for &(j, step) in self.s.links(i) {
                let (a, b) = (owner[i], owner[j]);
                if b == 0 || a == b {
                    continue;
                }
                let open = |k: usize| f64::from(land.height[k]) < low;
                let mid = if open(i) || open(j) { step } else { 0. };
                let g = dist[i] + mid + dist[j];
                let e = gaps
                    .entry((a.min(b) - 1, a.max(b) - 1))
                    .or_insert(f64::INFINITY);
                *e = e.min(g);
            }
        }
        gaps.into_iter()
            .map(|((a, b), water_m)| Link {
                a,
                b,
                water_m,
                rift: false,
            })
            .collect()
    }
    /// Each station's nearest land arena, one past its index, and the metres of water
    /// that stayed sea at `low` between them, spreading out from every shore.
    fn shores(&self, low: f64) -> (Vec<u16>, Vec<f64>) {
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
                if land.land(j) || !land.active[j] {
                    continue;
                }
                let open = if f64::from(land.height[j]) < low {
                    step
                } else {
                    0.
                };
                if t + open < dist[j] {
                    dist[j] = t + open;
                    owner[j] = owner[i];
                    heap.push(j as u32, [t + open]);
                }
            }
        }
        (owner, dist)
    }
    /// Land arenas facing each other across a rift: blocks that were one before it
    /// opened, sharing the lineages older than the sea between them.
    fn rifts(&self) -> Result<Vec<Link>, String> {
        let land = self.s.land;
        let shore: Vec<usize> = (0..land.len())
            .filter(|&i| {
                land.land(i) && self.arena[i] > 0 && land.coast[i] < 3. * land.spacing() as f32
            })
            .collect();
        let points: Vec<Position> = shore
            .iter()
            .map(|&i| Position::XY(self.s.point(i)))
            .collect();
        let mut links = vec![];
        for mass in &self.d.terrain.continents.land {
            let LandOrigin::Rifted { axis, half_opening } = &mass.origin else {
                continue;
            };
            let reach = half_opening * 1.5 + 3. * land.spacing();
            let Some(zone) = self.d.k.buffer(axis, reach).map_err(|e| e.to_string())? else {
                continue;
            };
            let inside = self
                .d
                .k
                .covers_points(&zone, &points)
                .map_err(|e| e.to_string())?;
            let facing: BTreeSet<u16> = shore
                .iter()
                .zip(inside)
                .filter(|(_, inside)| *inside)
                .map(|(&i, _)| self.arena[i] - 1)
                .collect();
            let facing: Vec<u16> = facing.into_iter().collect();
            for (n, &a) in facing.iter().enumerate() {
                for &b in &facing[n + 1..] {
                    links.push(Link {
                        a,
                        b,
                        water_m: 0.,
                        rift: true,
                    });
                }
            }
        }
        Ok(links)
    }
    /// The stations of arena `a` whose ground calls for `kind`.
    fn calling(&self, a: u16, kind: Kind) -> Vec<(Family, &Vec<usize>)> {
        let style = &self.arenas[a as usize].style;
        self.census
            .range((a, Family::Wooded)..=(a, Family::Fresh))
            .filter(|((_, f), _)| roles(*f, style).contains(&kind))
            .map(|((_, f), cells)| (*f, cells))
            .collect()
    }
    fn calling_count(&self, a: u16, kind: Kind) -> usize {
        self.calling(a, kind).iter().map(|(_, c)| c.len()).sum()
    }
    /// Found the lineages of every kind a community needs: one where the kind's ground
    /// is, carried as far as it spread, and another in each large arena it never reached.
    pub fn found(&mut self) {
        let draw = Chance::for_seed(self.seed, "lineage founding");
        for (kind, rank) in kinds(&self.arenas, &self.census) {
            let key = [
                f64::from(kind.0 as u8) * 64. + f64::from(kind.1 as u8),
                kind.2 as u8 as f64,
            ];
            if rank > 2 && draw.unit(key) > 0.35 + 0.65 * self.c.diversity {
                continue;
            }
            let counts: Vec<usize> = (0..self.arenas.len() as u16)
                .map(|a| self.calling_count(a, kind))
                .collect();
            let mut open: BTreeSet<u16> = (0..counts.len() as u16)
                .filter(|&a| counts[a as usize] > 0)
                .collect();
            let mut least = RANGE_STATIONS;
            let mut n = 0.;
            let mut origins = vec![];
            loop {
                let candidates: Vec<u16> = open
                    .iter()
                    .copied()
                    .filter(|&a| counts[a as usize] >= least)
                    .collect();
                let weights: Vec<f64> = candidates
                    .iter()
                    .map(|&a| counts[a as usize] as f64)
                    .collect();
                let Some(pick) = ticket(draw.unit([key[0], key[1] + 7. * n]), &weights) else {
                    break;
                };
                let origin = candidates[pick];
                origins.push(origin);
                for a in self.lineage(kind, origin) {
                    open.remove(&a);
                }
                open.remove(&origin);
                least = FOUNDING_STATIONS;
                n += 1.;
            }
            // Where diversity allows, a second lineage of the kind competes with the
            // first, arising in another large arena.
            let rival: Vec<u16> = (0..counts.len() as u16)
                .filter(|&a| counts[a as usize] >= FOUNDING_STATIONS && !origins.contains(&a))
                .collect();
            if rank <= 2
                && !rival.is_empty()
                && draw.unit([key[0], key[1] + 0.5]) < 0.4 * self.c.diversity
            {
                let weights: Vec<f64> = rival.iter().map(|&a| counts[a as usize] as f64).collect();
                if let Some(pick) = ticket(draw.unit([key[0], key[1] + 0.25]), &weights) {
                    self.lineage(kind, rival[pick]);
                }
            }
        }
    }
    /// Found a lineage of `kind` in arena `origin` and carry it out; the arenas it came
    /// to live in.
    fn lineage(&mut self, kind: Kind, origin: u16) -> BTreeSet<u16> {
        let arena = &self.arenas[origin as usize];
        let calling = self.calling(origin, kind);
        let cells: Vec<usize> = calling
            .iter()
            .flat_map(|(_, c)| c.iter().copied())
            .collect();
        let id = Id::v5(
            arena.id,
            format!("lineage {kind:?} {}", self.taxa.len()).as_bytes(),
        );
        let draw = Chance::for_seed(self.seed, "lineage origin").about(&id.to_bytes());
        let station = cells[(draw.unit([0., 0.]) * cells.len() as f64) as usize % cells.len()];
        let choose = Choices {
            draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
            niche: Niche {
                habitat: self.habitat[station].unwrap_or(Habitat::Grassland),
                kingdom: kind.0,
                role: kind.1,
                form: kind.2,
            },
            style: arena.style,
        };
        let traits = choose.bodily_traits();
        let founder = Founder {
            id,
            kind,
            dispersal: choose.dispersal(),
            grouping: choose.grouping(),
            size_m: choose.size(&traits),
            traits,
        };
        self.taxa.push(Taxon {
            id,
            parent: None,
            rank: Rank::Lineage,
            kingdom: kind.0,
            epithet: Epithet::Speech,
            descriptor: descriptor(kind.0, kind.2, kind.1).into(),
            origin: self.s.point(station),
            voice: None,
        });
        let realms = self.spread(origin, founder.dispersal);
        let mut lived = BTreeSet::new();
        for (r, arenas) in realms.iter().enumerate() {
            let parent = if r == 0 {
                id
            } else {
                let group = Id::v5(id, format!("isolate {r}").as_bytes());
                let first = self.first_station(arenas[0], kind).unwrap_or(station);
                self.taxa.push(Taxon {
                    id: group,
                    parent: Some(id),
                    rank: Rank::Group,
                    kingdom: kind.0,
                    epithet: Epithet::Isolate,
                    descriptor: descriptor(kind.0, kind.2, kind.1).into(),
                    origin: self.s.point(first),
                    voice: None,
                });
                group
            };
            let mut grounds: BTreeMap<Family, Vec<usize>> = BTreeMap::new();
            for &a in arenas {
                for (f, cells) in self.calling(a, kind) {
                    grounds.entry(f).or_default().extend(cells.iter().copied());
                }
            }
            for (family, cells) in grounds {
                if cells.len() < RANGE_STATIONS {
                    continue;
                }
                let placed = self.species_on(&founder, parent, r, family, &cells);
                lived.extend(placed);
            }
        }
        if lived.is_empty() {
            self.taxa.retain(|t| t.id != id && t.parent != Some(id));
        }
        lived
    }
    fn first_station(&self, a: u16, kind: Kind) -> Option<usize> {
        self.calling(a, kind)
            .first()
            .and_then(|(_, c)| c.first().copied())
    }
    /// The arenas a lineage spread to from `origin`, in realms: the first is its home
    /// and those it reached over short crossings, each other one a population long apart.
    fn spread(&self, origin: u16, dispersal: Dispersal) -> Vec<Vec<u16>> {
        let reach = dispersal.reach_m() * (0.4 + 1.2 * self.c.connectivity);
        let mut realm_of: BTreeMap<u16, usize> = BTreeMap::from([(origin, 0)]);
        let mut realms = vec![vec![origin]];
        if self.arenas[origin as usize].kind == ArenaKind::Sea || reach <= 0. {
            return realms;
        }
        let isolating = reach * ISOLATING * (1.6 - self.c.endemism);
        let mut best: BTreeMap<u16, f64> = BTreeMap::from([(origin, 0.)]);
        let mut frontier = vec![origin];
        while let Some(a) = frontier.pop() {
            for link in self.links.iter().filter(|l| l.a == a || l.b == a) {
                let b = if link.a == a { link.b } else { link.a };
                let passable = link.rift || link.water_m <= reach;
                let d = best[&a] + link.water_m;
                if !passable || best.get(&b).is_some_and(|&e| e <= d) {
                    continue;
                }
                best.insert(b, d);
                let apart = link.rift || link.water_m > isolating;
                let r = if apart {
                    realms.push(vec![]);
                    realms.len() - 1
                } else {
                    realm_of[&a]
                };
                if let Some(old) = realm_of.insert(b, r) {
                    realms[old].retain(|&x| x != b);
                }
                realms[r].push(b);
                frontier.push(b);
            }
        }
        realms.retain(|r| !r.is_empty());
        realms
    }
    /// The species of a lineage on one kind of ground in one realm, with a form for each
    /// climate it lives across; the arenas it lives in.
    fn species_on(
        &mut self,
        founder: &Founder,
        parent: Id,
        realm: usize,
        family: Family,
        cells: &[usize],
    ) -> Vec<u16> {
        let id = Id::v5(founder.id, format!("species {family:?} {realm}").as_bytes());
        let t = self.typical(cells);
        let first = self.arena[t.station].saturating_sub(1);
        let style = self.arenas[first as usize].style;
        let choose = Choices {
            draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
            niche: Niche {
                habitat: self.common_habitat(cells),
                kingdom: founder.kind.0,
                role: founder.kind.1,
                form: founder.kind.2,
            },
            style,
        };
        let mut traits = founder.traits.clone();
        for tr in choose.ground_traits(&t) {
            if !traits.contains(&tr) {
                traits.push(tr);
            }
        }
        let mut size = founder.size_m * (0.75 + 0.5 * choose.draw.unit([11., 0.]));
        if realm > 0 {
            size *= choose.apart(&mut traits);
        }
        traits.sort();
        let base = Species {
            id,
            lineage: founder.id,
            band: None,
            kingdom: founder.kind.0,
            role: founder.kind.1,
            form: founder.kind.2,
            leaf: choose.leaf(&t),
            dispersal: founder.dispersal,
            grouping: founder.grouping,
            season: choose.season(founder.grouping, &t),
            size_m: size,
            traits,
            tolerance: choose.tolerance(&t, &[]),
            families: vec![family],
            arenas: vec![],
            abundance: 1.,
            counted: None,
            origin: self.s.point(t.station),
            voice: None,
            pinned: false,
        };
        self.taxa.push(Taxon {
            id,
            parent: Some(parent),
            rank: Rank::Species,
            kingdom: founder.kind.0,
            epithet: Epithet::Ground(family),
            descriptor: descriptor(founder.kind.0, founder.kind.2, founder.kind.1).into(),
            origin: base.origin,
            voice: None,
        });
        self.place(base, cells, false)
    }
    /// Place a species on `cells`, with a form for each climate it spans; `narrow` keeps
    /// it to those stations rather than all of its regimes. The arenas it lives in.
    pub(super) fn place(&mut self, base: Species, cells: &[usize], narrow: bool) -> Vec<u16> {
        let id = base.id;
        let bands = self.climates(cells);
        if bands.len() < 2 {
            let leaf = self.occupying(base, cells, None);
            let arenas = leaf.arenas.clone();
            if narrow {
                self.haunt(leaf.id, cells);
            }
            self.species.push(leaf);
            return arenas;
        }
        let warmest = bands.last().map_or(0, |b| b.0 as usize);
        let mut arenas = vec![];
        for (climate, range, members) in bands {
            let mut form = base.clone();
            form.id = Id::v5(id, format!("form {climate:?}").as_bytes());
            if narrow {
                self.haunt(form.id, &members);
            }
            let colder = (warmest - climate as usize) as f64;
            form.size_m *= match form.kingdom {
                // Animals of the cold are larger, plants smaller.
                Kingdom::Animal => 1. + 0.12 * colder,
                _ => 1. / (1. + 0.15 * colder),
            };
            if climate <= Climate::Cold && !form.traits.contains(&Trait::FrostHardy) {
                form.traits.push(Trait::FrostHardy);
                form.traits.sort();
            }
            let point = self.s.point(members[0]);
            self.taxa.push(Taxon {
                id: form.id,
                parent: Some(id),
                rank: Rank::Form,
                kingdom: form.kingdom,
                epithet: Epithet::Climate(climate),
                descriptor: descriptor(form.kingdom, form.form, form.role).into(),
                origin: point,
                voice: None,
            });
            let leaf = self.occupying(form, &members, Some(range));
            arenas.extend(leaf.arenas.iter().copied());
            self.species.push(leaf);
        }
        arenas
    }
    fn haunt(&mut self, id: Id, cells: &[usize]) {
        let mut held: Vec<u32> = cells.iter().map(|&i| i as u32).collect();
        held.sort_unstable();
        held.dedup();
        self.haunts.insert(id, held);
    }
    /// The creatures of the bestiary this world holds, each species where its ground is
    /// and its kind could have spread to.
    pub fn bestiary(&mut self) -> Result<(), String> {
        let draw = Chance::for_seed(self.seed, "bestiary");
        let root = self.d.id("bestiary", 0);
        let grounds = Grounds::new(self)?;
        for (n, entry) in BESTIARY.iter().enumerate() {
            let asked = |list: &[String]| list.iter().any(|x| x.eq_ignore_ascii_case(entry.name));
            let wanted = asked(&self.c.include);
            // A world at the familiar end holds each creature as often as its rarity
            // allows; toward the strange end, fewer and fewer of them.
            let lean = (self.c.familiar * FAMILIAR_FULL).min(1.);
            let present = wanted || draw.unit([n as f64, 0.]) < lean * entry.rarity.presence();
            if asked(&self.c.exclude) || !present {
                continue;
            }
            let least = match entry.rarity {
                Rarity::Legendary => 3,
                Rarity::Rare => 6,
                _ => RANGE_STATIONS,
            };
            let lands: Vec<Vec<usize>> = entry
                .species
                .iter()
                .map(|k| grounds.meeting(self, k.ground))
                .collect();
            let mut chosen: Vec<usize> = (0..entry.species.len())
                .filter(|&j| lands[j].len() >= least)
                .filter(|&j| {
                    wanted || draw.unit([n as f64, j as f64 + 1.]) < 0.35 + 0.65 * self.c.familiar
                })
                .collect();
            if chosen.is_empty() {
                chosen.extend(
                    (0..entry.species.len())
                        .filter(|&j| lands[j].len() >= least)
                        .max_by_key(|&j| lands[j].len()),
                );
            }
            if chosen.is_empty() {
                continue;
            }
            self.creature(Id::v5(root, entry.name.as_bytes()), entry, &chosen, &lands);
        }
        Ok(())
    }
    /// A bestiary creature as a lineage, with the species `chosen` placed where their
    /// ground is in the arenas the creature spread to from where it is most at home.
    fn creature(&mut self, id: Id, entry: &Entry, chosen: &[usize], lands: &[Vec<usize>]) {
        let all: Vec<usize> = chosen
            .iter()
            .flat_map(|&j| lands[j].iter().copied())
            .collect();
        let mut count: BTreeMap<u16, usize> = BTreeMap::new();
        for &i in &all {
            if let Some(a) = self.arena[i].checked_sub(1) {
                *count.entry(a).or_default() += 1;
            }
        }
        let Some((&home, _)) = count
            .iter()
            .max_by_key(|&(a, n)| (*n, std::cmp::Reverse(*a)))
        else {
            return;
        };
        let reached: BTreeSet<u16> = self
            .spread(home, entry.dispersal)
            .into_iter()
            .flatten()
            .collect();
        let origin = self.s.point(all[0]);
        let known = |taxa: &mut Vec<Taxon>, id: Id, parent: Option<Id>, rank, name: &str, at| {
            taxa.push(Taxon {
                id,
                parent,
                rank,
                kingdom: entry.kingdom,
                epithet: Epithet::Known(name.into()),
                descriptor: entry.name.into(),
                origin: at,
                voice: None,
            });
        };
        known(&mut self.taxa, id, None, Rank::Lineage, entry.name, origin);
        let mut groups: BTreeMap<&str, Id> = BTreeMap::new();
        for &j in chosen {
            let k = &entry.species[j];
            let cells: Vec<usize> = lands[j]
                .iter()
                .copied()
                .filter(|&i| {
                    self.arena[i]
                        .checked_sub(1)
                        .is_some_and(|a| reached.contains(&a))
                })
                .collect();
            let Some(&first) = cells.first() else {
                continue;
            };
            let parent = match k.group {
                Some(g) => *groups.entry(g).or_insert_with(|| {
                    let gid = Id::v5(id, g.as_bytes());
                    known(&mut self.taxa, gid, Some(id), Rank::Group, g, origin);
                    gid
                }),
                None => id,
            };
            let sid = Id::v5(id, k.name.as_bytes());
            let at = self.s.point(first);
            known(&mut self.taxa, sid, Some(parent), Rank::Species, k.name, at);
            let base = self.known_species(sid, id, entry, k, &cells);
            self.place(base, &cells, true);
        }
    }
    /// A bestiary species living on `cells`.
    fn known_species(
        &self,
        id: Id,
        lineage: Id,
        entry: &Entry,
        k: &Known,
        cells: &[usize],
    ) -> Species {
        let t = self.typical(cells);
        let habitat = self.common_habitat(cells);
        let choose = Choices {
            draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
            niche: Niche {
                habitat,
                kingdom: entry.kingdom,
                role: entry.role,
                form: entry.form,
            },
            style: self.arenas[self.arena[t.station].saturating_sub(1) as usize].style,
        };
        let mut traits: Vec<Trait> = entry.traits.iter().chain(k.traits).copied().collect();
        traits.sort();
        traits.dedup();
        let [low, high] = entry.size_m;
        let mut families: Vec<Family> = cells
            .iter()
            .filter_map(|&i| self.habitat[i].map(Family::of))
            .collect();
        families.sort();
        families.dedup();
        Species {
            id,
            lineage,
            band: None,
            kingdom: entry.kingdom,
            role: entry.role,
            form: entry.form,
            leaf: choose.leaf(&t),
            dispersal: entry.dispersal,
            grouping: entry.grouping,
            season: Season::Resident,
            size_m: low * (high / low).powf(choose.draw.unit([13., 0.])),
            tolerance: choose.tolerance(&t, &traits),
            traits,
            families,
            arenas: vec![],
            abundance: entry.rarity.abundance(),
            counted: (entry.rarity.tier() == crate::prominence::Tier::Rare).then_some(Counted {
                territory_km2: entry.territory_km2,
                occupancy: entry.rarity.occupancy(),
            }),
            origin: self.s.point(t.station),
            voice: None,
            pinned: false,
        }
    }
    /// A species or form living on `cells`: the arenas it holds and the conditions it
    /// bears, those of the ground it holds with a margin.
    fn occupying(&self, mut sp: Species, cells: &[usize], band: Option<[f64; 2]>) -> Species {
        let mut arenas: Vec<u16> = cells.iter().map(|&i| self.arena[i] - 1).collect();
        arenas.sort();
        arenas.dedup();
        let (mut winter, mut summer) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut dry, mut wet, mut salt) = (f64::INFINITY, f64::NEG_INFINITY, 0f64);
        for site in cells.iter().filter_map(|&i| self.sites[i].as_ref()) {
            winter = winter.min(site.air.winter_c());
            summer = summer.max(site.air.summer_c());
            dry = dry.min(site.water());
            wet = wet.max(site.water());
            salt = salt.max(site.soil.salinity);
        }
        if winter.is_finite() {
            sp.tolerance.winter_min_c = sp.tolerance.winter_min_c.min(winter - 3.);
            sp.tolerance.summer_max_c = sp.tolerance.summer_max_c.max(summer + 3.);
            sp.tolerance.water = [
                sp.tolerance.water[0].min(dry * 0.8),
                sp.tolerance.water[1].max(wet * 1.25 + 0.05),
            ];
            sp.tolerance.salinity_max = sp.tolerance.salinity_max.max(salt + 0.15);
        }
        sp.arenas = arenas;
        sp.band = band;
        sp
    }
    /// The climates `cells` span that hold enough of them for a form, each with the
    /// winters it keeps to and its stations; climates too thin join their nearest.
    fn climates(&self, cells: &[usize]) -> Vec<(Climate, [f64; 2], Vec<usize>)> {
        const ALL: [Climate; 5] = [
            Climate::Polar,
            Climate::Cold,
            Climate::Temperate,
            Climate::Warm,
            Climate::Tropical,
        ];
        const EDGES: [f64; 6] = [f64::NEG_INFINITY, -18., -4., 8., 18., f64::INFINITY];
        let mut by: [Vec<usize>; 5] = Default::default();
        for &i in cells {
            let Some(site) = self.sites[i].as_ref() else {
                continue;
            };
            by[Climate::of_winter(site.air.winter_c()) as usize].push(i);
        }
        let kept: Vec<usize> = (0..5).filter(|&c| by[c].len() >= RANGE_STATIONS).collect();
        if kept.len() < 2 {
            return vec![];
        }
        // Each climate joins the nearest kept one, the colder on a tie.
        let joins = |c: usize| *kept.iter().min_by_key(|&&k| (k.abs_diff(c), k)).unwrap();
        kept.iter()
            .map(|&k| {
                let joined: Vec<usize> = (0..5).filter(|&c| joins(c) == k).collect();
                let low = EDGES[joined[0]];
                let high = EDGES[joined[joined.len() - 1] + 1];
                let members = joined.iter().flat_map(|&c| by[c].iter().copied()).collect();
                (ALL[k], [low, high], members)
            })
            .collect()
    }
    pub(super) fn common_habitat(&self, cells: &[usize]) -> Habitat {
        let mut count: BTreeMap<Habitat, usize> = BTreeMap::new();
        for h in cells.iter().filter_map(|&i| self.habitat[i]) {
            *count.entry(h).or_default() += 1;
        }
        count
            .into_iter()
            .max_by_key(|&(h, n)| (n, std::cmp::Reverse(h)))
            .map_or(Habitat::Grassland, |(h, _)| h)
    }
    /// The typical site of `cells`, and a station drawn among them.
    pub(super) fn typical(&self, cells: &[usize]) -> Typical {
        let land = self.s.land;
        let mut t = Typical {
            air: Atmosphere::default(),
            water: 0.,
            salinity: 0.,
            station: cells[0],
            count: 0,
        };
        let pick = Chance::for_seed(self.seed, "lineage origin");
        for &i in cells {
            let s = typical_of(self.sites, i, land);
            t.count += 1;
            let w = 1. / t.count as f64;
            let mix = |x: f64, y: f64| x + (y - x) * w;
            t.air.mean_c = mix(t.air.mean_c, s.air.mean_c);
            t.air.seasonal_range_c = mix(t.air.seasonal_range_c, s.air.seasonal_range_c);
            t.air.annual_mm = mix(t.air.annual_mm, s.air.annual_mm);
            t.air.demand_mm = mix(t.air.demand_mm, s.air.demand_mm);
            t.air.seasonal_contrast = mix(t.air.seasonal_contrast, s.air.seasonal_contrast);
            t.air.fog = mix(t.air.fog, s.air.fog);
            t.water = mix(t.water, s.water);
            t.salinity = mix(t.salinity, s.salinity);
            if pick.unit([i as f64, 1.]) < w {
                t.station = i;
            }
        }
        t
    }
    /// Species an author asked for, founded where they asked.
    pub fn request(&mut self) -> Result<(), String> {
        for r in self.c.requests.clone() {
            let land = self.s.land;
            let i = land
                .station(r.near)
                .ok_or("A requested species needs a place on this map")?;
            let h = self.habitat[i].ok_or("A requested species needs a habitat to live in")?;
            let a = self.arena[i]
                .checked_sub(1)
                .ok_or("A requested species needs land or water")?;
            let typical = typical_of(self.sites, i, land);
            let family = Family::of(h);
            let (role, form) = defaults(family, r.kingdom);
            let niche = Niche {
                habitat: h,
                kingdom: r.kingdom,
                role,
                form: r.form.unwrap_or(form),
            };
            let choose = Choices {
                draw: Chance::for_seed(self.seed, "species").about(&r.id.to_bytes()),
                niche,
                style: self.arenas[a as usize].style,
            };
            let grouping = choose.grouping();
            let traits = choose.traits(&typical, &r.traits);
            let lineage = Id::v5(r.id, b"lineage");
            let point = self.s.point(i);
            let descriptor = descriptor(niche.kingdom, niche.form, niche.role);
            self.taxa.push(Taxon {
                id: lineage,
                parent: None,
                rank: Rank::Lineage,
                kingdom: niche.kingdom,
                epithet: Epithet::Speech,
                descriptor: descriptor.into(),
                origin: point,
                voice: None,
            });
            self.taxa.push(Taxon {
                id: r.id,
                parent: Some(lineage),
                rank: Rank::Species,
                kingdom: niche.kingdom,
                epithet: Epithet::Ground(family),
                descriptor: descriptor.into(),
                origin: point,
                voice: None,
            });
            let cells = self
                .census
                .get(&(a, family))
                .cloned()
                .unwrap_or_else(|| vec![i]);
            let sp = Species {
                id: r.id,
                lineage,
                band: None,
                kingdom: niche.kingdom,
                role: niche.role,
                form: niche.form,
                leaf: choose.leaf(&typical),
                dispersal: choose.dispersal(),
                grouping,
                season: choose.season(grouping, &typical),
                size_m: choose.size(&traits),
                tolerance: choose.tolerance(&typical, &traits),
                traits,
                families: vec![family],
                arenas: vec![],
                abundance: 1.,
                counted: None,
                origin: point,
                voice: None,
                pinned: true,
            };
            let leaf = self.occupying(sp, &cells, None);
            self.species.push(leaf);
        }
        Ok(())
    }
}
/// The kinds of member the world's communities need, each with how central it is to
/// them: nought for the first a community calls for.
fn kinds(arenas: &[Arena], census: &BTreeMap<(u16, Family), Vec<usize>>) -> BTreeMap<Kind, usize> {
    let mut out: BTreeMap<Kind, usize> = BTreeMap::new();
    for ((a, family), cells) in census {
        if cells.is_empty() {
            continue;
        }
        for (n, kind) in roles(*family, &arenas[*a as usize].style)
            .into_iter()
            .enumerate()
        {
            let e = out.entry(kind).or_insert(n);
            *e = (*e).min(n);
        }
    }
    out
}
