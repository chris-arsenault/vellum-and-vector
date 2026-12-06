//! Where a land's own heights part its living things. A mountain region above the
//! treeline — cold, steep and thin-soiled — is crossed by what flies or drifts on the wind
//! and not by what walks or is carried; the treeline's own contour cuts those regions
//! from the ranges' lower slopes, so the barrier stands as high as the climate sets the
//! treeline, higher in the tropics than toward the poles. Land divides along those
//! heights into lowland parts joined by range crossings; a lineage of walkers, or of
//! plants their seeds ride or water carries, lives on both sides of a range only as
//! species long apart. The heights are arenas of their own, where alpine life lives.
use super::*;

/// Square kilometres of lowland amid the heights that holds life of its own; a smaller
/// basin is part of the heights around it. A world fact, the same on any map.
const PART_KM2: f64 = 20_000.;

/// What separates two arenas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ecology) enum Crossing {
    /// Open water that stayed sea when the sea stood lowest.
    Sea,
    /// Blocks that were one before a rift opened between them.
    Rift,
    /// The heights between two parts of one land.
    Range,
}
impl Crossing {
    /// Whether a lineage spreading by `dispersal`, carried `reach` metres, crosses this
    /// crossing `metres` across, and if so whether the populations either side are long
    /// apart: past `isolating` metres, always across a rift, and across a range for all
    /// but what flies or drifts.
    pub(super) fn passage(
        self,
        metres: f64,
        dispersal: Dispersal,
        reach: f64,
        isolating: f64,
    ) -> Option<bool> {
        match self {
            Self::Rift => Some(true),
            Self::Sea => (metres <= reach).then_some(metres > isolating),
            Self::Range => Some(!dispersal.over_ranges() || metres > isolating),
        }
    }
}
/// The parts of a map's ground: each connected body of sea, each lowland part and each
/// body of heights, with its places; and the heights between two lowland parts, as the
/// two parts and the metres across.
pub(super) struct Parts {
    pub groups: Vec<(ArenaKind, Vec<usize>)>,
    pub ranges: Vec<(usize, usize, f64)>,
}
/// Whether a region is a barrier: a mountain region above the treeline.
fn barrier(r: &NaturalRegion) -> bool {
    r.character.relief == Relief::Mountain && r.character.warmth == Warmth::Polar
}
/// Regions joined across the links between two of one kind: lowland to lowland, heights
/// to heights.
fn joined(natural: &NaturalRegions, high: &[bool]) -> Joins {
    let mut joins = Joins::new(natural.regions.len());
    for l in &natural.links {
        let (a, b) = (l.a as usize, l.b as usize);
        if high[a] == high[b] {
            joins.join(a, b);
        }
    }
    joins
}
/// Which regions are heights: the barrier regions, and each lowland too small to hold
/// life of its own that heights close in.
fn heights(natural: &NaturalRegions) -> Vec<bool> {
    let mut high: Vec<bool> = natural.regions.iter().map(barrier).collect();
    let mut joins = joined(natural, &high);
    let groups = joins.groups(|r| !high[r]);
    for lowland in groups {
        let area: f64 = lowland.iter().map(|&r| natural.regions[r].area_km2).sum();
        if area >= PART_KM2 {
            continue;
        }
        let shores: Vec<usize> = lowland
            .iter()
            .flat_map(|&r| natural.neighbours(r).map(|(o, _)| o))
            .filter(|o| !lowland.contains(o))
            .collect();
        if !shores.is_empty() && shores.iter().all(|&o| high[o]) {
            for &r in &lowland {
                high[r] = true;
            }
        }
    }
    high
}
/// The sea's bodies that meet, each a sea.
fn seas(pool: &Pool<'_>) -> Vec<Vec<usize>> {
    let natural = pool.natural;
    let n = natural.regions.len();
    let sea: Vec<usize> = (0..natural.bodies.len())
        .filter(|&b| natural.bodies[b].kind.sea())
        .collect();
    let bounds: Vec<Option<Bounds>> = sea
        .iter()
        .map(|&b| pool.d.k.bounds(&natural.bodies[b].geometry).ok())
        .collect();
    let mut joins = Joins::new(sea.len());
    for (i, &a) in sea.iter().enumerate() {
        for (j, &b) in sea.iter().enumerate().skip(i + 1) {
            if let (Some(ba), Some(bb)) = (bounds[i], bounds[j]) {
                if ba.2 + 1. < bb.0 || bb.2 + 1. < ba.0 || ba.3 + 1. < bb.1 || bb.3 + 1. < ba.1 {
                    continue;
                }
            }
            let (ga, gb) = (&natural.bodies[a].geometry, &natural.bodies[b].geometry);
            if pool.d.k.distance(ga, gb).is_ok_and(|d| d <= 1.) {
                joins.join(i, j);
            }
        }
    }
    joins
        .groups(|_| true)
        .into_iter()
        .map(|g| g.into_iter().map(|i| n + sea[i]).collect())
        .collect()
}
/// The map's places parted into sea, lowland and the heights between them.
pub(super) fn parts(pool: &Pool<'_>) -> Result<Parts, String> {
    let natural = pool.natural;
    let n = natural.regions.len();
    let high = heights(natural);
    let mut groups: Vec<(ArenaKind, Vec<usize>)> = joined(natural, &high)
        .groups(|_| true)
        .into_iter()
        .map(|g| (ArenaKind::Land, g))
        .collect();
    let mut part_of = vec![usize::MAX; n];
    for (g, (_, regions)) in groups.iter().enumerate() {
        for &r in regions {
            part_of[r] = g;
        }
    }
    // Bodies on land live in the part of the region holding them.
    for (b, body) in natural.bodies.iter().enumerate() {
        if let (Some(r), false) = (body.region, body.kind.sea()) {
            groups[part_of[r as usize]].1.push(n + b);
        }
    }
    groups.extend(seas(pool).into_iter().map(|s| (ArenaKind::Sea, s)));
    let ranges = ranges(pool, &groups, &part_of, &high)?;
    Ok(Parts { groups, ranges })
}
/// Two lowland parts meet across the heights where both touch one body of heights: the
/// narrowest crossing between them.
fn ranges(
    pool: &Pool<'_>,
    groups: &[(ArenaKind, Vec<usize>)],
    part_of: &[usize],
    high: &[bool],
) -> Result<Vec<(usize, usize, f64)>, String> {
    let natural = pool.natural;
    let k = pool.d.k;
    let n = natural.regions.len();
    let land =
        |g: usize, heights: bool| groups[g].0 == ArenaKind::Land && high[groups[g].1[0]] == heights;
    let touches = |g: usize, h: usize| {
        groups[g]
            .1
            .iter()
            .filter(|&&p| p < n)
            .any(|&r| natural.neighbours(r).any(|(o, _)| part_of[o] == h))
    };
    let mut shapes: BTreeMap<usize, Option<Geometry>> = BTreeMap::new();
    let mut out = vec![];
    for h in (0..groups.len()).filter(|&g| land(g, true)) {
        let sides: Vec<usize> = (0..groups.len())
            .filter(|&g| land(g, false) && touches(g, h))
            .collect();
        for (i, &a) in sides.iter().enumerate() {
            for &b in &sides[i + 1..] {
                if out.iter().any(|&(x, y, _)| (x, y) == (a, b)) {
                    continue;
                }
                for g in [a, b] {
                    if let std::collections::btree_map::Entry::Vacant(e) = shapes.entry(g) {
                        let regions: Vec<Geometry> = groups[g]
                            .1
                            .iter()
                            .filter(|&&p| p < n)
                            .map(|&r| natural.regions[r].geometry.clone())
                            .collect();
                        e.insert(union(k, &regions)?);
                    }
                }
                if let (Some(Some(x)), Some(Some(y))) = (shapes.get(&a), shapes.get(&b)) {
                    out.push((a, b, k.distance(x, y)?));
                }
            }
        }
    }
    Ok(out)
}
