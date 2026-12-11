//! Wildlife ranges on natural regions. A kind holds a region where a reader meets it over
//! at least half the region's ground, and its standing there is its mean density, a share
//! of what the richest ground feeds it. In each region the kind of greatest standing for
//! each way of living — herds, territories, haunts, colonies' foraging — holds that
//! region's range of that kind; regions one kind holds for one way that meet are one
//! range, edged by the regions' edges. A world draws its great herds, where the
//! country's own growth is a herd's food, and their migrations; a finer map draws every way of living, keeps its parent's ranges with their
//! identities, and adds only on regions its parent left to no one.
//!
//! A migrant's herd ground divides by the regions' winters: ground with hard winters is
//! its summer range, the rest its winter range, joined by the route its kind crosses
//! most easily. A colony nests at a station of its foraging range drawn by density on a
//! coast, a cliff or wet ground. Every kind holding a region, drawn or not, is kept for
//! the processes that hunt, fish and fear it.
use super::*;

/// Held regions that meet, joined: their ground and the regions in it.
struct Part {
    geometry: Geometry,
    regions: Vec<usize>,
}
/// The share of a region's ground a kind must be met on to hold the region.
const HELD_SHARE: f64 = 0.5;
/// Whether a herd masses on a region whose own stand is `v`: herds gather in great
/// numbers only where the country's own growth is their food — grazers on open ground,
/// browsers on shrubland, fungus-eaters under a fungal canopy — not in its glades and
/// edges. A world shows those great herds and leaves the thin herds of woods to finer
/// maps.
fn masses(sp: &Species, v: Option<StandSample>) -> bool {
    let Some(v) = v else {
        return false;
    };
    match sp.role {
        Role::Grazer => matches!(
            v.kind,
            CoverKind::Grass | CoverKind::Moss | CoverKind::Reeds | CoverKind::Shrub
        ),
        Role::Browser => v.kind == CoverKind::Shrub,
        Role::Fungivore => v.kind == CoverKind::Fungal,
        _ => false,
    }
}

/// A kind holding a natural region's ground at its way of living's level.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    pub region: Id,
    pub species: Id,
    pub kind: RangeKind,
    /// Its mean density over the region.
    pub standing: f64,
}
/// What ranges are made of: the map, its places with their sites and ground, its natural
/// regions, and the controls.
pub(super) struct Ranging<'a> {
    pub d: &'a Domain<'a>,
    pub sites: &'a [Option<super::super::habitats::Site>],
    pub natural: &'a NaturalRegions,
    pub ground: &'a Ground,
    /// Each place's stand.
    pub stands: &'a [Option<StandSample>],
    pub seed: u64,
    pub c: &'a FaunaControls,
    /// Whether this is a world map, which draws only its great herds and migrations.
    pub world: bool,
}
/// The way of living a range kind contests a region for.
fn way(kind: RangeKind) -> RangeKind {
    match kind {
        RangeKind::SummerRange | RangeKind::WinterRange | RangeKind::MigrationRoute => {
            RangeKind::HerdRange
        }
        RangeKind::Colony => RangeKind::Foraging,
        k => k,
    }
}
impl Ranging<'_> {
    /// The ranges this map draws, its parent's first, and every kind holding each region.
    pub fn all(
        &self,
        animals: &[&Species],
        density: &[Vec<f32>],
        prey: &[Vec<Id>],
        inherited: Vec<WildRange>,
    ) -> Result<(Vec<WildRange>, Vec<Held>), String> {
        let members = self.members();
        let claimed = self.claimed(&inherited)?;
        let contest = self.contest(animals, density, &members, &claimed);
        let mut out = inherited;
        for ((kind, k), held_regions) in contest.won(self.world) {
            let sp = animals[k];
            let pop = Population {
                sp,
                density: &density[k],
                prey: &prey[k],
            };
            if kind == RangeKind::HerdRange && sp.season == Season::Migratory {
                out.extend(self.migration(&pop, &members, &held_regions)?);
                continue;
            }
            let ranges = self.ranges(&pop, kind, &held_regions)?;
            if kind == RangeKind::Foraging {
                for r in &ranges {
                    out.extend(self.colony(&pop, &members, r)?);
                }
            }
            out.extend(ranges);
        }
        Ok((out, contest.held))
    }
    /// The places of each natural region: the region, and the bodies of ground it holds.
    fn members(&self) -> Vec<Vec<usize>> {
        let n = self.natural.regions.len();
        let mut members: Vec<Vec<usize>> = (0..n).map(|r| vec![r]).collect();
        for (b, body) in self.natural.bodies.iter().enumerate() {
            if let (Some(r), false) = (body.region, body.kind.water()) {
                members[r as usize].push(n + b);
            }
        }
        members
    }
    /// The regions a parent's range holds, by way of living: they stay its kind's.
    fn claimed(&self, inherited: &[WildRange]) -> Result<BTreeSet<(RangeKind, usize)>, String> {
        let k = self.d.k;
        let mut claimed = BTreeSet::new();
        for r in inherited {
            for (n, region) in self.natural.regions.iter().enumerate() {
                if k.covers_points(&r.geometry, &[k.interior_position(&region.geometry)?])?[0] {
                    claimed.insert((way(r.kind), n));
                }
            }
        }
        Ok(claimed)
    }
    /// Every kind holding each region, and for each way of living and region not claimed
    /// the kind of greatest standing there, ties to the lower identity.
    fn contest(
        &self,
        animals: &[&Species],
        density: &[Vec<f32>],
        members: &[Vec<usize>],
        claimed: &BTreeSet<(RangeKind, usize)>,
    ) -> Contest {
        let mut out = Contest::default();
        for (k, sp) in animals.iter().enumerate() {
            if density[k].is_empty() || sp.counted.is_some() {
                continue;
            }
            let kind = RangeKind::of(sp);
            for (n, cells) in members.iter().enumerate() {
                let Some(standing) = standing(&density[k], cells, &self.ground.km2) else {
                    continue;
                };
                out.held.push(Held {
                    region: self.natural.regions[n].id,
                    species: sp.id,
                    kind,
                    standing,
                });
                if kind == RangeKind::Waters || claimed.contains(&(kind, n)) {
                    continue;
                }
                // A world draws only the herds that mass there.
                if self.world && kind == RangeKind::HerdRange && !masses(sp, self.stands[n]) {
                    continue;
                }
                let better = out
                    .best
                    .get(&(kind, n))
                    .is_none_or(|&(s, j)| standing > s || (standing == s && sp.id < animals[j].id));
                if better {
                    out.best.insert((kind, n), (standing, k));
                }
            }
        }
        out
    }
    /// Each set of `held` regions that meets, joined, with the regions inside it, where it
    /// is at least the map's least region: smaller ground is below what the map shows.
    fn parts(&self, held: &[usize]) -> Result<Vec<Part>, String> {
        if held.is_empty() {
            return Ok(vec![]);
        }
        let k = self.d.k;
        let regions = &self.natural.regions;
        let shapes: Vec<Geometry> = held.iter().map(|&n| regions[n].geometry.clone()).collect();
        let Some(whole) = k.union_all(&shapes)?.and_then(atlas_map::regions::polygon) else {
            return Ok(vec![]);
        };
        let mut out = vec![];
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
            let ground: f64 = inside.iter().map(|&n| regions[n].area_km2).sum();
            if !inside.is_empty() && ground >= self.natural.least_km2 {
                out.push(Part {
                    geometry: part,
                    regions: inside,
                });
            }
        }
        Ok(out)
    }
    /// The regions of `held` the map can show, in its parts.
    fn shown(&self, held: &[usize]) -> Result<Vec<usize>, String> {
        Ok(self
            .parts(held)?
            .into_iter()
            .flat_map(|p| p.regions)
            .collect())
    }
    /// The ranges of one kind's held regions: each set of them that meets, joined.
    fn ranges(
        &self,
        pop: &Population<'_>,
        kind: RangeKind,
        held: &[usize],
    ) -> Result<Vec<WildRange>, String> {
        let regions = &self.natural.regions;
        let mut out = vec![];
        for Part {
            geometry: part,
            regions: inside,
        } in self.parts(held)?
        {
            let Some(&largest) = inside
                .iter()
                .max_by(|&&a, &&b| regions[a].area_km2.total_cmp(&regions[b].area_km2))
            else {
                continue;
            };
            let mean = mean_density(pop.density, &inside, &self.ground.km2);
            let id = Id::v5(
                regions[largest].id,
                format!("{} {}", class_name(kind), pop.sp.id).as_bytes(),
            );
            // The range is where the kind stands thickest across its regions: its
            // regions' ground, each by its standing against the best.
            let standing = |n: usize| mean_density(pop.density, &[n], &self.ground.km2);
            let Some(geometry) = heart(self.d, self.natural, &part, &inside, &standing, id)? else {
                continue;
            };
            out.push(WildRange {
                id,
                species: pop.sp.id,
                kind,
                geometry,
                abundance: mean.clamp(0., 1.),
                prey: pop.prey.to_vec(),
            });
        }
        Ok(out)
    }
    /// A migrant's summer range on its held ground with hard winters and its winter range
    /// on the rest, and the route between their hearts; a herd ground where all its ground
    /// lies on one side.
    fn migration(
        &self,
        pop: &Population<'_>,
        members: &[Vec<usize>],
        held: &[usize],
    ) -> Result<Vec<WildRange>, String> {
        let regions = &self.natural.regions;
        let hard =
            |n: &usize| matches!(regions[*n].character.warmth, Warmth::Polar | Warmth::Boreal);
        let (summer, winter): (Vec<usize>, Vec<usize>) = held.iter().copied().partition(hard);
        // Each side as the map can show it: a side only on ground too small to show
        // leaves the herd one ground.
        let (summer, winter) = (self.shown(&summer)?, self.shown(&winter)?);
        if summer.is_empty() || winter.is_empty() {
            return self.ranges(pop, RangeKind::HerdRange, held);
        }
        let mut out = self.ranges(pop, RangeKind::SummerRange, &summer)?;
        out.extend(self.ranges(pop, RangeKind::WinterRange, &winter)?);
        // Each side's heart: its region the kind stands best in.
        let heart = |ground: &[usize]| {
            ground.iter().copied().max_by(|&a, &b| {
                let s = |r: usize| mean_density(pop.density, &members[r], &self.ground.km2);
                s(a).total_cmp(&s(b)).then(b.cmp(&a))
            })
        };
        let (Some(from), Some(to)) = (heart(&summer), heart(&winter)) else {
            return Ok(out);
        };
        let gap = distance(self.ground.points[from], self.ground.points[to]);
        if gap > MIGRATION_M * (MIGRATION_LEAST + self.c.migration) {
            return Ok(out);
        }
        if let Some(path) = self.route(pop.sp, from, to) {
            let line = Geometry::LineString {
                coordinates: smoothed(&path).into_iter().map(Position::XY).collect(),
            };
            if let Some(geometry) = self.d.k.overlay(
                &line,
                &self.d.outline,
                atlas_map::spatial::Overlay::Intersection,
            )? {
                let mean = mean_density(pop.density, &[from, to], &self.ground.km2);
                out.push(WildRange {
                    id: Id::v5(pop.sp.id, b"migration route"),
                    species: pop.sp.id,
                    kind: RangeKind::MigrationRoute,
                    geometry,
                    abundance: mean.clamp(0., 1.),
                    prey: pop.prey.to_vec(),
                });
            }
        }
        Ok(out)
    }
    /// The cheapest way over the land from region `from` to region `to` for an animal of
    /// this kind, through the regions' valleys and the passes between them: a walker
    /// pays for every climb to a pass, a wader less, a flyer only the distance. The
    /// route's points, valley, pass, valley.
    fn route(&self, sp: &Species, from: usize, to: usize) -> Option<Vec<Point>> {
        let regions = &self.natural.regions;
        let n = regions.len();
        let climb = match sp.form {
            Form::Flyer => 0.,
            Form::Wader => WADE_SLOPE,
            _ => WALK_SLOPE,
        };
        // A step from a region's valley over a pass to the next valley: its length, and
        // each climb by its grade, so a 4% climb costs a walker its length again.
        let step = |a: usize, b: usize, l: &Link| {
            let (va, vb) = (regions[a].conditions.valley, regions[b].conditions.valley);
            let (up, down) = (distance(va, l.pass), distance(l.pass, vb));
            let rise = |from_m: f64, run: f64| (l.pass_m - from_m).max(0.) / run.max(1.);
            up * (1. + climb * rise(regions[a].conditions.low_m, up))
                + down * (1. + climb * rise(regions[b].conditions.low_m, down))
        };
        let mut dist = vec![f64::INFINITY; n];
        let mut back: Vec<Option<(usize, usize)>> = vec![None; n];
        let mut heap = MultiKeyHeap::new([Direction::Ascending], Direction::Ascending);
        dist[from] = 0.;
        heap.push(from as u32, [0.]);
        while let Some((q, [t])) = heap.pop() {
            let a = q as usize;
            if a == to {
                break;
            }
            if t > dist[a] {
                continue;
            }
            for (b, l) in self.natural.neighbours(a) {
                let next = t + step(a, b, l).max(f64::MIN_POSITIVE);
                if next < dist[b] {
                    dist[b] = next;
                    let li = self
                        .natural
                        .links
                        .iter()
                        .position(|x| std::ptr::eq(x, l))
                        .expect("a link of the map");
                    back[b] = Some((a, li));
                    heap.push(b as u32, [next]);
                }
            }
        }
        if !dist[to].is_finite() {
            return None;
        }
        let mut points = vec![regions[to].conditions.valley];
        let mut at = to;
        while let Some((prev, li)) = back[at] {
            points.push(self.natural.links[li].pass);
            points.push(regions[prev].conditions.valley);
            at = prev;
        }
        points.reverse();
        Some(points)
    }
    /// The breeding colony of a foraging range: a station of its ground the colony can
    /// nest on — a coast, a cliff, wet ground — drawn in proportion to its density.
    fn colony(
        &self,
        pop: &Population<'_>,
        members: &[Vec<usize>],
        range: &WildRange,
    ) -> Result<Option<WildRange>, String> {
        let k = self.d.k;
        let draw = Chance::for_seed(self.seed, "breeding colonies").about(&range.id.to_bytes());
        let mut ground = vec![];
        for (n, cells) in members.iter().enumerate() {
            let p = k.interior_position(&self.natural.regions[n].geometry)?;
            if k.covers_points(&range.geometry, &[p])?[0] {
                ground.extend(cells.iter().copied());
            }
        }
        // Where a colony can nest: a coast, cliffs, wet ground.
        let nesting = |i: usize| {
            let place = self.ground.place(self.natural, i);
            let c = self.natural.conditions(place);
            let cliffs = c
                .catena
                .iter()
                .any(|l| l.share > 0. && l.slope > NESTING_SLOPE);
            let wet = self.sites[i]
                .as_ref()
                .is_some_and(|s| s.soil.kind.item().wet);
            c.coast_km > 0. || cliffs || wet
        };
        // A weighted draw: each place's key is a uniform draw to the power of one over its
        // weight, and the greatest key is chosen in proportion to the weights.
        let nest = ground
            .into_iter()
            .filter(|&i| nesting(i))
            .map(|i| {
                let w = f64::from(pop.density[i]).max(1e-6);
                (i, draw.unit([i as f64, 0.]).powf(1. / w))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map(|(i, _)| i);
        let Some(i) = nest else {
            return Ok(None);
        };
        // On the coast where the place meets it, else in the place.
        let place = self.ground.place(self.natural, i);
        let middle = self.ground.points[i];
        let at = match (
            &self.ground.coast,
            self.natural.conditions(place).coast_km > 0.,
        ) {
            (Some(coast), true) => crate::spatial::xy(
                k.nearest_points(
                    &Geometry::Point {
                        coordinates: Position::XY(middle),
                    },
                    coast,
                )?[1],
            ),
            _ => middle,
        };
        Ok(Some(WildRange {
            id: Id::v5(range.id, b"colony"),
            species: pop.sp.id,
            kind: RangeKind::Colony,
            geometry: Geometry::Point {
                coordinates: Position::XY(at),
            },
            abundance: f64::from(pop.density[i]).min(1.),
            prey: pop.prey.to_vec(),
        }))
    }
}
/// A kind's standing over a region's places: its mean density by their ground, where a
/// reader meets it over at least `HELD_SHARE` of that ground; none where it does not
/// hold the region.
fn standing(density: &[f32], cells: &[usize], km2: &[f64]) -> Option<f64> {
    let ground: f64 = cells.iter().map(|&i| km2[i]).sum();
    if ground <= 0. {
        return None;
    }
    let met: f64 = cells
        .iter()
        .filter(|&&i| f64::from(density[i]) >= MET_AT)
        .map(|&i| km2[i])
        .sum();
    if met < HELD_SHARE * ground {
        return None;
    }
    Some(mean_density(density, cells, km2))
}
/// The mean density of `cells` by their ground.
fn mean_density(density: &[f32], cells: &[usize], km2: &[f64]) -> f64 {
    let ground: f64 = cells.iter().map(|&i| km2[i]).sum();
    if ground <= 0. {
        return 0.;
    }
    cells
        .iter()
        .map(|&i| f64::from(density[i]) * km2[i])
        .sum::<f64>()
        / ground
}
fn distance(a: Point, b: Point) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
/// A route through its points, its corners cut three times over (Chaikin's rule: each
/// leg's first and last quarters), so it bends through its valleys and passes.
fn smoothed(points: &[Point]) -> Vec<Point> {
    let mut out = points.to_vec();
    for _ in 0..3 {
        if out.len() < 3 {
            break;
        }
        let mut next = vec![out[0]];
        for w in out.windows(2) {
            let (a, b) = (w[0], w[1]);
            next.push([0.75 * a[0] + 0.25 * b[0], 0.75 * a[1] + 0.25 * b[1]]);
            next.push([0.25 * a[0] + 0.75 * b[0], 0.25 * a[1] + 0.75 * b[1]]);
        }
        next.push(*out.last().expect("a route has points"));
        out = next;
    }
    out
}
/// Every kind holding each region, and the winner of each way of living in each region:
/// its standing and its place among the animals.
#[derive(Default)]
struct Contest {
    held: Vec<Held>,
    best: BTreeMap<(RangeKind, usize), (f64, usize)>,
}
impl Contest {
    /// The regions each kind won for each way of living; a world keeps only its herds.
    fn won(&self, world: bool) -> BTreeMap<(RangeKind, usize), Vec<usize>> {
        let mut out: BTreeMap<(RangeKind, usize), Vec<usize>> = BTreeMap::new();
        for (&(kind, n), &(_, k)) in &self.best {
            if world && kind != RangeKind::HerdRange {
                continue;
            }
            out.entry((kind, k)).or_default().push(n);
        }
        out
    }
}
/// One species over the places: its density and what it hunts.
struct Population<'a> {
    sp: &'a Species,
    density: &'a [f32],
    prey: &'a [Id],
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
