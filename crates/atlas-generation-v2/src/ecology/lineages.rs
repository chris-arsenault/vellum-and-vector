//! The world's lineages and how they came to live where they do. Land and sea divide
//! into arenas: the sea's connected bodies, the land's lowland parts and the heights
//! between them (barriers.rs), each a set of the map's places. Each kind of member a
//! community needs (a canopy tree, a herd grazer, a hunting flyer) arises once as a
//! lineage in one arena and spreads from there as far as its dispersal carried it over
//! the land's history: across the water that stayed open when the glacial sea was low,
//! and between blocks that were one before they rifted apart. Large land it never reached
//! grows a lineage of its own for the role. A lineage holds one species on each kind of
//! ground it lives on; a population long apart across a wide crossing or a rift is a
//! group of its own species. A species living across several climates takes a form for
//! each. Ground is measured in square kilometres of the places that hold it, the same on
//! any map.
use super::bestiary::{BestiarySpeciesFacts, CreatureFacts, Need, BESTIARY_SPECIES, CREATURES};
use super::species::*;
use super::*;
use crate::chance::ticket;
use crate::continents::LandOrigin;
use crate::past::{EpisodeKind, WorldPast};
use atlas_catalogue::{CatalogueItem, Span};
use std::collections::{BTreeMap, BTreeSet};

/// Square kilometres of a role's ground a land needs to grow its own lineage for a role
/// no lineage reached it with: land the size of New Zealand or Madagascar evolves its
/// own kinds, while smaller land — Tasmania, Sri Lanka — keeps those that reached it.
/// A world fact, the same on any map.
const FOUNDING_KM2: f64 = 150_000.;
/// Square kilometres of one kind of ground a lineage needs to found or keep a species
/// there, and a form in its climate: room for about a hundred territories of the 20 km²
/// a mid-sized animal holds, a population that persists. A world fact, the same on any
/// map.
const RANGE_KM2: f64 = 2_000.;
/// The farthest any lineage crosses open water — spores on the high winds — and so the
/// widest gap between lands worth measuring.
const FARTHEST_CROSSING_M: f64 = 1_500_000.;
/// Shores this many times a rift's half-opening from its axis face each other across it:
/// the opening and the shoulders that rose beside it.
const RIFT_SHORES: f64 = 1.5;
/// How far up the familiar control a world holds the bestiary as fully as each
/// creature's rarity allows: past a little over half, a reader's every expectation.
const FAMILIAR_FULL: f64 = 1.8;
/// A crossing longer than this share of a lineage's reach isolates its new population
/// into species of their own, before the endemism control: 0.3 × (1.6 − endemism).
const ISOLATING: f64 = 0.3;
/// Each land's own character, drawn from the seed so lands of one climate differ: how
/// far its forms lean from the ordinary swings this share of the exaggeration control
/// either way; how fungal its communities are swings this far about the fungi control
/// and leans further by this much of the share of its ground in fungal regimes, so a
/// fungal country breeds fungal kinds; luminous forms reach up to this many times the
/// exaggeration control, armour up to this.
const EXAGGERATION_SWING: f64 = 0.8;
const FUNGAL_SWING: f64 = 0.9;
const FUNGAL_GROUND: f64 = 0.8;
const LUMINOUS: f64 = 1.4;
const ARMOUR: f64 = 0.7;
/// The most central kinds a community calls for — this many — are always founded; a
/// less central one is founded with this chance, rising by this much more with the
/// diversity control. A central kind gains a rival lineage in another large land with
/// this chance times the diversity control.
const CENTRAL_KINDS: usize = 2;
const FOUNDING_CHANCE: [f64; 2] = [0.35, 0.65];
const RIVAL_CHANCE: f64 = 0.4;
/// A bestiary creature present in a world holds each of its kinds whose ground the
/// world offers with this chance, rising by this much more with the familiar control.
const KIND_CHANCE: [f64; 2] = [0.35, 0.65];
/// The share of a place an author's area must cover for the area's favour to hold there.
const FAVOUR_HOLDS: f64 = 0.5;

/// A kind of member a community needs: a kingdom with a body plan in a role.
pub(super) type Kind = (Kingdom, Role, Form);

mod barriers;
pub(super) use barriers::Crossing;

/// What lies between two arenas: open water as it stood when the sea was lowest, a rift
/// between blocks that were once one, or the heights between two parts of one land; and
/// how many metres across.
pub(super) struct Link {
    pub a: u16,
    pub b: u16,
    pub metres: f64,
    pub crossing: Crossing,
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
/// What biogeography works on: the map's domain and places, the site and regime of each
/// place, and the seed and controls it draws under.
pub(super) struct Grounding<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub sites: &'a [Option<super::habitats::Site>],
    pub habitat: Vec<Option<Habitat>>,
    pub seed: u64,
    pub c: &'a BiotaControls,
}
/// The pool while it is built. Cells are the map's places, by their place in
/// `natural.every_place()`.
pub(super) struct Pool<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub seed: u64,
    pub c: &'a BiotaControls,
    pub sites: &'a [Option<super::habitats::Site>],
    pub habitat: Vec<Option<Habitat>>,
    /// The ground each place holds of its own: a region less the bodies within it.
    pub km2: Vec<f64>,
    /// Each place's middle.
    pub points: Vec<Point>,
    pub arenas: Vec<Arena>,
    /// Each place's arena, one past its index; nought where it has none.
    pub arena: Vec<u16>,
    pub links: Vec<Link>,
    /// The places of each kind of ground in each arena.
    census: BTreeMap<(u16, Family), Vec<usize>>,
    pub taxa: Vec<Taxon>,
    pub species: Vec<Species>,
    /// The places of living kinds kept to narrower ground than their regimes.
    pub haunts: BTreeMap<Id, Vec<u32>>,
    /// The lineages that belong to one distinctive landscape.
    pub signatures: Vec<Signature>,
    /// The author's areas favouring a creature the world holds, by its lineage.
    pub favoured: Vec<Zone<Id>>,
}
/// Where each condition of the ground holds, worked out once for the bestiary.
struct Grounds {
    /// Places within reach of each kind of landscape, by kind and metres.
    near: BTreeMap<(SupportKind, u64), Vec<bool>>,
}
impl Grounds {
    fn new(pool: &Pool<'_>) -> Result<Self, String> {
        let mut near = BTreeMap::new();
        for k in BESTIARY_SPECIES.iter() {
            for need in k.ground {
                if let Need::Near {
                    kind,
                    within_m: metres,
                } = *need
                {
                    if let std::collections::btree_map::Entry::Vacant(e) =
                        near.entry((kind, metres as u64))
                    {
                        e.insert(pool.within(kind, metres)?);
                    }
                }
            }
        }
        Ok(Self { near })
    }
    /// The places where every need holds.
    fn meeting(&self, pool: &Pool<'_>, needs: &[Need]) -> Vec<usize> {
        (0..pool.km2.len())
            .filter(|&i| pool.habitat[i].is_some())
            .filter(|&i| needs.iter().all(|n| self.meets(pool, *n, i)))
            .collect()
    }
    fn meets(&self, pool: &Pool<'_>, need: Need, i: usize) -> bool {
        let place = pool.place(i);
        let c = pool.natural.conditions(place);
        let land = !pool.water(i);
        match need {
            Need::Families(f) => pool.habitat[i].is_some_and(|h| f.contains(&Family::of(h))),
            Need::Above(m) => land && c.high_m >= m,
            Need::Coast(m) => land && c.coast_km > 0. && c.coast_m() <= m.max(c.half_width_m),
            Need::Winter(Span { low, high }) => pool.sites[i]
                .as_ref()
                .is_some_and(|s| (low..high).contains(&s.air.winter_c())),
            Need::Near { kind, within_m } => self.near[&(kind, within_m as u64)][i],
            Need::Deep(m) => {
                matches!(place, Place::Body(b) if pool.natural.bodies[b].kind.sea())
                    && c.low_m <= -m
            }
        }
    }
}
impl<'a> Pool<'a> {
    /// The place of cell `i`.
    pub(super) fn place(&self, i: usize) -> Place {
        let n = self.natural.regions.len();
        if i < n {
            Place::Region(i)
        } else {
            Place::Body(i - n)
        }
    }
    /// Whether cell `i` is water: a lake or the sea.
    pub(super) fn water(&self, i: usize) -> bool {
        matches!(self.place(i), Place::Body(b) if self.natural.bodies[b].kind.water())
    }
    /// The ground `cells` hold, in square kilometres.
    pub(super) fn area(&self, cells: &[usize]) -> f64 {
        cells.iter().map(|&i| self.km2[i]).sum()
    }
    /// The places within `metres` of a landscape of `kind`.
    fn within(&self, kind: SupportKind, metres: f64) -> Result<Vec<bool>, String> {
        let k = self.d.k;
        let shapes: Vec<Geometry> = self
            .d
            .supports(&[kind])
            .map(|s| s.geometry.clone())
            .collect();
        let Some(all) = union(k, &shapes)? else {
            return Ok(vec![false; self.km2.len()]);
        };
        (0..self.km2.len())
            .map(|i| {
                let (g, _, _) = self.natural.shape(self.place(i));
                Ok(k.distance(g, &all)? <= metres)
            })
            .collect()
    }
    pub fn new(g: &Grounding<'a>) -> Result<Self, String> {
        let natural = g.natural;
        let k = g.d.k;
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
        Ok(Self {
            d: g.d,
            natural,
            seed: g.seed,
            c: g.c,
            sites: g.sites,
            habitat: g.habitat.clone(),
            km2,
            points,
            arenas: vec![],
            arena: vec![0; places.len()],
            links: vec![],
            census: BTreeMap::new(),
            taxa: vec![],
            species: vec![],
            haunts: BTreeMap::new(),
            signatures: vec![],
            favoured: vec![],
        })
    }
    /// The sea's connected bodies, and the land parted along its heights, each an arena
    /// with a style of its own, the kinds of ground each holds, and the crossings between
    /// land arenas.
    pub fn arenas(&mut self, past: Option<&WorldPast>) -> Result<(), String> {
        let draw = Chance::for_seed(self.seed, "arena style");
        let parts = barriers::parts(self)?;
        let mut order: Vec<usize> = (0..parts.groups.len()).collect();
        let area = |g: usize| self.area(&parts.groups[g].1);
        order.sort_by(|&a, &b| area(b).total_cmp(&area(a)).then(a.cmp(&b)));
        let mut index = vec![0u16; order.len()];
        for (n, &g) in order.iter().enumerate() {
            index[g] = n as u16;
            let (kind, cells) = &parts.groups[g];
            let first = *cells.iter().min().unwrap();
            let id = Id::v5(
                self.natural.shape(self.place(first)).2,
                b"biogeographic arena",
            );
            let key = [id_seed(id) as f64 % 1e6, 0.];
            let e = self.c.exaggeration;
            let ground = self.area(cells).max(f64::MIN_POSITIVE);
            let fungal_ground = cells
                .iter()
                .filter(|&&i| self.habitat[i].is_some_and(Habitat::fungal))
                .map(|&i| self.km2[i])
                .sum::<f64>()
                / ground;
            let style = Style {
                exaggeration: (e + (draw.unit(key) - 0.5) * EXAGGERATION_SWING * e.max(0.2))
                    .clamp(0., 1.),
                fungal: (self.c.fungi
                    + (draw.unit([key[0], 1.]) - 0.5) * FUNGAL_SWING
                    + FUNGAL_GROUND * fungal_ground)
                    .clamp(0., 1.),
                luminous: (draw.unit([key[0], 2.]) * e * LUMINOUS).clamp(0., 1.),
                armour: draw.unit([key[0], 3.]) * ARMOUR,
            };
            let mut cells = cells.clone();
            cells.sort_unstable();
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
                kind: *kind,
                km2: self.area(&cells),
                style,
            });
        }
        // The sea fell furthest in the last great cold; ground it bared joined land.
        let low = past
            .and_then(|p| p.episode(EpisodeKind::GlacialMaximum))
            .map_or(0., |e| e.sea_level_m.min(0.));
        self.links = self.crossings(low)?;
        self.links.extend(self.rifts()?);
        self.links
            .extend(parts.ranges.iter().map(|&(a, b, metres)| {
                let (a, b) = (index[a], index[b]);
                Link {
                    a: a.min(b),
                    b: a.max(b),
                    metres,
                    crossing: Crossing::Range,
                }
            }));
        Ok(())
    }
    /// The land of each land arena: its regions joined.
    fn land_of(&self, a: u16) -> Result<Option<Geometry>, String> {
        let shapes: Vec<Geometry> = (0..self.natural.regions.len())
            .filter(|&r| self.arena[r] == a + 1)
            .map(|r| self.natural.regions[r].geometry.clone())
            .collect();
        union(self.d.k, &shapes)
    }
    /// The water between land arenas, as it stood when the sea stood at `low`: arenas on
    /// one stretch of the land the low sea bared meet across nothing; others across the
    /// gap between their low-sea shores, where some lineage could cross it.
    fn crossings(&self, low: f64) -> Result<Vec<Link>, String> {
        let k = self.d.k;
        let land: Vec<u16> = (0..self.arenas.len() as u16)
            .filter(|&a| self.arenas[a as usize].kind == ArenaKind::Land)
            .collect();
        // The land the low sea left: what stands above it, read from the terrain.
        let bared = if low < 0. {
            let terrain = self.d.terrain.evaluator(k)?;
            let detail = self.d.detail_map();
            let height = |p: Point| terrain.height(p, detail.at(p));
            self.d.field_tracer()?.above(self.d.frame, &height, low)?
        } else {
            None
        };
        let bared_parts: Vec<(Bounds, Geometry)> = match bared.and_then(atlas_map::regions::polygon)
        {
            Some(Geometry::MultiPolygon { coordinates }) => coordinates
                .into_iter()
                .map(|coordinates| {
                    let g = Geometry::Polygon { coordinates };
                    Ok((k.bounds(&g)?, g))
                })
                .collect::<Result<_, String>>()?,
            Some(other) => vec![(k.bounds(&other)?, other)],
            None => vec![],
        };
        let shores = land
            .iter()
            .map(|&a| self.shore(a, &bared_parts))
            .collect::<Result<Vec<_>, String>>()?;
        let shore_bounds: Vec<Option<Bounds>> = shores
            .iter()
            .map(|g| g.as_ref().map(|x| k.bounds(x)).transpose())
            .collect::<Result<_, _>>()?;
        let mut out = vec![];
        for i in 0..land.len() {
            for j in i + 1..land.len() {
                let (Some(x), Some(y)) = (&shores[i], &shores[j]) else {
                    continue;
                };
                if let (Some(bx), Some(by)) = (shore_bounds[i], shore_bounds[j]) {
                    let pad = FARTHEST_CROSSING_M;
                    if bx.2 + pad < by.0
                        || by.2 + pad < bx.0
                        || bx.3 + pad < by.1
                        || by.3 + pad < bx.1
                    {
                        continue;
                    }
                }
                let metres = k.distance(x, y)?;
                if metres <= FARTHEST_CROSSING_M {
                    out.push(Link {
                        a: land[i],
                        b: land[j],
                        metres,
                        crossing: Crossing::Sea,
                    });
                }
            }
        }
        Ok(out)
    }
    /// Arena `a`'s shore when the sea stood low: its land and the stretches of `bared`
    /// land it stands on.
    fn shore(&self, a: u16, bared: &[(Bounds, Geometry)]) -> Result<Option<Geometry>, String> {
        let k = self.d.k;
        let Some(own) = self.land_of(a)? else {
            return Ok(None);
        };
        let ob = k.bounds(&own)?;
        let mut pieces = vec![own.clone()];
        for (pb, part) in bared {
            if ob.2 < pb.0 || pb.2 < ob.0 || ob.3 < pb.1 || pb.3 < ob.1 {
                continue;
            }
            if k.relation(part, &own, atlas_map::spatial::Predicate::Intersects)? {
                pieces.push(part.clone());
            }
        }
        union(k, &pieces)
    }
    /// Land arenas facing each other across a rift: blocks that were one before it
    /// opened, sharing the lineages older than the sea between them.
    fn rifts(&self) -> Result<Vec<Link>, String> {
        let k = self.d.k;
        let region_bounds: Vec<Bounds> = self
            .natural
            .regions
            .iter()
            .map(|r| k.bounds(&r.geometry))
            .collect::<Result<_, _>>()?;
        let mut links = vec![];
        for mass in &self.d.terrain.continents.land {
            let LandOrigin::Rifted { axis, half_opening } = &mass.origin else {
                continue;
            };
            let Some(zone) = k.buffer(axis, half_opening * RIFT_SHORES)? else {
                continue;
            };
            let zb = k.bounds(&zone)?;
            let mut facing: BTreeSet<u16> = BTreeSet::new();
            for r in 0..self.natural.regions.len() {
                let Some(a) = self.arena[r].checked_sub(1) else {
                    continue;
                };
                let rb = region_bounds[r];
                if self.natural.regions[r].conditions.coast_km > 0.
                    && rb.2 >= zb.0
                    && zb.2 >= rb.0
                    && rb.3 >= zb.1
                    && zb.3 >= rb.1
                    && k.relation(
                        &self.natural.regions[r].geometry,
                        &zone,
                        atlas_map::spatial::Predicate::Intersects,
                    )?
                {
                    facing.insert(a);
                }
            }
            let facing: Vec<u16> = facing.into_iter().collect();
            for (n, &a) in facing.iter().enumerate() {
                for &b in &facing[n + 1..] {
                    links.push(Link {
                        a,
                        b,
                        metres: 0.,
                        crossing: Crossing::Rift,
                    });
                }
            }
        }
        Ok(links)
    }
    /// The places of arena `a` whose ground calls for `kind`.
    fn calling(&self, a: u16, kind: Kind) -> Vec<(Family, &Vec<usize>)> {
        let style = &self.arenas[a as usize].style;
        self.census
            .range((a, Family::Wooded)..=(a, Family::Fresh))
            .filter(|((_, f), _)| roles(*f, style).contains(&kind))
            .map(|((_, f), cells)| (*f, cells))
            .collect()
    }
    /// The ground of arena `a` that calls for `kind`, in square kilometres.
    fn calling_km2(&self, a: u16, kind: Kind) -> f64 {
        self.calling(a, kind)
            .iter()
            .map(|(_, c)| self.area(c))
            .sum()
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
            if rank > CENTRAL_KINDS
                && draw.unit(key) > FOUNDING_CHANCE[0] + FOUNDING_CHANCE[1] * self.c.diversity
            {
                continue;
            }
            let ground: Vec<f64> = (0..self.arenas.len() as u16)
                .map(|a| self.calling_km2(a, kind))
                .collect();
            let mut open: BTreeSet<u16> = (0..ground.len() as u16)
                .filter(|&a| ground[a as usize] > 0.)
                .collect();
            let mut least = RANGE_KM2;
            let mut n = 0.;
            let mut origins = vec![];
            loop {
                let candidates: Vec<u16> = open
                    .iter()
                    .copied()
                    .filter(|&a| ground[a as usize] >= least)
                    .collect();
                let weights: Vec<f64> = candidates.iter().map(|&a| ground[a as usize]).collect();
                let Some(pick) = ticket(draw.unit([key[0], key[1] + 7. * n]), &weights) else {
                    break;
                };
                let origin = candidates[pick];
                origins.push(origin);
                for a in self.lineage(kind, origin) {
                    open.remove(&a);
                }
                open.remove(&origin);
                least = FOUNDING_KM2;
                n += 1.;
            }
            // Where diversity allows, a second lineage of the kind competes with the
            // first, arising in another large arena.
            let rival: Vec<u16> = (0..ground.len() as u16)
                .filter(|&a| ground[a as usize] >= FOUNDING_KM2 && !origins.contains(&a))
                .collect();
            if rank <= CENTRAL_KINDS
                && !rival.is_empty()
                && draw.unit([key[0], key[1] + 0.5]) < RIVAL_CHANCE * self.c.diversity
            {
                let weights: Vec<f64> = rival.iter().map(|&a| ground[a as usize]).collect();
                if let Some(pick) = ticket(draw.unit([key[0], key[1] + 0.25]), &weights) {
                    self.lineage(kind, rival[pick]);
                }
            }
        }
    }
    /// One of `cells` drawn by its ground, at `u`.
    fn drawn(&self, cells: &[usize], u: f64) -> usize {
        let weights: Vec<f64> = cells.iter().map(|&i| self.km2[i].max(1e-9)).collect();
        cells[ticket(u, &weights).unwrap_or(0)]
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
        let home = self.drawn(&cells, draw.unit([0., 0.]));
        let choose = Choices {
            draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
            niche: Niche {
                habitat: self.habitat[home].unwrap_or(Habitat::Grassland),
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
            origin: self.points[home],
            voice: None,
        });
        let realms = self.spread(origin, founder.dispersal);
        let mut lived = BTreeSet::new();
        for (r, arenas) in realms.iter().enumerate() {
            let parent = if r == 0 {
                id
            } else {
                let group = Id::v5(id, format!("isolate {r}").as_bytes());
                let first = self.first_place(arenas[0], kind).unwrap_or(home);
                self.taxa.push(Taxon {
                    id: group,
                    parent: Some(id),
                    rank: Rank::Group,
                    kingdom: kind.0,
                    epithet: Epithet::Isolate,
                    descriptor: descriptor(kind.0, kind.2, kind.1).into(),
                    origin: self.points[first],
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
                if self.area(&cells) < RANGE_KM2 {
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
    fn first_place(&self, a: u16, kind: Kind) -> Option<usize> {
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
                let Some(apart) = link
                    .crossing
                    .passage(link.metres, dispersal, reach, isolating)
                else {
                    continue;
                };
                let d = best[&a] + link.metres;
                if best.get(&b).is_some_and(|&e| e <= d) {
                    continue;
                }
                best.insert(b, d);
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
        let first = self.arena[t.place].saturating_sub(1);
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
            origin: self.points[t.place],
            voice: None,
            pinned: false,
            favoured: false,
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
        self.place_species(base, cells, false)
    }
    /// Place a species on `cells`, with a form for each climate it spans; `narrow` keeps
    /// it to those places rather than all of its regimes. The arenas it lives in.
    pub(super) fn place_species(
        &mut self,
        base: Species,
        cells: &[usize],
        narrow: bool,
    ) -> Vec<u16> {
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
            let point = self.points[members[0]];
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
        for creature in CREATURES.iter() {
            let key = creature.entry.key;
            let draw = draw.about(creature.id().as_bytes());
            let favour = self.favour(creature)?;
            let favoured = favour.iter().any(|&f| f);
            let wanted = self.c.include.contains(&key) || favoured;
            // A world at the familiar end holds each creature as often as its rarity
            // allows; toward the strange end, fewer and fewer of them.
            let lean = (self.c.familiar * FAMILIAR_FULL).min(1.);
            let present = wanted || draw.unit([0., 0.]) < lean * creature.rarity.presence();
            if self.c.exclude.contains(&key) || !present {
                continue;
            }
            // Room for so many of its territories.
            let least = creature.rarity.least_territories() * creature.territory_km2;
            let kinds: Vec<&BestiarySpeciesFacts> = creature.species().collect();
            let lands: Vec<Vec<usize>> = kinds
                .iter()
                .map(|k| grounds.meeting(self, k.ground))
                .collect();
            // Every kind whose ground holds in a favoured area lives there.
            let inside = |j: usize| {
                let held: Vec<usize> = lands[j].iter().copied().filter(|&i| favour[i]).collect();
                self.area(&held) >= least
            };
            let mut chosen: Vec<usize> = (0..kinds.len())
                .filter(|&j| self.area(&lands[j]) >= least)
                .filter(|&j| {
                    inside(j)
                        || wanted && !favoured
                        || draw.about(kinds[j].id().as_bytes()).unit([1., 0.])
                            < KIND_CHANCE[0] + KIND_CHANCE[1] * self.c.familiar
                })
                .collect();
            if chosen.is_empty() {
                chosen.extend(
                    (0..kinds.len())
                        .filter(|&j| self.area(&lands[j]) >= least)
                        .max_by(|&a, &b| {
                            self.area(&lands[a])
                                .total_cmp(&self.area(&lands[b]))
                                .then(b.cmp(&a))
                        }),
                );
            }
            if chosen.is_empty() {
                continue;
            }
            let id = Id::v5(root, creature.id().as_bytes());
            self.creature(id, creature, &chosen, &lands, &favour);
            let zones = self.c.favoured.iter();
            self.favoured
                .extend(zones.filter(|z| z.kind == key).map(|z| Zone {
                    id: z.id,
                    geometry: z.geometry.clone(),
                    kind: id,
                }));
        }
        Ok(())
    }
    /// The places most of which an author's areas favouring `creature` cover.
    fn favour(&self, creature: &CreatureFacts) -> Result<Vec<bool>, String> {
        let k = self.d.k;
        let zones: Vec<Geometry> = self
            .c
            .favoured
            .iter()
            .filter(|z| z.kind == creature.entry.key)
            .map(|z| z.geometry.clone())
            .collect();
        if zones.is_empty() {
            return Ok(vec![false; self.km2.len()]);
        }
        (0..self.km2.len())
            .map(|i| {
                let (g, km2, _) = self.natural.shape(self.place(i));
                let covered: f64 = k.intersection_areas(g, &zones)?.iter().sum::<f64>() / 1e6;
                Ok(km2 > 0. && covered / km2 >= FAVOUR_HOLDS)
            })
            .collect()
    }
    /// A bestiary creature as a lineage, with the species `chosen` placed where their
    /// ground is in the arenas the creature spread to from where it is most at home: in
    /// an author's favoured area where there is one.
    fn creature(
        &mut self,
        id: Id,
        creature: &CreatureFacts,
        chosen: &[usize],
        lands: &[Vec<usize>],
        favour: &[bool],
    ) {
        let kinds: Vec<&BestiarySpeciesFacts> = creature.species().collect();
        let all: Vec<usize> = chosen
            .iter()
            .flat_map(|&j| lands[j].iter().copied())
            .collect();
        let favoured = favour.iter().any(|&f| f);
        let mut ground: BTreeMap<u16, f64> = BTreeMap::new();
        for &i in all.iter().filter(|&&i| !favoured || favour[i]) {
            if let Some(a) = self.arena[i].checked_sub(1) {
                *ground.entry(a).or_default() += self.km2[i];
            }
        }
        let Some((&home, _)) = ground
            .iter()
            .max_by(|a, b| a.1.total_cmp(b.1).then(b.0.cmp(a.0)))
        else {
            return;
        };
        let reached: BTreeSet<u16> = self
            .spread(home, creature.dispersal)
            .into_iter()
            .flatten()
            .collect();
        let origin = self.points[all[0]];
        let folk_name = creature.id();
        let known = |taxa: &mut Vec<Taxon>, id: Id, parent: Option<Id>, rank, name: &str, at| {
            taxa.push(Taxon {
                id,
                parent,
                rank,
                kingdom: creature.kingdom,
                epithet: Epithet::Known(name.into()),
                descriptor: folk_name.clone(),
                origin: at,
                voice: None,
            });
        };
        known(&mut self.taxa, id, None, Rank::Lineage, &folk_name, origin);
        let mut groups: BTreeMap<&str, Id> = BTreeMap::new();
        for &j in chosen {
            let k = kinds[j];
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
            let sid = Id::v5(id, k.epithet.as_bytes());
            let at = self.points[first];
            known(
                &mut self.taxa,
                sid,
                Some(parent),
                Rank::Species,
                k.epithet,
                at,
            );
            let mut base = self.known_species(sid, id, creature, k, &cells);
            base.favoured = cells.iter().any(|&i| favour[i]);
            self.place_species(base, &cells, true);
        }
    }
    /// A bestiary species living on `cells`.
    fn known_species(
        &self,
        id: Id,
        lineage: Id,
        creature: &CreatureFacts,
        k: &BestiarySpeciesFacts,
        cells: &[usize],
    ) -> Species {
        let t = self.typical(cells);
        let habitat = self.common_habitat(cells);
        let choose = Choices {
            draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
            niche: Niche {
                habitat,
                kingdom: creature.kingdom,
                role: creature.role,
                form: creature.form,
            },
            style: self.arenas[self.arena[t.place].saturating_sub(1) as usize].style,
        };
        let mut traits: Vec<Trait> = creature.traits.iter().chain(k.traits).copied().collect();
        traits.sort();
        traits.dedup();
        let Span { low, high } = creature.size_m;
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
            kingdom: creature.kingdom,
            role: creature.role,
            form: creature.form,
            leaf: choose.leaf(&t),
            dispersal: creature.dispersal,
            grouping: creature.grouping,
            season: Season::Resident,
            size_m: low * (high / low).powf(choose.draw.unit([13., 0.])),
            tolerance: choose.tolerance(&t, &traits),
            traits,
            families,
            arenas: vec![],
            abundance: creature.rarity.abundance(),
            counted: (creature.rarity.tier() == crate::prominence::Tier::Rare).then_some(Counted {
                territory_km2: creature.territory_km2,
                occupancy: creature.rarity.occupancy(),
            }),
            origin: self.points[t.place],
            voice: None,
            pinned: false,
            favoured: false,
        }
    }
    /// A species or form living on `cells`: the arenas it holds and the conditions it
    /// bears, those of the ground it holds with a margin.
    fn occupying(&self, mut sp: Species, cells: &[usize], band: Option<[f64; 2]>) -> Species {
        let mut arenas: Vec<u16> = cells
            .iter()
            .filter_map(|&i| self.arena[i].checked_sub(1))
            .collect();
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
    /// The climates `cells` span that hold enough ground for a form, each with the
    /// winters it keeps to and its places; climates too thin join their nearest.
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
        let kept: Vec<usize> = (0..5).filter(|&c| self.area(&by[c]) >= RANGE_KM2).collect();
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
    /// The regime most of `cells`' ground holds.
    pub(super) fn common_habitat(&self, cells: &[usize]) -> Habitat {
        let mut ground: BTreeMap<Habitat, f64> = BTreeMap::new();
        for &i in cells {
            if let Some(h) = self.habitat[i] {
                *ground.entry(h).or_default() += self.km2[i];
            }
        }
        ground
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map_or(Habitat::Grassland, |(h, _)| h)
    }
    /// The typical site of `cells`, each by its ground, and a place drawn among them by
    /// its ground.
    pub(super) fn typical(&self, cells: &[usize]) -> Typical {
        let total = self.area(cells).max(f64::MIN_POSITIVE);
        let mut t = Typical {
            air: Atmosphere::default(),
            water: 0.,
            salinity: 0.,
            place: cells[0],
        };
        let mut parts = vec![];
        for &i in cells {
            let s = typical_of(self.sites, self.natural, i);
            let w = if total > f64::MIN_POSITIVE {
                self.km2[i] / total
            } else {
                1. / cells.len() as f64
            };
            parts.push((w, s.air));
            t.water += w * s.water;
            t.salinity += w * s.salinity;
        }
        t.air = super::regions::weighted_air(&parts);
        let pick = Chance::for_seed(self.seed, "lineage origin");
        t.place = self.drawn(cells, pick.unit([cells[0] as f64, cells.len() as f64]));
        t
    }
    /// Species an author asked for, founded where they asked.
    pub fn request(&mut self) -> Result<(), String> {
        let places = self.natural.places(self.d.k)?;
        for r in self.c.requests.clone() {
            let place = places
                .at(r.near)?
                .ok_or("A requested species needs a place on this map")?;
            let i = match place {
                Place::Region(r) => r,
                Place::Body(b) => self.natural.regions.len() + b,
            };
            let h = self.habitat[i].ok_or("A requested species needs a habitat to live in")?;
            let a = self.arena[i]
                .checked_sub(1)
                .ok_or("A requested species needs land or water")?;
            let typical = typical_of(self.sites, self.natural, i);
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
            let point = r.near;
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
                favoured: false,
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
