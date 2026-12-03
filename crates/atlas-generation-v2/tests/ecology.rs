//! The ecology chain on constructed ground: soils, biomes, species, cover, fauna and
//! resources run in order on small maps and are checked for direction, not values.
use atlas_generation_v2::geography::{Owned, Upstream};
use atlas_generation_v2::{
    continents::{Continents, Landmass},
    ecology::*,
    elevation::Terrain,
    landforms::Landforms,
    spatial::Graph,
    structure::{Corridor, Material, Province, Structure},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, Bounds, Geometry, Id, Position};
use atlas_publication::identity::Lineage;
use std::sync::Arc;

/// Two islands 130 km apart across a strait: a wet one in the west, a drier one in the
/// east, sampled every 3 km.
fn islands() -> Terrain {
    let frame = Bounds(0., 0., 600_000., 300_000.);
    let west = rectangle(Bounds(30_000., 30_000., 250_000., 270_000.));
    let east = rectangle(Bounds(380_000., 30_000., 570_000., 270_000.));
    let fault = Graph::drawn(
        Id::from_name("west fault"),
        &[[60_000., 200_000.], [220_000., 120_000.]],
        Corridor::Fault,
    )
    .unwrap();
    let province = |name: &str, g: &Geometry, material, corridors| {
        Arc::new(Province {
            id: Id::from_name(name),
            pinned: false,
            parent: Id::from_name(name),
            geometry: g.clone(),
            center: [0., 0.],
            material,
            bearing: 0.,
            length: 200_000.,
            corridors,
        })
    };
    Terrain {
        frame,
        geography: None,
        sampling_metres: Some(3_000.),
        constructed: false,
        local: false,
        footprint: None,
        wavelength: 90_000.,
        belt_width: None,
        seed: 18,
        roughness: 0.3,
        earthworks: vec![],
        continents: Arc::new(Continents {
            land: [("west", &west), ("east", &east)]
                .map(|(name, g)| {
                    Arc::new(Landmass {
                        id: Id::from_name(name),
                        geometry: g.clone(),
                        origin: Default::default(),
                        pinned: false,
                    })
                })
                .to_vec(),
        }),
        structure: Arc::new(Structure {
            provinces: vec![
                province("west rock", &west, Material::Sedimentary, fault),
                province("east rock", &east, Material::Shield, Graph::default()),
            ],
            belts: vec![],
        }),
        forms: Arc::new(Landforms { forms: vec![] }),
        anchors: vec![],
        grades: vec![],
        parent: None,
    }
}
fn air(p: [f64; 2]) -> Result<Atmosphere, String> {
    let west = p[0] < 300_000.;
    Ok(Atmosphere {
        mean_c: 16. - p[1] / 60_000.,
        seasonal_range_c: 14.,
        annual_mm: if west { 1_500. } else { 650. },
        demand_mm: if west { 900. } else { 910. },
        seasonal_contrast: if west { 0.2 } else { 0.55 },
        fog: 0.,
    })
}
fn river() -> Support {
    Support::new(
        Id::from_name("west river"),
        SupportKind::River,
        Geometry::LineString {
            coordinates: vec![
                Position::XY([140_000., 260_000.]),
                Position::XY([140_000., 31_000.]),
            ],
        },
        80.,
        1.,
    )
}
/// Every ecology product of a map, made in order.
struct Chain {
    soils: Soils,
    biomes: Biomes,
    biota: Biota,
    cover: Cover,
    wildlife: Wildlife,
    resources: Resources,
}
struct Rolls {
    biomes: u64,
    cover: u64,
}
fn chain(d: &Domain<'_>, rolls: Rolls, parent: Option<&Chain>) -> Chain {
    let soils = Soils::generate(d, 1, &Default::default(), parent.map(|p| &p.soils)).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils);
    let biomes = Biomes::generate(
        d,
        &up,
        rolls.biomes,
        &Default::default(),
        parent.map(|p| &p.biomes),
    )
    .unwrap();
    let up = Upstream::of(Biota::ID).with(&soils).with(&biomes);
    let biota = Biota::generate(d, &up, 3, &Default::default(), parent.map(|p| &p.biota)).unwrap();
    let up = Upstream::of(Cover::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota);
    let cover = Cover::generate(
        d,
        &up,
        rolls.cover,
        &Default::default(),
        parent.map(|p| &p.cover),
    )
    .unwrap();
    let up = Upstream::of(Wildlife::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&cover);
    let wildlife = Wildlife::generate(d, &up, 5, &Default::default()).unwrap();
    let up = Upstream::of(Resources::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&cover)
        .with(&wildlife);
    let c = ResourceControls {
        abundance: 1.,
        hazards: 1.,
        ..Default::default()
    };
    let resources = Resources::generate(d, &up, 6, &c, parent.map(|p| &p.resources)).unwrap();
    Chain {
        soils,
        biomes,
        biota,
        cover,
        wildlife,
        resources,
    }
}
const DEFAULT: Rolls = Rolls {
    biomes: 2,
    cover: 4,
};

fn every_hunter_has_prey(w: &Wildlife) {
    assert!(!w.ranges.is_empty());
    for r in &w.ranges {
        let sp = w.species.iter().find(|s| s.id == r.species).unwrap();
        if matches!(sp.role, Role::Predator | Role::Scavenger) {
            assert!(!r.prey.is_empty(), "a hunter without prey: {sp:?}");
        }
    }
}
/// The whole chain lives on both islands: regimes, species of every kingdom, cover
/// with its dominant species, wildlife ranges, and resources.
#[test]
fn every_island_holds_regimes_species_cover_wildlife_and_resources() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let supports = [river()];
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &supports, &air).unwrap();
    let c = chain(&d, DEFAULT, None);
    let soil = c.soils.query(&k).unwrap();
    assert!(soil.at([140_000., 150_000.]).unwrap().is_some());
    assert!(
        soil.at([300_000., 150_000.]).unwrap().is_none(),
        "the strait has no soil"
    );
    assert!(!c.biomes.regions.is_empty());
    for kingdom in [Kingdom::Plant, Kingdom::Fungus, Kingdom::Animal] {
        assert!(
            c.biota.species.iter().any(|s| s.kingdom == kingdom),
            "{kingdom:?}"
        );
    }
    let stand = c
        .cover
        .query(&k)
        .unwrap()
        .at([140_000., 150_000.])
        .unwrap()
        .unwrap();
    assert!(stand.canopy.or(stand.ground).is_some(), "{stand:?}");
    every_hunter_has_prey(&c.wildlife);
    assert!(!c.resources.sites.is_empty());
}
/// Lineages carried across the strait split into related species of their own;
/// animals that walk never cross it.
#[test]
fn isolated_islands_hold_related_but_distinct_species() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let c = chain(&d, DEFAULT, None);
    let species = &c.biota.species;
    let related = species.iter().any(|a| {
        species
            .iter()
            .any(|b| a.lineage == b.lineage && a.id != b.id && a.arenas != b.arenas)
    });
    assert!(related, "no lineage split across the strait");
    for s in species.iter().filter(|s| s.dispersal == Dispersal::Land) {
        assert_eq!(s.arenas.len(), 1, "a walker crossed the strait: {s:?}");
    }
}
/// The same ground under another roll of biomes or cover is arranged differently;
/// the species stay those of the map.
#[test]
fn rerolling_regimes_or_cover_rearranges_the_same_ground() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let a = chain(&d, DEFAULT, None);
    let b = chain(
        &d,
        Rolls {
            biomes: 12,
            cover: 14,
        },
        None,
    );
    let points: Vec<[f64; 2]> = (0..40)
        .flat_map(|i| {
            (0..20).map(move |j| [40_000. + i as f64 * 13_000., 40_000. + j as f64 * 11_000.])
        })
        .collect();
    let (qa, qb) = (a.biomes.query(&k).unwrap(), b.biomes.query(&k).unwrap());
    let regimes = points
        .iter()
        .filter(|&&p| {
            let (x, y) = (qa.at(p).unwrap(), qb.at(p).unwrap());
            x.zip(y).is_some_and(|(x, y)| x.primary != y.primary)
        })
        .count();
    assert!(regimes > 10, "{regimes} regimes differ");
    let (ca, cb) = (a.cover.query(&k).unwrap(), b.cover.query(&k).unwrap());
    let canopies = points
        .iter()
        .filter(|&&p| {
            let (x, y) = (ca.at(p).unwrap(), cb.at(p).unwrap());
            x.zip(y)
                .is_some_and(|(x, y)| x.canopy != y.canopy || x.kind != y.kind)
        })
        .count();
    assert!(canopies > 10, "{canopies} stands differ");
}
/// A region refined from the world lives with the world's species and keeps its
/// authored ground.
#[test]
fn a_refined_region_keeps_its_parents_species() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let world = chain(&d, DEFAULT, None);
    let mut child = t.clone();
    child.frame = Bounds(60_000., 60_000., 200_000., 200_000.);
    child.sampling_metres = Some(1_000.);
    let local = Domain::new(
        &k,
        &child,
        Detail::Region,
        Lineage::of_world(9).refined(b"west"),
        &[],
        &air,
    )
    .unwrap();
    let region = chain(&local, DEFAULT, Some(&world));
    let ids = |c: &Chain| c.biota.species.iter().map(|s| s.id).collect::<Vec<_>>();
    assert_eq!(ids(&region), ids(&world));
    assert!(region.biota.arena_near([100_000., 100_000.]).is_some());
}
/// A frame of open sea has no terrestrial ecology, and no process fails on it.
#[test]
fn an_open_sea_frame_holds_no_land_ecology() {
    let k = NativeGeos::new(0.02).unwrap();
    let mut t = islands();
    t.continents = Arc::new(Continents { land: vec![] });
    t.structure = Arc::new(Structure {
        provinces: vec![],
        belts: vec![],
    });
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let c = chain(&d, DEFAULT, None);
    assert!(c.biomes.regions.is_empty() && c.cover.stands.is_empty());
    assert!(c
        .soils
        .query(&k)
        .unwrap()
        .at([300_000., 150_000.])
        .unwrap()
        .is_none());
}
/// On a street map, canopy abundance changes how many crowns stand, a reserved road
/// stays clear of them, and an authored grove cannot be cleared.
#[test]
fn canopy_abundance_changes_metric_crowns_while_roads_and_authored_groves_hold() {
    let k = NativeGeos::new(0.02).unwrap();
    let mut t = islands();
    t.frame = Bounds(100_000., 100_000., 100_240., 100_180.);
    t.sampling_metres = Some(1.);
    let road = Support::new(
        Id::from_name("road"),
        SupportKind::Exclusion,
        rectangle(Bounds(100_106., 100_000., 100_134., 100_180.)),
        0.,
        1.,
    );
    let supports = [road];
    // The ground and its species, without the trees of a street map; then the street.
    let ground = Domain::new(
        &k,
        &t,
        Detail::Region,
        Lineage::of_world(9),
        &supports,
        &air,
    )
    .unwrap();
    let base = chain(&ground, DEFAULT, None);
    let d = Domain::new(
        &k,
        &t,
        Detail::Street,
        Lineage::of_world(9),
        &supports,
        &air,
    )
    .unwrap();
    let forest = Zone {
        id: Id::from_name("oak grove"),
        geometry: rectangle(Bounds(100_010., 100_010., 100_230., 100_170.)),
        kind: CoverKind::Woodland,
    };
    let up = Upstream::of(Cover::ID)
        .with(&base.soils)
        .with(&base.biomes)
        .with(&base.biota);
    let mut c = CoverControls {
        abundance: 0.11,
        zones: vec![forest],
        ..Default::default()
    };
    let sparse = Cover::generate(&d, &up, 41, &c, None).unwrap();
    c.abundance = 0.83;
    let dense = Cover::generate(&d, &up, 41, &c, None).unwrap();
    assert!(
        dense.objects.len() > sparse.objects.len() * 2,
        "{} {}",
        dense.objects.len(),
        sparse.objects.len()
    );
    assert!(dense
        .objects
        .iter()
        .all(|o| o.point[0] + o.crown_m * 0.5 <= 100_106.
            || o.point[0] - o.crown_m * 0.5 >= 100_134.));
    let clear = CoverChange {
        cause: Id::from_name("hay common"),
        kind: CoverKind::Clearing,
        footprint: rectangle(Bounds(100_010., 100_010., 100_100., 100_165.)),
    };
    assert!(
        dense.amended(&k, &clear).is_err(),
        "the authored grove must survive clearance"
    );
}
