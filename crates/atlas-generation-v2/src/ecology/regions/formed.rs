//! Natural regions formed from the pieces the land's geography makes. Each piece — one
//! rock, inside or outside one landform's body, on one side of each climate line — at
//! least the map's least region seeds a region; fronts grow from every seed over the land
//! (`crate::forming`), and crossing from one piece's character to another's pays a toll:
//! a landform's edge most, a change of rock less, a climate line least. A toll larger
//! than the distance between the seeds either side holds the edge on its line; the world's
//! noise bends and roughens it there and between seeds where no line runs. So landform
//! edges and rock contacts stay where geography put them, climate lines bend, and a piece
//! too small to seed a region is taken by the regions around it, across its weakest
//! edge. Ground no seed reaches — an island too small to seed one — is a region of its
//! own: land apart however small.
//!
//! The coast is an edge exactly; on a refined map so is every parent region's edge, each
//! parent region a part the fronts never cross.
use super::*;
use crate::forming::{form, Extent, Ground, Place as Formed, Seed, Style, Swell};

/// What crossing from one character to another costs a front, in sides of the map's
/// least region: a landform's edge and a change of rock more than any two seeds stand
/// apart, so they hold; a climate line about the distance between seeds on a small
/// region's scale, so where seeds stand far from it the line bends.
const LANDFORM_TOLL: f64 = 8.;
const ROCK_TOLL: f64 = 4.;
const CLIMATE_TOLL: f64 = 1.;
/// The working mesh's spacing at least, in sides of the least region.
const MESH_SIDES: f64 = 1. / 12.;
/// How much the world's noise speeds and slows fronts, and the breadth of its broadest
/// swell in sides of the least region.
const PACE: (f64, f64) = (0.4, 4.);
/// The edge warp's pull and its broadest swell, in sides of the least region.
const WARP: (f64, f64) = (0.15, 0.6);

/// The regions the pieces form on this map. `parts` are the parent's regions cut to the
/// frame, which no region crosses; none on a world.
pub(super) fn formed(
    d: &Domain<'_>,
    pieces: &[Piece],
    parts: &[Geometry],
    least_km2: f64,
) -> Result<Vec<NaturalRegion>, String> {
    let k = d.k;
    let shapes: Vec<Geometry> = pieces.iter().map(|p| p.geometry.clone()).collect();
    let shape_bounds: Vec<Bounds> = shapes
        .iter()
        .map(|g| k.bounds(g))
        .collect::<Result<_, _>>()?;
    let Some(land) = union(k, &shapes)? else {
        return Ok(vec![]);
    };
    let index = k.index(&shapes)?;
    let piece_at = |p: Point| -> Result<Option<usize>, String> {
        Ok(index.covering(Position::XY(p))?.into_iter().min())
    };
    let mut seeds = vec![];
    let mut seeded = vec![];
    for (i, piece) in pieces.iter().enumerate() {
        if piece.km2 >= least_km2 {
            seeds.push(Seed {
                at: xy(k.interior_position(&piece.geometry)?),
                // Several pieces may be one parent region's ground, so none is its source.
                cause: None,
                km2: 0.,
                reach_m: f64::INFINITY,
            });
            seeded.push(i);
        }
    }
    let side = (least_km2 * 1e6).sqrt();
    let sample = |p: Point| Ok(piece_at(p)?.map(|i| pieces[i].character()));
    let favour = |_: &Option<Character>| 1.;
    let toll = |a: &Option<Character>, b: &Option<Character>| match (a, b) {
        (Some(a), Some(b)) => toll(a, b) * side,
        _ => 0.,
    };
    let style = Style {
        purpose: "natural regions",
        seed: id_seed(d.lineage.own("natural regions", "forming")),
        mesh_m: d.fidelity().max(MESH_SIDES * side),
        detail: Some(d.detail_map()),
        sample: &sample,
        favour: &favour,
        toll: &toll,
        drag: None,
        seeds,
        scattered: None,
        extent: Extent::Partition { least_km2 },
        pace: Swell {
            strength: PACE.0,
            scale_m: PACE.1 * side,
        },
        warp: Swell {
            strength: WARP.0 * side,
            scale_m: WARP.1 * side,
        },
    };
    let mut places = form(k, &Ground { area: &land, parts }, &style)?;
    // A parent's region keeps its identity on its largest part; every emitted region gets
    // a distinct identity even when two small pieces have seeds within one kilometre.
    places.sort_by(|a, b| b.km2.total_cmp(&a.km2).then(a.key.cmp(&b.key)));
    let mut used = std::collections::BTreeSet::new(); // hpc-exempt: the map's few region ids.
    let mut out = vec![];
    for place in places {
        let origin = style
            .seeds
            .iter()
            .position(|s| s.at == place.seed)
            .map(|s| seeded[s]);
        let Some(i) = origin.map_or_else(|| piece_at(place.seed), |i| Ok(Some(i)))? else {
            continue;
        };
        let character = pieces[i].character();
        let id = match pieces[i].kept.filter(|id| used.insert(*id)) {
            Some(id) => id,
            None => unique_region_id(d.lineage, &place, &mut used),
        };
        let share = share(k, &place, pieces, &shapes, &shape_bounds, character)?;
        out.push(NaturalRegion {
            id,
            within: pieces[i].kept,
            geometry: place.geometry,
            area_km2: place.km2,
            character,
            share,
            conditions: Conditions::default(),
        });
    }
    Ok(out)
}

fn unique_region_id(
    lineage: Lineage,
    place: &Formed,
    used: &mut std::collections::BTreeSet<Id>, // hpc-exempt: the map's few region ids.
) -> Id {
    let [x, y] = place.seed;
    let base = lineage.own("natural region", &format!("{:.0}:{:.0}", x / 1e3, y / 1e3));
    if used.insert(base) {
        return base;
    }
    for n in 0u64.. {
        let cand = lineage.own(
            "natural region",
            &format!("{:.0}:{:.0}:{:016x}:{n}", x, y, place.key),
        );
        if used.insert(cand) {
            return cand;
        }
    }
    unreachable!()
}

/// What crossing from character `a` to `b` costs, in sides of the least region.
fn toll(a: &Character, b: &Character) -> f64 {
    if a.relief != b.relief || a.landform != b.landform {
        LANDFORM_TOLL
    } else if a.crust != b.crust {
        ROCK_TOLL
    } else if a != b {
        CLIMATE_TOLL
    } else {
        0.
    }
}
/// The share of `place`'s ground whose piece has `character`.
fn share(
    k: &dyn SpatialKernel,
    place: &Formed,
    pieces: &[Piece],
    shapes: &[Geometry],
    shape_bounds: &[Bounds],
    character: Character,
) -> Result<f64, String> {
    let pb = k.bounds(&place.geometry)?;
    let matching: Vec<Geometry> = shapes
        .iter()
        .zip(pieces)
        .zip(shape_bounds)
        .filter(|((_, p), b)| {
            p.character() == character && pb.2 >= b.0 && b.2 >= pb.0 && pb.3 >= b.1 && b.3 >= pb.1
        })
        .map(|((g, _), _)| g.clone())
        .collect();
    if matching.is_empty() {
        return Ok(0.);
    }
    let same: f64 = k
        .intersection_areas(&place.geometry, &matching)?
        .iter()
        .sum();
    Ok((same / 1e6 / place.km2.max(f64::MIN_POSITIVE)).min(1.))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A climate line through a parent's region leaves both sides that region's ground.
    #[test]
    fn a_region_split_by_a_climate_line_stays_its_parents_ground_on_both_sides() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let parent = Id::v5(Id::NIL, b"a parent's region");
        let character = Character {
            relief: crate::ecology::regions::Relief::Plain,
            landform: None,
            crust: None,
            warmth: crate::ecology::regions::Warmth::Temperate,
            wetness: crate::ecology::regions::Wetness::Arid,
        };
        let whole = Piece {
            geometry: atlas_map::regions::rectangle(Bounds(0., 0., 30_000., 10_000.)),
            km2: 300.,
            made_of: vec![(character, 300.)],
            kept: Some(parent),
        };
        let line = atlas_map::regions::rectangle(Bounds(20_000., -1., 40_000., 10_001.));
        let sides = super::super::split(&k, whole, Some(&line), None).unwrap();
        assert_eq!(sides.len(), 2);
        assert!(sides.iter().all(|side| side.kept == Some(parent)));
    }
    #[test]
    fn nearby_region_seeds_within_one_kilometre_get_distinct_ids() {
        let lineage = Lineage::of_world(42);
        let mut used = std::collections::BTreeSet::new();
        let make = |x: f64, y: f64, key: u64| Formed {
            geometry: Geometry::Point {
                coordinates: Position::XY([x, y]),
            },
            km2: 1.,
            seed: [x, y],
            cause: None,
            key,
            neighbours: vec![],
        };
        let a = unique_region_id(lineage, &make(4_100_100., 1_750_200., 1), &mut used);
        let b = unique_region_id(lineage, &make(4_100_400., 1_750_450., 2), &mut used);
        assert_ne!(a, b);
    }
}
