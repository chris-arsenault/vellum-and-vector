//! The ecology chain on constructed ground: soils, biomes, species, cover, fauna and
//! resources run in order on small maps and are checked for direction, not values.
use atlas_generation_v2::geography::{Owned, Upstream};
use atlas_generation_v2::{
    continents::{Continents, LandOrigin, Landmass},
    ecology::*,
    elevation::Terrain,
    landforms::Landforms,
    past::{Episode, EpisodeKind, WorldPast},
    spatial::Graph,
    structure::{Corridor, Crust, Province, Structure},
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use atlas_publication::identity::Lineage;
use atlas_spatial::geometry::NativeGeos;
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
    let province = |name: &str, g: &Geometry, crust, corridors| {
        Arc::new(Province {
            id: Id::from_name(name),
            pinned: false,
            parent: Id::from_name(name),
            geometry: g.clone(),
            center: [0., 0.],
            crust,
            bearing: 0.,
            length: 200_000.,
            corridors,
        })
    };
    Terrain {
        frame,
        geography: None,
        sampling_metres: Some(3_000.),
        adaptive_multiplier: None,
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
                        reaches: Vec::new(),
                    })
                })
                .to_vec(),
            ..Default::default()
        }),
        structure: Arc::new(Structure {
            provinces: vec![
                province("west rock", &west, Crust::Sedimentary, fault),
                province("east rock", &east, Crust::Shield, Graph::default()),
            ],
            belts: vec![],
        }),
        forms: Arc::new(Landforms::default()),
        anchors: vec![],
        grades: vec![],
        parent: None,
        ..Terrain::default()
    }
}
/// The islands on one rock, so under one air they hold one regime and only the strait
/// parts them.
fn twins() -> Terrain {
    let mut t = islands();
    t.structure = Arc::new(Structure {
        provinces: t
            .structure
            .provinces
            .iter()
            .map(|p| {
                Arc::new(Province {
                    crust: Crust::Sedimentary,
                    ..(**p).clone()
                })
            })
            .collect(),
        belts: vec![],
    });
    t
}
/// The west's air everywhere.
fn west_air(p: [f64; 2]) -> Result<Atmosphere, String> {
    air([p[0].min(100_000.), p[1]])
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
/// A steady west wind.
fn west_wind(_: [f64; 2]) -> Result<[f64; 2], String> {
    Ok([5., 0.])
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
    natural: NaturalRegions,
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
/// The ground soils form on: the natural regions.
fn bodies(natural: &NaturalRegions) -> Bodies<'_> {
    Bodies {
        natural: Some(natural),
    }
}
/// The natural regions of a map, refined from `parent`'s.
fn natural(d: &Domain<'_>, parent: Option<&NaturalRegions>) -> NaturalRegions {
    NaturalRegions::generate(d, &Upstream::of(NaturalRegions::ID), parent).unwrap()
}
fn chain(d: &Domain<'_>, rolls: Rolls, parent: Option<&Chain>) -> Chain {
    let natural = natural(d, parent.map(|p| &p.natural));
    let soils = Soils::generate(
        d,
        &west_wind,
        bodies(&natural),
        &Default::default(),
        parent.map(|p| &p.soils),
    )
    .unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&natural);
    let biomes = Biomes::generate(
        d,
        &up,
        rolls.biomes,
        &Default::default(),
        parent.map(|p| &p.biomes),
    )
    .unwrap();
    let up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&natural);
    let biota = Biota::generate(
        d,
        &up,
        3,
        &Default::default(),
        parent.map(|p| (&p.biota, &p.natural)),
    )
    .unwrap();
    let up = Upstream::of(Cover::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&natural);
    let cover = Cover::generate(
        d,
        &up,
        rolls.cover,
        &Default::default(),
        parent.map(|p| &p.cover),
        &west_wind,
    )
    .unwrap();
    let up = Upstream::of(Wildlife::ID)
        .with(&natural)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&cover);
    let wildlife =
        Wildlife::generate(d, &up, 5, &Default::default(), parent.map(|p| &p.wildlife)).unwrap();
    let up = Upstream::of(Resources::ID)
        .with(&natural)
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
        natural,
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
/// with its dominant species, wildlife ranges, and resources. The map is a region refined
/// from none, which draws every kind's ranges.
#[test]
fn every_island_holds_regimes_species_cover_wildlife_and_resources() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let supports = [river()];
    let d = Domain::new(
        &k,
        &t,
        Detail::Region,
        Lineage::of_world(9),
        &supports,
        &air,
    )
    .unwrap();
    let c = chain(&d, DEFAULT, None);
    let soil = c.soils.query(&k, &c.natural).unwrap();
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
    // Islands of one rock under one air hold one regime, whose kinds the strait parts.
    let t = twins();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &west_air).unwrap();
    // Which kinds a world founds, and how each disperses, is chance: over a few rolls
    // some lineage crosses and parts, and no walker ever crosses.
    let mut related = false;
    for roll in 1..6 {
        let b = biota_forested(&d, &Default::default(), roll);
        let species = &b.species;
        related |= species.iter().any(|a| {
            species
                .iter()
                .any(|b| a.lineage == b.lineage && a.id != b.id && a.arenas != b.arenas)
        });
        for s in species.iter().filter(|s| s.dispersal == Dispersal::Land) {
            assert_eq!(s.arenas.len(), 1, "a walker crossed the strait: {s:?}");
        }
    }
    assert!(related, "no lineage split across the strait");
}
/// The living things of a map, under an optional past.
fn biota_under(d: &Domain<'_>, past: Option<&WorldPast>) -> Biota {
    biota_with(d, past, &Default::default())
}
fn biota_with(d: &Domain<'_>, past: Option<&WorldPast>, c: &BiotaControls) -> Biota {
    biota_rolled(d, past, c, 3)
}
fn biota_rolled(d: &Domain<'_>, past: Option<&WorldPast>, c: &BiotaControls, roll: u64) -> Biota {
    biota_on(d, past, c, roll, &Default::default())
}
/// The living things of the islands where an author required seasonal forest on both,
/// so only the strait parts the kinds that forest calls for.
fn biota_forested(d: &Domain<'_>, c: &BiotaControls, roll: u64) -> Biota {
    let forest = BiomeControls {
        zones: vec![Zone {
            id: Id::from_name("forest"),
            geometry: rectangle(Bounds(0., 0., 600_000., 300_000.)),
            kind: Habitat::SeasonalForest,
        }],
        ..Default::default()
    };
    biota_on(d, None, c, roll, &forest)
}
fn biota_on(
    d: &Domain<'_>,
    past: Option<&WorldPast>,
    c: &BiotaControls,
    roll: u64,
    regimes: &BiomeControls,
) -> Biota {
    let regions = natural(d, None);
    let soils =
        Soils::generate(d, &west_wind, bodies(&regions), &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&regions);
    let biomes = Biomes::generate(d, &up, 2, regimes, None).unwrap();
    let mut up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&regions);
    if let Some(past) = past {
        up = up.with(past);
    }
    Biota::generate(d, &up, roll, c, None).unwrap()
}
/// A crossing parts a lineage into species of its own when it is wider than
/// 0.3 × (1.6 − endemism) of the lineage's reach. Flight reaches 600 km at the default
/// connectivity, so the 130 km strait parts flying lineages at endemism 0.9 (126 km)
/// and not at 0.1 (270 km).
#[test]
fn the_endemism_control_parts_flyers_across_the_strait_by_the_stated_rule() {
    let k = NativeGeos::new(0.02).unwrap();
    // Both islands on one rock under the west's air, so they hold the same regimes and
    // only the strait parts them.
    let t = twins();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &west_air).unwrap();
    // Every kind a community calls for is founded, the flyers among them: each island
    // is one place of one regime at a world's scale, so the rule is tested on the kinds
    // that regime calls for.
    let parted = |endemism: f64| {
        let c = BiotaControls {
            endemism,
            diversity: 1.,
            ..Default::default()
        };
        let b = biota_forested(&d, &c, 3);
        // The bestiary's creatures spread by their own rule and are left out.
        let known = |l: Id| {
            b.taxon(l)
                .is_some_and(|t| matches!(t.epithet, Epithet::Known(_)))
        };
        let flyers: Vec<&Species> = b
            .species
            .iter()
            .filter(|s| s.dispersal == Dispersal::Flight && !known(s.lineage))
            .collect();
        let both = flyers.iter().filter(|s| s.arenas.len() > 1).count();
        let apart = flyers
            .iter()
            .filter(|s| {
                flyers
                    .iter()
                    .any(|o| o.lineage == s.lineage && o.arenas != s.arenas)
            })
            .count();
        (both, apart)
    };
    let (low, high) = (parted(0.1), parted(0.9));
    assert!(low.0 > 0 && low.1 == 0, "endemism 0.1: {low:?}");
    assert!(high.1 > 0 && high.0 == 0, "endemism 0.9: {high:?}");
}
/// Land under 150,000 km² grows no lineage of its own: on the two islands every kind of
/// living thing has one lineage, arisen on one island and carried, where it could
/// cross, to the other. The bestiary's creatures are lineages of their own and are left
/// out.
#[test]
fn small_land_grows_no_lineage_of_its_own() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let c = BiotaControls {
        diversity: 0.9,
        ..Default::default()
    };
    let b = biota_rolled(&d, None, &c, 3);
    let mut lineages: std::collections::BTreeMap<String, std::collections::BTreeSet<Id>> =
        Default::default();
    let known = |l: Id| {
        b.taxon(l)
            .is_some_and(|t| matches!(t.epithet, Epithet::Known(_)))
    };
    for s in b.species.iter().filter(|s| !known(s.lineage)) {
        let kind = format!("{:?} {:?} {:?}", s.kingdom, s.role, s.form);
        lineages.entry(kind).or_default().insert(s.lineage);
    }
    for (kind, l) in &lineages {
        assert_eq!(l.len(), 1, "{kind} has {} lineages", l.len());
    }
}
/// More diversity founds more of the less central kinds a community can hold.
#[test]
fn more_diversity_founds_more_lineages() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let lineages = |diversity: f64| {
        let c = BiotaControls {
            diversity,
            ..Default::default()
        };
        (1..5)
            .map(|roll| {
                let b = biota_rolled(&d, None, &c, roll);
                b.taxa.iter().filter(|t| t.rank == Rank::Lineage).count()
            })
            .sum::<usize>()
    };
    let (few, many) = (lineages(0.1), lineages(0.9));
    assert!(
        many >= few + 12,
        "{few} lineages over four rolls at low diversity, {many} at high"
    );
}
/// A creature counted one by one has room for as many territories as its ground holds,
/// with no ceiling; ground less than half a territory holds none.
#[test]
fn rare_creatures_have_room_by_their_ground() {
    let dragons = Counted {
        territory_km2: 20_000.,
        occupancy: 0.2,
    };
    let rooms: Vec<usize> = [5_000., 10_000., 100_000., 400_000.]
        .map(|g| dragons.room(g))
        .to_vec();
    assert_eq!(rooms, [0, 1, 5, 20]);
}
/// Creatures of rare standing are shown by the lairs of the territories they hold,
/// not spread over ranges, and each lair belongs to a creature counted one by one.
#[test]
fn rare_creatures_keep_lairs_instead_of_ranges() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let all = BiotaControls {
        familiar: 1.,
        include: vec![
            Creature::Dragon,
            Creature::Gryphon,
            Creature::Unicorn,
            Creature::Treant,
            Creature::SeaSerpent,
        ],
        ..Default::default()
    };
    let regions = natural(&d, None);
    let soils =
        Soils::generate(&d, &west_wind, bodies(&regions), &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&regions);
    let biomes = Biomes::generate(&d, &up, 2, &Default::default(), None).unwrap();
    let up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&regions);
    let biota = Biota::generate(&d, &up, 3, &all, None).unwrap();
    let up = Upstream::of(Cover::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&regions);
    let cover = Cover::generate(&d, &up, 4, &Default::default(), None, &west_wind).unwrap();
    let up = Upstream::of(Wildlife::ID)
        .with(&regions)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&cover);
    // Each island has room for a treant's grove and a unicorn's territory, each held
    // with even chance; over four rolls some are held.
    let mut held = 0;
    for roll in 5..9 {
        let w = Wildlife::generate(&d, &up, roll, &Default::default(), None).unwrap();
        held += w.lairs.len();
        for l in &w.lairs {
            let sp = biota.species_of(l.species).unwrap();
            assert!(sp.counted.is_some() && l.salience > 0., "{sp:?}");
        }
        for r in &w.ranges {
            assert!(biota.species_of(r.species).unwrap().counted.is_none());
        }
        assert!(w.lairs.is_empty() || w.instances().iter().any(|i| i.class.is_some()));
    }
    assert!(held > 0, "no rare creature held a territory in four rolls");
}
/// A cold continent 900 km across, sampled every 9 km: tundra and taiga, ground white
/// dragons keep to.
fn cold_continent() -> Terrain {
    let land = rectangle(Bounds(50_000., 50_000., 950_000., 950_000.));
    let mut t = islands();
    t.frame = Bounds(0., 0., 1_000_000., 1_000_000.);
    t.sampling_metres = Some(9_000.);
    t.continents = Arc::new(Continents {
        land: vec![Arc::new(Landmass {
            id: Id::from_name("cold land"),
            geometry: land.clone(),
            origin: Default::default(),
            pinned: false,
            reaches: Vec::new(),
        })],
        ..Default::default()
    });
    t.structure = Arc::new(Structure {
        provinces: vec![Arc::new(Province {
            id: Id::from_name("cold rock"),
            pinned: false,
            parent: Id::from_name("cold rock"),
            geometry: land,
            center: [0., 0.],
            crust: Crust::Shield,
            bearing: 0.,
            length: 400_000.,
            corridors: Graph::default(),
        })],
        belts: vec![],
    });
    t
}
/// Long hard winters, short cool summers, little rain.
fn cold_air(p: [f64; 2]) -> Result<Atmosphere, String> {
    Ok(Atmosphere {
        mean_c: -5. - p[1] / 250_000.,
        seasonal_range_c: 34.,
        annual_mm: 450.,
        demand_mm: 350.,
        seasonal_contrast: 0.3,
        fog: 0.,
    })
}
/// The cold continent's living things with dragons as `biota` asks, and its wildlife
/// under each of `rolls`.
fn cold_wildlife(biota: &BiotaControls, fauna: &FaunaControls, rolls: &[u64]) -> Vec<Wildlife> {
    continent_wildlife(Detail::World, &cold_air, biota, fauna, rolls)
}
/// The continent's living things under `air` on a map of `detail`: a world map draws the
/// cast's ranges, a region map refined from none every kind's.
fn continent_wildlife(
    detail: Detail,
    air: &dyn Fn([f64; 2]) -> Result<Atmosphere, String>,
    biota: &BiotaControls,
    fauna: &FaunaControls,
    rolls: &[u64],
) -> Vec<Wildlife> {
    let k = NativeGeos::new(0.02).unwrap();
    let t = cold_continent();
    let d = Domain::new(&k, &t, detail, Lineage::of_world(9), &[], air).unwrap();
    let regions = natural(&d, None);
    let soils =
        Soils::generate(&d, &west_wind, bodies(&regions), &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&regions);
    let biomes = Biomes::generate(&d, &up, 2, &Default::default(), None).unwrap();
    let up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&regions);
    let b = Biota::generate(&d, &up, 3, biota, None).unwrap();
    let up = Upstream::of(Cover::ID)
        .with(&soils)
        .with(&biomes)
        .with(&b)
        .with(&regions);
    let cover = Cover::generate(&d, &up, 4, &Default::default(), None, &west_wind).unwrap();
    let up = Upstream::of(Wildlife::ID)
        .with(&regions)
        .with(&soils)
        .with(&biomes)
        .with(&b)
        .with(&cover);
    rolls
        .iter()
        .map(|&roll| Wildlife::generate(&d, &up, roll, fauna, None).unwrap())
        .collect()
}
fn dragons(favoured: bool) -> BiotaControls {
    BiotaControls {
        familiar: 1.,
        include: vec![Creature::Dragon],
        favoured: if favoured {
            vec![Zone {
                id: Id::from_name("dragon country"),
                geometry: rectangle(Bounds(0., 0., 1_000_000., 1_000_000.)),
                kind: Creature::Dragon,
            }]
        } else {
            vec![]
        },
        ..Default::default()
    }
}
fn lairs(w: &[Wildlife]) -> usize {
    w.iter().map(|w| w.lairs.len()).sum()
}
/// A hunter of rare standing holds as many territories as its prey feeds: where more
/// wildlife lives on the same ground, more dragons do.
#[test]
fn a_hunters_territories_are_as_many_as_its_prey_feeds() {
    let rolls = [5, 6, 7];
    let thin = FaunaControls {
        abundance: 0.,
        ..Default::default()
    };
    let rich = FaunaControls {
        abundance: 1.,
        ..Default::default()
    };
    let (few, many) = (
        lairs(&cold_wildlife(&dragons(true), &thin, &rolls)),
        lairs(&cold_wildlife(&dragons(true), &rich, &rolls)),
    );
    assert!(
        many as f64 >= few as f64 * 1.4,
        "{few} lairs on thin prey, {many} on rich"
    );
    for w in cold_wildlife(&dragons(true), &rich, &[5]) {
        for l in &w.lairs {
            assert!(!l.prey.is_empty() && l.favoured, "{l:?}");
        }
    }
}
/// An author's favour holds most of the territories a creature's ground has room for,
/// where its rarity alone holds a fifth of a legendary creature's.
#[test]
fn favour_fills_a_creatures_country_with_lairs() {
    let rolls = [5, 6, 7];
    let fauna = FaunaControls::default();
    let wild = lairs(&cold_wildlife(&dragons(false), &fauna, &rolls));
    let favoured = lairs(&cold_wildlife(&dragons(true), &fauna, &rolls));
    assert!(favoured >= 6, "{favoured} favoured lairs");
    assert!(
        favoured >= wild * 2,
        "{wild} lairs by rarity, {favoured} favoured"
    );
}
/// Wildlife density is a share of what the richest ground feeds a kind, the same on
/// every map: more abundance lets kinds stand more densely where they live, and hold
/// no fewer natural regions.
#[test]
fn the_abundance_control_widens_the_ground_wildlife_is_shown_on() {
    // How many natural regions each kind holds, and how densely, summed over the kinds.
    let held = |abundance| {
        let fauna = FaunaControls {
            abundance,
            ..Default::default()
        };
        let w = continent_wildlife(
            Detail::Region,
            &graded_air,
            &Default::default(),
            &fauna,
            &[5],
        )
        .remove(0);
        (w.held.len(), w.held.iter().map(|h| h.standing).sum::<f64>())
    };
    let (thin, rich) = (held(0.), held(1.));
    assert!(
        rich.0 >= thin.0 && rich.1 > thin.1,
        "{thin:?} holdings and standing at nought, {rich:?} at one"
    );
}
/// Warm in the south, cold in the north, winters freezing north of the middle.
fn graded_air(p: [f64; 2]) -> Result<Atmosphere, String> {
    Ok(Atmosphere {
        mean_c: 15. + (FREEZING_Y - p[1]) / 50_000.,
        seasonal_range_c: 30.,
        ..cold_air(p)?
    })
}
/// Where winters on the graded continent fall to freezing.
const FREEZING_Y: f64 = 500_000.;
/// A migrant summers on regions of hard winters and winters on the rest: its summer
/// ranges lie north of the line where the coldest month falls to −3 °C, 150 km north of
/// the freezing line, its winter ranges south of it.
#[test]
fn migrants_summer_where_winters_freeze_and_winter_where_they_do_not() {
    let k = NativeGeos::new(0.02).unwrap();
    let fauna = FaunaControls {
        abundance: 1.,
        ..Default::default()
    };
    let hard = FREEZING_Y + 150_000.;
    let w = continent_wildlife(
        Detail::Region,
        &graded_air,
        &Default::default(),
        &fauna,
        &[5],
    )
    .remove(0);
    let of = |kind| w.ranges.iter().filter(move |r| r.kind == kind);
    let (summers, winters) = (of(RangeKind::SummerRange), of(RangeKind::WinterRange));
    // A region's edge may lie within a region's breadth of the line.
    let margin = 60_000.;
    for r in summers {
        let Bounds(_, south, _, _) = k.bounds(&r.geometry).unwrap();
        assert!(south > hard - margin, "a summer range south of the line");
    }
    for r in winters {
        let Bounds(_, _, _, north) = k.bounds(&r.geometry).unwrap();
        assert!(north < hard + margin, "a winter range north of the line");
    }
}
/// Dragons keep their prey thin: the herds they take stand thinner over the regions they
/// hold, and so do the lesser hunters that live on the same herds.
#[test]
fn a_dragons_prey_and_lesser_hunters_fall_back_around_its_lairs() {
    let fauna = FaunaControls {
        abundance: 1.,
        ..Default::default()
    };
    let none = BiotaControls {
        exclude: vec![Creature::Dragon],
        ..dragons(false)
    };
    let region =
        |biota: &BiotaControls| continent_wildlife(Detail::Region, &cold_air, biota, &fauna, &[5]);
    let with = region(&dragons(true)).remove(0);
    let without = region(&none).remove(0);
    let prey: Vec<Id> = with.lairs.iter().flat_map(|l| l.prey.clone()).collect();
    assert!(!prey.is_empty(), "no dragon hunted");
    // Each kind's standing summed over the regions it holds.
    let standing = |w: &Wildlife, of: &dyn Fn(Id) -> bool| -> f64 {
        w.held
            .iter()
            .filter(|h| of(h.species))
            .map(|h| h.standing)
            .sum()
    };
    let herds = |id: Id| prey.contains(&id);
    let (herds_with, herds_without) = (standing(&with, &herds), standing(&without, &herds));
    assert!(
        herds_with < herds_without,
        "prey stand {herds_with:.2} with dragons, {herds_without:.2} without"
    );
}
/// The square kilometres of the natural regions `ids`.
fn ground(natural: &NaturalRegions, ids: &[Id]) -> f64 {
    natural
        .regions
        .iter()
        .filter(|r| ids.contains(&r.id))
        .map(|r| r.area_km2)
        .sum()
}
/// The natural regions `g` lies on: those it covers a square kilometre of or more.
fn touched(k: &dyn SpatialKernel, natural: &NaturalRegions, g: &Geometry) -> Vec<Id> {
    let shapes: Vec<Geometry> = natural.regions.iter().map(|r| r.geometry.clone()).collect();
    k.intersection_areas(g, &shapes)
        .unwrap()
        .into_iter()
        .zip(&natural.regions)
        .filter(|(a, _)| *a >= 1e6)
        .map(|(_, r)| r.id)
        .collect()
}
/// A world's herd range lies where the country's own growth is its herd's food: grazers
/// on open ground, browsers on shrubland, fungus-eaters under a fungal canopy.
fn assert_herds_mass(k: &NativeGeos, c: &Chain, r: &WildRange) {
    let sp = c.biota.species_of(r.species).unwrap();
    for id in touched(k, &c.natural, &r.geometry) {
        let n = c.natural.regions.iter().position(|g| g.id == id).unwrap();
        let kind = c.cover.places[n].unwrap().kind;
        let feeds = match sp.role {
            Role::Grazer => matches!(
                kind,
                CoverKind::Grass | CoverKind::Moss | CoverKind::Reeds | CoverKind::Shrub
            ),
            Role::Browser => kind == CoverKind::Shrub,
            Role::Fungivore => kind == CoverKind::Fungal,
            _ => false,
        };
        assert!(feeds, "a world drew {:?} herds on {kind:?}", sp.role);
    }
}
/// A world draws among ranges only its great herds and their seasons' ranges, and a herd
/// range where the herd masses.
fn assert_great_herds(k: &NativeGeos, c: &Chain, r: &WildRange) {
    assert!(
        matches!(
            r.kind,
            RangeKind::HerdRange | RangeKind::SummerRange | RangeKind::WinterRange
        ),
        "a world drew {:?}",
        r.kind
    );
    if r.kind == RangeKind::HerdRange {
        assert_herds_mass(k, c, r);
    }
}
/// Ranges and dangerous country lie on the natural regions that hold them, one kind to a
/// way of living in each; a world draws among ranges only its great herds and their
/// migrations.
#[test]
fn wildlife_lies_on_the_natural_regions_that_hold_it_one_kind_to_a_way() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = cold_continent();
    for detail in [Detail::World, Detail::Region] {
        let d = Domain::new(&k, &t, detail, Lineage::of_world(9), &[], &graded_air).unwrap();
        let c = chain(&d, DEFAULT, None);
        let mut seen: Vec<(RangeKind, Id)> = vec![];
        for r in c
            .wildlife
            .ranges
            .iter()
            .filter(|r| !matches!(r.kind, RangeKind::MigrationRoute | RangeKind::Colony))
        {
            if detail == Detail::World {
                assert_great_herds(&k, &c, r);
            }
            let way = match r.kind {
                RangeKind::SummerRange | RangeKind::WinterRange => RangeKind::HerdRange,
                k => k,
            };
            let ids = touched(&k, &c.natural, &r.geometry);
            assert!(
                ground(&c.natural, &ids) >= c.natural.least_km2,
                "a range below the map's least region"
            );
            for id in ids {
                assert!(
                    !seen.contains(&(way, id)),
                    "two kinds hold one region for {way:?}"
                );
                seen.push((way, id));
            }
        }
        for x in &c.wildlife.dangerous {
            let ids = touched(&k, &c.natural, &x.geometry);
            assert!(
                ground(&c.natural, &ids) >= c.natural.least_km2,
                "dangerous country below the map's least region"
            );
        }
    }
}
/// A refined region keeps every world range that reaches into it, with its identity, and
/// adds no other range of that way of living on the ground the world's holds.
#[test]
fn a_refined_region_keeps_the_worlds_ranges() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = cold_continent();
    let d = Domain::new(
        &k,
        &t,
        Detail::World,
        Lineage::of_world(9),
        &[],
        &graded_air,
    )
    .unwrap();
    let world = chain(&d, DEFAULT, None);
    let frame = Bounds(300_000., 300_000., 600_000., 600_000.);
    let mut child = t.clone();
    child.frame = frame;
    child.sampling_metres = Some(3_000.);
    let local = Domain::new(
        &k,
        &child,
        Detail::Region,
        Lineage::of_world(9).refined(b"middle"),
        &[],
        &graded_air,
    )
    .unwrap();
    let region = chain(&local, DEFAULT, Some(&world));
    let window = rectangle(frame);
    for r in world
        .wildlife
        .ranges
        .iter()
        .filter(|r| r.kind != RangeKind::MigrationRoute)
    {
        let reaches = k
            .overlay(
                &r.geometry,
                &window,
                atlas_map::spatial::Overlay::Intersection,
            )
            .unwrap()
            .is_some_and(|g| k.area(&g).unwrap() > 0.);
        let kept = region.wildlife.ranges.iter().any(|x| x.id == r.id);
        assert_eq!(kept, reaches, "a world range the region lost or invented");
    }
}
/// A dragon's lair is a point where crossing surely meets it; on a reroll the lairs move.
#[test]
fn a_dragons_lair_is_a_point_of_sure_danger_and_moves_on_a_reroll() {
    let with = cold_wildlife(&dragons(true), &Default::default(), &[5, 6]);
    // The continent's places, as the wildlife was made on them.
    let k = NativeGeos::new(0.02).unwrap();
    let t = cold_continent();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &cold_air).unwrap();
    let regions = natural(&d, None);
    let places = regions.places(&k).unwrap();
    for w in &with {
        assert!(!w.lairs.is_empty());
        let dragons: Vec<Id> = w.lairs.iter().map(|l| l.species).collect();
        for l in &w.lairs {
            let (how, from) = w.danger.at(&places, &regions, l.at).unwrap().unwrap();
            assert!(how > 0.99, "{how} at a lair");
            assert!(from.is_some_and(|f| dragons.contains(&f)));
        }
        for f in w.features().iter().filter(|f| f.kind == "lair") {
            assert!(
                matches!(f.geometry, Geometry::Point { .. }),
                "a lair drawn as an area"
            );
        }
    }
    let places = |w: &Wildlife| -> Vec<[f64; 2]> { w.lairs.iter().map(|l| l.at).collect() };
    assert_ne!(
        places(&with[0]),
        places(&with[1]),
        "the lairs stayed put on a reroll"
    );
}
/// An animal of the islands reshaped: its role, form, grouping, length and traits.
fn reshaped() -> impl Fn(Role, Form, Grouping, f64, &[Trait]) -> Species {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let base = biota_under(&d, None)
        .species
        .into_iter()
        .find(|s| s.kingdom == Kingdom::Animal && s.counted.is_none())
        .unwrap();
    move |role, form, grouping, size_m, traits| Species {
        role,
        form,
        grouping,
        size_m,
        traits: traits.to_vec(),
        ..base.clone()
    }
}
/// A herd of plant-eaters holds herd ground; hunters living together are a pack, and a
/// pack defends a territory rather than grazing a herd ground.
#[test]
fn a_pack_of_hunters_holds_a_territory_not_herd_ground() {
    let kind = reshaped();
    let of = |role| RangeKind::of(&kind(role, Form::Walker, Grouping::Herd, 1.4, &[]));
    assert_eq!(of(Role::Grazer), RangeKind::HerdRange);
    assert_eq!(of(Role::Fungivore), RangeKind::HerdRange);
    assert_eq!(of(Role::Predator), RangeKind::Territory);
    assert_eq!(of(Role::Scavenger), RangeKind::Territory);
}
/// A wolf-sized hunter harms people and a bear-sized one kills; anything venomous harms
/// and anything that breathes its element kills; a small hunter does neither.
#[test]
fn a_kinds_peril_follows_its_size_and_traits() {
    let kind = reshaped();
    let hunter = |size, traits: &[Trait]| {
        kind(
            Role::Predator,
            Form::Walker,
            Grouping::Solitary,
            size,
            traits,
        )
        .peril()
    };
    assert_eq!(hunter(1.4, &[]), Some(Peril::Harms));
    assert_eq!(hunter(2.6, &[]), Some(Peril::Kills));
    assert_eq!(hunter(0.4, &[]), None);
    assert_eq!(hunter(0.8, &[Trait::Venomous]), Some(Peril::Harms));
    let wyrm = kind(
        Role::Grazer,
        Form::Walker,
        Grouping::Solitary,
        1.,
        &[Trait::Breath],
    );
    assert_eq!(wyrm.peril(), Some(Peril::Kills));
}
/// A hare-sized plant-eater is game, its hide taken where it walks; a pony-sized herding
/// walker is a mount and a smaller herding one stock; scale and remedies come from traits.
#[test]
fn what_people_take_and_keep_follows_a_kinds_body_and_traits() {
    let kind = reshaped();
    let herd =
        |form, size, traits: &[Trait]| kind(Role::Grazer, form, Grouping::Herd, size, traits);
    let horse = herd(Form::Walker, 2.4, &[]);
    let sheep = herd(Form::Walker, 1.2, &[Trait::Armoured]);
    let vole = herd(Form::Walker, 0.1, &[]);
    let goose = herd(Form::Flyer, 0.8, &[Trait::Healing]);
    assert!(horse.game() && sheep.game() && goose.game() && !vole.game());
    assert_eq!(
        [horse.tame(), sheep.tame(), vole.tame()],
        [Some(Tame::Mount), Some(Tame::Stock), None]
    );
    assert_eq!(horse.yields(), [Yield::Meat, Yield::Hide]);
    assert_eq!(sheep.yields(), [Yield::Meat, Yield::Hide, Yield::Scale]);
    assert_eq!(goose.yields(), [Yield::Meat, Yield::Remedy]);
    assert!(vole.yields().is_empty());
}
/// Land far out across open water and ground a craft has made its own each hold living
/// things of their own by their area — about two each at 17,000–19,000 km² — across the
/// kingdoms and each with something to turn on; the two islands a strait apart hold none
/// as islands.
#[test]
fn distinctive_landscapes_hold_signature_species_of_their_own() {
    let k = NativeGeos::new(0.02).unwrap();
    let mut t = islands();
    t.frame = Bounds(0., 0., 1_200_000., 300_000.);
    let far = rectangle(Bounds(1_000_000., 100_000., 1_160_000., 220_000.));
    let mut land = t.continents.land.clone();
    land.push(Arc::new(Landmass {
        id: Id::from_name("far"),
        geometry: far.clone(),
        origin: Default::default(),
        pinned: false,
        reaches: Vec::new(),
    }));
    t.continents = Arc::new(Continents {
        land,
        ..Default::default()
    });
    let mut provinces = t.structure.provinces.clone();
    provinces.push(Arc::new(Province {
        id: Id::from_name("far rock"),
        parent: Id::from_name("far rock"),
        geometry: far,
        ..(*provinces[1]).clone()
    }));
    t.structure = Arc::new(Structure {
        provinces,
        belts: vec![],
    });
    let fire = Support::new(
        Id::from_name("ember ground"),
        SupportKind::Fire,
        rectangle(Bounds(70_000., 70_000., 200_000., 200_000.)),
        0.,
        1.,
    );
    let supports = [fire];
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &supports, &air).unwrap();
    let b = biota_under(&d, None);
    let of = |place: Distinct| -> Vec<&Signature> {
        b.signatures.iter().filter(|s| s.place == place).collect()
    };
    let island = of(Distinct::Island);
    assert!(island.len() >= 2, "{:?}", b.signatures);
    assert!(island.iter().all(|s| s.at[0] > 900_000.), "{island:?}");
    let crafted = of(Distinct::Crafted);
    assert!(crafted.len() >= 2, "{:?}", b.signatures);
    for s in island.iter().chain(&crafted) {
        let sp = b.species.iter().find(|sp| sp.lineage == s.lineage).unwrap();
        let hooks = [
            Trait::Giant,
            Trait::Luminous,
            Trait::Edible,
            Trait::Venomous,
            Trait::Healing,
            Trait::Toxic,
            Trait::Medicinal,
            Trait::Emberborn,
        ];
        assert!(sp.traits.iter().any(|t| hooks.contains(t)), "{sp:?}");
    }
    let kingdoms: std::collections::BTreeSet<Kingdom> = island
        .iter()
        .map(|s| b.taxon(s.lineage).unwrap().kingdom)
        .collect();
    assert!(kingdoms.len() >= 2, "{kingdoms:?}");
}
/// Creatures of the bestiary live where their ground is: red dragons by fire country,
/// under their lineage and group. Authors can keep one out, and a strange world holds
/// none of them.
#[test]
fn bestiary_creatures_live_on_their_ground_and_follow_the_familiar_control() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let fire = Support::new(
        Id::from_name("ember ground"),
        SupportKind::Fire,
        rectangle(Bounds(80_000., 80_000., 150_000., 150_000.)),
        0.,
        1.,
    );
    let supports = [fire];
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &supports, &air).unwrap();
    let known = |b: &Biota, name: &str| {
        b.taxa
            .iter()
            .find(|t| t.epithet == Epithet::Known(name.into()))
            .cloned()
    };
    let familiar = BiotaControls {
        familiar: 1.,
        include: vec![Creature::Dragon],
        ..Default::default()
    };
    let b = biota_with(&d, None, &familiar);
    let red = known(&b, "red").expect("no red dragons by the fire");
    let chain = b.chain(red.id);
    let names: Vec<String> = chain
        .iter()
        .map(|t| match &t.epithet {
            Epithet::Known(n) => n.clone(),
            e => format!("{e:?}"),
        })
        .collect();
    assert_eq!(names, ["dragon", "chromatic", "red"]);
    for sp in b
        .species
        .iter()
        .filter(|s| b.chain(s.id).iter().any(|t| t.id == red.id))
    {
        let [x, y] = sp.origin;
        assert!(
            (40_000.0..=190_000.).contains(&x) && (40_000.0..=190_000.).contains(&y),
            "{sp:?}"
        );
    }
    let kept_out = BiotaControls {
        exclude: vec![Creature::Dragon],
        ..familiar.clone()
    };
    assert!(known(&biota_with(&d, None, &kept_out), "dragon").is_none());
    let strange = BiotaControls {
        familiar: 0.,
        ..Default::default()
    };
    let b = biota_with(&d, None, &strange);
    assert!(
        !b.taxa
            .iter()
            .any(|t| matches!(t.epithet, Epithet::Known(_))),
        "a strange world held bestiary creatures"
    );
}
/// A strange world holds no dragons; favour them over the east island and they live
/// there, at home there, each kind whose ground the island offers, marked as the
/// author's favour — and still never where a kind's ground fails.
#[test]
fn an_author_can_favour_a_creature_over_an_area() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let dragons = |b: &Biota| -> Vec<Species> {
        let lineage = b
            .taxa
            .iter()
            .find(|t| t.rank == Rank::Lineage && t.epithet == Epithet::Known("dragon".into()))
            .map(|t| t.id);
        b.species
            .iter()
            .filter(|s| Some(s.lineage) == lineage)
            .cloned()
            .collect()
    };
    let strange = BiotaControls {
        familiar: 0.,
        ..Default::default()
    };
    assert!(dragons(&biota_with(&d, None, &strange)).is_empty());
    let favoured = BiotaControls {
        favoured: vec![Zone {
            id: Id::from_name("dragon country"),
            geometry: rectangle(Bounds(370_000., 20_000., 580_000., 280_000.)),
            kind: Creature::Dragon,
        }],
        ..strange
    };
    let b = biota_with(&d, None, &favoured);
    let east = b
        .arena_near(&k, &natural(&d, None), [475_000., 150_000.])
        .unwrap()
        .unwrap();
    let found = dragons(&b);
    assert!(!found.is_empty(), "no dragons in their favoured country");
    for s in &found {
        assert!(s.favoured && s.arenas.contains(&east), "{s:?}");
        assert!(s.counted.is_some(), "a dragon is counted one by one: {s:?}");
    }
    // The east island has no fire: red dragons, which need it, still do not live there.
    assert!(b
        .taxa
        .iter()
        .all(|t| t.epithet != Epithet::Known("red".into())));
}
/// Whether a walking lineage lives on both islands, and whether its population on the
/// far one is a group of its own.
fn walkers_on_both(b: &Biota) -> (bool, bool) {
    let mut on: std::collections::BTreeMap<Id, std::collections::BTreeSet<u16>> =
        Default::default();
    for s in b.species.iter().filter(|s| s.dispersal == Dispersal::Land) {
        on.entry(s.lineage)
            .or_default()
            .extend(s.arenas.iter().copied());
    }
    let both: Vec<Id> = on
        .iter()
        .filter(|(_, a)| a.len() > 1)
        .map(|(l, _)| *l)
        .collect();
    let grouped = b
        .taxa
        .iter()
        .any(|t| t.rank == Rank::Group && t.parent.is_some_and(|p| both.contains(&p)));
    (!both.is_empty(), grouped)
}
/// Animals that walk reach land across ground the low glacial sea laid bare, and across
/// a rift between blocks that were once one, where they became species of their own;
/// open water stops them.
#[test]
fn walkers_cross_only_where_the_low_sea_or_a_rift_joined_the_land() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    assert!(
        !walkers_on_both(&biota_under(&d, None)).0,
        "a walker crossed the strait"
    );
    let low = WorldPast {
        episodes: vec![Episode {
            kind: EpisodeKind::GlacialMaximum,
            age_years: 20_000.,
            summer_cooling_c: 6.,
            rain: 0.8,
            sea_level_m: -100_000.,
        }],
    };
    assert!(
        walkers_on_both(&biota_under(&d, Some(&low))).0,
        "the bared strait held no walker"
    );
    let mut rifted = islands();
    let axis = Geometry::LineString {
        coordinates: vec![
            Position::XY([315_000., 0.]),
            Position::XY([315_000., 300_000.]),
        ],
    };
    rifted.continents = Arc::new(Continents {
        land: rifted
            .continents
            .land
            .iter()
            .map(|m| {
                Arc::new(Landmass {
                    origin: LandOrigin::Rifted {
                        axis: axis.clone(),
                        half_opening: 65_000.,
                    },
                    ..(**m).clone()
                })
            })
            .collect(),
        ..Default::default()
    });
    let d = Domain::new(&k, &rifted, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    assert_eq!(walkers_on_both(&biota_under(&d, None)), (true, true));
}
/// A species living from cold to warm country takes a form for each climate; forms
/// keep to their own winters, and every living kind traces up to its lineage.
#[test]
fn a_species_across_climates_takes_a_form_for_each_and_traces_to_its_lineage() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let graded = |p: [f64; 2]| -> Result<Atmosphere, String> {
        Ok(Atmosphere {
            mean_c: 30. - p[1] / 6_500.,
            // A continental year: hard winters under warm summers, boreal forest between
            // the temperate south and the tundra.
            seasonal_range_c: 30.,
            ..air(p)?
        })
    };
    // On a regional map the islands divide at their climate lines into places a form
    // can keep to.
    let d = Domain::new(&k, &t, Detail::Region, Lineage::of_world(9), &[], &graded).unwrap();
    let b = biota_under(&d, None);
    for sp in &b.species {
        let chain = b.chain(sp.id);
        assert_eq!(chain[0].rank, Rank::Lineage, "{sp:?}");
        assert_eq!(chain[0].id, sp.lineage);
        assert_eq!(chain.last().unwrap().id, sp.id);
    }
    let formed: Vec<&Taxon> = b
        .taxa
        .iter()
        .filter(|s| s.rank == Rank::Species)
        .filter(|s| b.taxa.iter().filter(|f| f.parent == Some(s.id)).count() >= 2)
        .collect();
    assert!(!formed.is_empty(), "no species took forms");
    for s in formed {
        let mut bands: Vec<[f64; 2]> = b
            .taxa
            .iter()
            .filter(|f| f.parent == Some(s.id))
            .map(|f| b.species_of(f.id).unwrap().band.unwrap())
            .collect();
        bands.sort_by(|x, y| x[0].total_cmp(&y[0]));
        assert!(bands.windows(2).all(|w| w[0][1] <= w[1][0]), "{bands:?}");
    }
}
/// The islands' cover under `c` on a region map refined from none, which fixes every
/// scar it can draw, with the count of its places.
fn islands_cover(c: &CoverControls) -> (Cover, usize) {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::Region, Lineage::of_world(9), &[], &air).unwrap();
    let regions = natural(&d, None);
    let soils =
        Soils::generate(&d, &west_wind, bodies(&regions), &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&regions);
    let biomes = Biomes::generate(&d, &up, 2, &Default::default(), None).unwrap();
    let up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&regions);
    let biota = Biota::generate(&d, &up, 3, &Default::default(), None).unwrap();
    let up = Upstream::of(Cover::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&regions);
    let n = regions.every_place().count();
    (Cover::generate(&d, &up, 4, c, None, &west_wind).unwrap(), n)
}
/// How often fires, storms and floods come sets how young the woods are: at nought no
/// scar resets anything and every wood is old growth; more often, more scars and less
/// old growth, and stations young since their last scar.
#[test]
fn the_disturbance_control_sets_how_young_the_woods_are() {
    let under = |disturbance| {
        islands_cover(&CoverControls {
            disturbance,
            ..Default::default()
        })
    };
    // The mean maturity of the places' own wooded stands, scars aside.
    let mature = |(c, _): &(Cover, usize)| {
        let woods: Vec<f64> = c
            .stands
            .iter()
            .filter(|s| s.source.is_none() && s.value.kind == CoverKind::Woodland)
            .map(|s| s.value.maturity)
            .collect();
        woods.iter().sum::<f64>() / woods.len().max(1) as f64
    };
    let (none, some, often) = (under(0.), under(0.5), under(1.));
    assert!(none.0.scars.is_empty());
    assert!(none.0.stands.iter().all(|s| s.value.origin.is_none()));
    assert!(
        often.0.scars.len() >= some.0.scars.len() && !often.0.scars.is_empty(),
        "{} scars at one, {} at a half",
        often.0.scars.len(),
        some.0.scars.len()
    );
    assert!(
        mature(&none) >= mature(&some) && mature(&some) > mature(&often),
        "wood maturity {:.2}, {:.2}, {:.2}",
        mature(&none),
        mature(&some),
        mature(&often)
    );
    // The more often ground is reset, the more of each wooded place stands young in
    // grass and shrubs: none where nothing resets it.
    let young = |(c, _): &(Cover, usize)| {
        let woods: Vec<f64> = c
            .places
            .iter()
            .flatten()
            .filter(|v| v.kind == CoverKind::Woodland)
            .map(|v| v.young)
            .collect();
        woods.iter().sum::<f64>() / woods.len().max(1) as f64
    };
    assert!(
        young(&none) == 0. && young(&some) > 0. && young(&often) > 1.5 * young(&some),
        "young ground {:.3}, {:.3}, {:.3}",
        young(&none),
        young(&some),
        young(&often)
    );
    // Each scar is a dated stand of its own, younger than the history.
    for scar in &often.0.scars {
        assert!(scar.years < 300. && scar.area_km2 > 0.);
        assert!(often
            .0
            .stands
            .iter()
            .any(|s| s.value.origin == Some(scar.id)));
    }
}
/// A refined map keeps the great scar its parent fixed, young on the ground it covers,
/// and draws only scars smaller than its parent fixed of its own.
#[test]
fn a_region_keeps_its_parents_great_scar_and_adds_only_lesser_ones() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let mut world = chain(&d, DEFAULT, None);
    let burn = Id::from_name("the great burn");
    world.cover.scars.push(Scar {
        id: burn,
        cause: Cause::Fire,
        years: 10.,
        area_km2: 6_400.,
        geometry: rectangle(Bounds(90_000., 90_000., 170_000., 170_000.)),
    });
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
    assert!(region.cover.scars.iter().any(|s| s.id == burn));
    for s in region.cover.scars.iter().filter(|s| s.id != burn) {
        assert!(
            s.area_km2 < world.cover.scars_fixed_km2,
            "{} km²",
            s.area_km2
        );
    }
    let at = region
        .cover
        .query(&k)
        .unwrap()
        .at([130_000., 130_000.])
        .unwrap()
        .unwrap();
    assert!(at.maturity < 0.2, "{at:?}");
}
/// The same ground under another roll of biomes or cover is arranged differently;
/// the species stay those of the map.
#[test]
fn rerolling_regimes_or_cover_rearranges_the_same_ground() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let a = chain(&d, DEFAULT, None);
    // Each place draws its regime by its own roll: some roll gives some place another.
    let up = Upstream::of(Biomes::ID).with(&a.soils).with(&a.natural);
    let rearranged = (1..12u64).any(|roll| {
        Biomes::generate(&d, &up, roll, &Default::default(), None)
            .unwrap()
            .places
            != a.biomes.places
    });
    assert!(rearranged, "no roll gave any place another regime");
    // Each place draws its dominant species by its own roll: some roll gives some place
    // another.
    let up = Upstream::of(Cover::ID)
        .with(&a.soils)
        .with(&a.biomes)
        .with(&a.biota)
        .with(&a.natural);
    let held = |c: &Cover| -> Vec<[Option<Id>; 3]> {
        c.stands
            .iter()
            .map(|s| [s.value.canopy, s.value.ground, s.value.fungus])
            .collect()
    };
    let rearranged = (1..12u64).any(|roll| {
        let c = Cover::generate(&d, &up, roll, &Default::default(), None, &west_wind).unwrap();
        held(&c) != held(&a.cover)
    });
    assert!(
        rearranged,
        "no roll gave any place another dominant species"
    );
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
    assert_eq!(ids(&region)[..world.biota.species.len()], ids(&world)[..]);
    assert!(region
        .biota
        .arena_near(&k, &region.natural, [100_000., 100_000.])
        .unwrap()
        .is_some());
}
/// Ground a craft made its own, too small for the world to see, holds signature species
/// of its own on the region refined around it; the world's living things stay.
#[test]
fn a_refined_region_finds_signatures_too_small_for_the_world() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = islands();
    let fire = Support::new(
        Id::from_name("ember ground"),
        SupportKind::Fire,
        // Less than the least crafted ground the world holds signatures for (2,000 km²),
        // by more than a row of the world's 9 km stations: about 1,450 km².
        rectangle(Bounds(90_000., 90_000., 128_000., 128_000.)),
        0.,
        1.,
    );
    let supports = [fire];
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &supports, &air).unwrap();
    let world = biota_under(&d, None);
    let crafted = |b: &Biota| {
        b.signatures
            .iter()
            .filter(|s| s.place == Distinct::Crafted)
            .count()
    };
    assert_eq!(crafted(&world), 0, "the world saw the small ember ground");
    let mut child = t.clone();
    child.frame = Bounds(60_000., 60_000., 200_000., 200_000.);
    child.sampling_metres = Some(1_000.);
    let local = Domain::new(
        &k,
        &child,
        Detail::Region,
        Lineage::of_world(9).refined(b"west"),
        &supports,
        &air,
    )
    .unwrap();
    let regions = natural(&local, None);
    let soils = Soils::generate(
        &local,
        &west_wind,
        bodies(&regions),
        &Default::default(),
        None,
    )
    .unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&regions);
    let biomes = Biomes::generate(&local, &up, 2, &Default::default(), None).unwrap();
    let up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&regions);
    let world_regions = natural(&d, None);
    let region = Biota::generate(
        &local,
        &up,
        3,
        &Default::default(),
        Some((&world, &world_regions)),
    )
    .unwrap();
    assert!(crafted(&region) >= 1, "{:?}", region.signatures);
    for sp in &world.species {
        assert!(region.species_of(sp.id).is_some());
    }
}
/// A frame of open sea has no terrestrial ecology, and no process fails on it.
#[test]
fn an_open_sea_frame_holds_no_land_ecology() {
    let k = NativeGeos::new(0.02).unwrap();
    let mut t = islands();
    t.continents = Arc::new(Continents {
        land: vec![],
        ..Default::default()
    });
    t.structure = Arc::new(Structure {
        provinces: vec![],
        belts: vec![],
    });
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &air).unwrap();
    let c = chain(&d, DEFAULT, None);
    assert!(c.biomes.regions.is_empty() && c.cover.stands.is_empty());
    assert!(c
        .soils
        .query(&k, &c.natural)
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
        .with(&base.biota)
        .with(&base.natural);
    let mut c = CoverControls {
        abundance: 0.11,
        zones: vec![forest],
        ..Default::default()
    };
    let sparse = Cover::generate(&d, &up, 41, &c, None, &west_wind).unwrap();
    c.abundance = 0.83;
    let dense = Cover::generate(&d, &up, 41, &c, None, &west_wind).unwrap();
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

/// The resources `t` forms over `seeds` draws of chance, its ecology formed once.
fn resources_over(
    t: &Terrain,
    supports: &[Support],
    c: &ResourceControls,
    seeds: u64,
) -> Vec<Vec<ResourceSite>> {
    let k = NativeGeos::new(0.02).unwrap();
    let d = Domain::new(&k, t, Detail::World, Lineage::of_world(9), supports, &air).unwrap();
    let base = chain(&d, DEFAULT, None);
    let up = Upstream::of(Resources::ID)
        .with(&base.natural)
        .with(&base.soils)
        .with(&base.biomes)
        .with(&base.biota)
        .with(&base.cover)
        .with(&base.wildlife);
    (0..seeds)
        .map(|s| Resources::generate(&d, &up, s, c, None).unwrap().sites)
        .collect()
}
/// The islands with a volcanic arc along the west island, east by north.
fn arc_islands() -> Terrain {
    let mut t = islands();
    t.structure = Arc::new(Structure {
        provinces: t.structure.provinces.clone(),
        belts: vec![Arc::new(atlas_generation_v2::structure::TectonicBelt {
            id: Id::from_name("the arc"),
            system: Id::from_name("the arc"),
            kind: atlas_generation_v2::structure::BeltKind::VolcanicArc,
            axis: vec![[40_000., 140_000.], [240_000., 170_000.]],
            width: 40_000.,
        })],
    });
    t
}
fn rich() -> ResourceControls {
    ResourceControls {
        abundance: 1.,
        diversity: 1.,
        ..Default::default()
    }
}

/// An arc's districts lie along it: within its belt, stretched along its bearing; with
/// no arc there are none of the arc's.
#[test]
fn an_arcs_districts_lie_along_it_and_none_form_without_one() {
    let k = NativeGeos::new(0.02).unwrap();
    let runs = resources_over(&arc_islands(), &[], &rich(), 12);
    let of_arc = |sites: &[ResourceSite]| -> Vec<ResourceSite> {
        sites
            .iter()
            .filter(|s| s.setting == Some(atlas_materials::Setting::VolcanicArc))
            .cloned()
            .collect()
    };
    let belt = k
        .buffer(
            &Geometry::LineString {
                coordinates: vec![
                    Position::XY([40_000., 140_000.]),
                    Position::XY([240_000., 170_000.]),
                ],
            },
            40_000.,
        )
        .unwrap()
        .unwrap();
    let arcs: Vec<ResourceSite> = runs.iter().flat_map(|r| of_arc(r)).collect();
    assert!(!arcs.is_empty(), "no arc district in 12 draws");
    for s in &arcs {
        let outside = k
            .overlay(&s.geometry, &belt, atlas_map::spatial::Overlay::Difference)
            .unwrap()
            .map_or(0., |g| k.area(&g).unwrap());
        assert!(
            outside < 0.01 * k.area(&s.geometry).unwrap(),
            "a district beyond its arc"
        );
        let Bounds(w, s_, e, n) = k.bounds(&s.geometry).unwrap();
        assert!(
            (e - w) > 1.5 * (n - s_),
            "an arc district not stretched along it"
        );
    }
    let plain = resources_over(&islands(), &[], &rich(), 12);
    assert!(plain.iter().all(|r| of_arc(r).is_empty()));
}

/// The abundance control raises the number of districts a world's settings come to.
#[test]
fn abundance_raises_the_districts_a_world_holds() {
    let count = |abundance: f64| -> usize {
        let c = ResourceControls {
            abundance,
            ..Default::default()
        };
        resources_over(&arc_islands(), &[], &c, 16)
            .iter()
            .flatten()
            .filter(|s| s.kind == ResourceKind::MineralVein)
            .count()
    };
    let (few, many) = (count(0.1), count(1.));
    assert!(many > few, "{few} districts at 0.1, {many} at 1");
}

/// A volcano that stirs threatens the ground about its cone as far as its eruptions
/// reach; two whose fields meet are one field. A Veil landscape's blight reaches beyond it
/// about as far as its strength carries it.
#[test]
fn volcanic_fields_join_and_blights_reach_beyond_their_landscape() {
    let k = NativeGeos::new(0.02).unwrap();
    let volcano = |name: &str, at: [f64; 2]| -> atlas_generation_v2::landforms::Form {
        serde_json::from_value(serde_json::json!({
            "id": Id::from_name(name),
            "kind": "Volcano",
            "center": at,
            "bearing": 0.,
            "length": 20_000.,
            "width": 20_000.,
            "height": 2_000.,
            "ridges": Graph::<f64>::default(),
            "pinned": false,
        }))
        .unwrap()
    };
    let mut t = islands();
    t.forms = Arc::new(Landforms {
        forms: vec![
            Arc::new(volcano("west cone", [100_000., 150_000.])),
            Arc::new(volcano("east cone", [125_000., 150_000.])),
        ],
        ..Default::default()
    });
    let veil = Support::new(
        Id::from_name("a tear"),
        SupportKind::Veil,
        rectangle(Bounds(450_000., 100_000., 500_000., 150_000.)),
        0.,
        1.,
    );
    let sites = resources_over(&t, &[veil], &rich(), 1).remove(0);
    let fields: Vec<&ResourceSite> = sites
        .iter()
        .filter(|s| s.kind == ResourceKind::Volcanic)
        .collect();
    assert_eq!(fields.len(), 1, "two meeting fields were not one");
    let field = &fields[0].geometry;
    for x in [100_000., 125_000.] {
        assert!(
            k.covers_points(field, &[Position::XY([x, 150_000.])])
                .unwrap()[0]
        );
    }
    let Bounds(w, _, e, _) = k.bounds(field).unwrap();
    // Vents 25 km apart, a stratovolcano's flows and lahars running out 30 km from each:
    // the field spans about 25 + 60 km, whatever the size of the massif.
    assert!(
        (e - w - 85_000.).abs() < 10_000.,
        "the field spans {:.0} km",
        (e - w) / 1e3
    );
    let blight = sites
        .iter()
        .find(|s| s.kind == ResourceKind::MagicalHazard)
        .expect("no blight about the tear");
    let Bounds(w, s, e, n) = k.bounds(&blight.geometry).unwrap();
    assert!(w < 440_000. && e > 510_000. && s < 90_000. && n > 160_000.);
}
/// Placers run downstream from a heavy-mineral district along the river that drains it,
/// never above where the river leaves its heart.
#[test]
fn placers_run_downstream_of_their_district() {
    let k = NativeGeos::new(0.02).unwrap();
    // A river across the arc, flowing east in three reaches.
    let reach = |id: &str, a: [f64; 2], b: [f64; 2], next: Option<&str>| {
        let mut s = Support::new(
            Id::from_name(id),
            SupportKind::River,
            Geometry::LineString {
                coordinates: vec![Position::XY(a), Position::XY(b)],
            },
            300.,
            1.,
        );
        s.downstream = next.map(Id::from_name);
        s
    };
    let rivers = [
        reach(
            "upper",
            [60_000., 90_000.],
            [120_000., 150_000.],
            Some("middle"),
        ),
        reach(
            "middle",
            [120_000., 150_000.],
            [180_000., 170_000.],
            Some("lower"),
        ),
        reach("lower", [180_000., 170_000.], [245_000., 200_000.], None),
    ];
    assert_placers_hug(&k, &rivers);
    // A river that runs beside the arc, some 30 km south of its axis and crossing none of
    // its districts, still drains them: their water runs down to it.
    let beside = [
        reach(
            "south upper",
            [50_000., 110_000.],
            [150_000., 125_000.],
            Some("south lower"),
        ),
        reach(
            "south lower",
            [150_000., 125_000.],
            [250_000., 140_000.],
            None,
        ),
    ];
    assert_placers_hug(&k, &beside);
}
/// Districts drawn on the arc over 24 seeds wash placers down `rivers`, and every placer
/// lies along them.
fn assert_placers_hug(k: &NativeGeos, rivers: &[Support]) {
    let runs = resources_over(&arc_islands(), rivers, &rich(), 24);
    let placers: Vec<&ResourceSite> = runs
        .iter()
        .flatten()
        .filter(|s| s.kind == ResourceKind::Placer)
        .collect();
    assert!(
        !placers.is_empty(),
        "no placers below 24 draws of districts"
    );
    for p in placers {
        // Every placer hugs the river: within its bars or the map's reading of it.
        let river = Geometry::MultiLineString {
            coordinates: rivers
                .iter()
                .map(|r| match &r.geometry {
                    Geometry::LineString { coordinates } => coordinates.clone(),
                    _ => vec![],
                })
                .collect(),
        };
        let band = k.buffer(&river, 12_000.).unwrap().unwrap();
        let off = k
            .overlay(&p.geometry, &band, atlas_map::spatial::Overlay::Difference)
            .unwrap()
            .map_or(0., |g| k.area(&g).unwrap());
        assert!(
            off < 0.05 * k.area(&p.geometry).unwrap(),
            "a placer off its river"
        );
        assert!(matches!(
            p.commodity,
            Some(Commodity::PreciousMetal | Commodity::Gems)
        ));
    }
}

/// Sea serpents find marine prey and establish deep-sea lairs where sufficient deep ocean
/// exists, while unicorns live as everyday woodland/meadow populations without emitting
/// monster `lair` pins.
#[test]
fn sea_serpents_find_marine_prey_while_unicorns_never_emit_monster_lairs() {
    let k = NativeGeos::new(0.02).unwrap();
    let frame = Bounds(0., 0., 1_000_000., 600_000.);
    let isle = rectangle(Bounds(50_000., 50_000., 350_000., 550_000.));
    let mut t = islands();
    t.frame = frame;
    t.sampling_metres = Some(8_000.);
    t.continents = Arc::new(Continents {
        land: vec![Arc::new(Landmass {
            id: Id::from_name("temperate-isle"),
            geometry: isle.clone(),
            origin: Default::default(),
            pinned: false,
            reaches: Vec::new(),
        })],
        ..Default::default()
    });
    t.structure = Arc::new(Structure {
        provinces: vec![Arc::new(Province {
            id: Id::from_name("isle-rock"),
            pinned: false,
            parent: Id::from_name("isle-rock"),
            geometry: isle,
            center: [200_000., 300_000.],
            crust: Crust::Sedimentary,
            bearing: 0.,
            length: 400_000.,
            corridors: Graph::default(),
        })],
        belts: vec![],
    });
    let mild_air = |_: [f64; 2]| {
        Ok(Atmosphere {
            mean_c: 10.,
            seasonal_range_c: 14.,
            annual_mm: 950.,
            demand_mm: 700.,
            seasonal_contrast: 0.25,
            fog: 0.,
        })
    };
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &mild_air).unwrap();
    let regions = natural(&d, None);
    let soils =
        Soils::generate(&d, &west_wind, bodies(&regions), &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&regions);
    let biomes = Biomes::generate(&d, &up, 2, &Default::default(), None).unwrap();
    let biota_c = BiotaControls {
        familiar: 1.,
        include: vec![Creature::SeaSerpent, Creature::Unicorn],
        favoured: vec![Zone {
            id: Id::from_name("serpent-deep"),
            geometry: rectangle(frame),
            kind: Creature::SeaSerpent,
        }],
        ..Default::default()
    };
    let up = Upstream::of(Biota::ID)
        .with(&soils)
        .with(&biomes)
        .with(&regions);
    let biota = Biota::generate(&d, &up, 3, &biota_c, None).unwrap();

    let known_id = |name: &str| {
        biota
            .taxa
            .iter()
            .find(|tx| tx.rank == Rank::Lineage && tx.epithet == Epithet::Known(name.into()))
            .map(|tx| tx.id)
    };
    let serpent_lin = known_id("sea serpent").expect("sea serpent founded in deep ocean");
    let unicorn_lin = known_id("unicorn").expect("unicorn founded on temperate island");
    assert!(
        biota
            .species
            .iter()
            .filter(|s| s.lineage == unicorn_lin)
            .all(|s| s.counted.is_none()),
        "unicorns must live as everyday populations, not counted lair monsters"
    );

    let up = Upstream::of(Cover::ID)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&regions);
    let cover = Cover::generate(&d, &up, 4, &Default::default(), None, &west_wind).unwrap();
    let up = Upstream::of(Wildlife::ID)
        .with(&regions)
        .with(&soils)
        .with(&biomes)
        .with(&biota)
        .with(&cover);
    let wildlife = Wildlife::generate(&d, &up, 5, &Default::default(), None).unwrap();

    let serpent_lairs: Vec<_> = wildlife
        .lairs
        .iter()
        .filter(|l| l.lineage == serpent_lin)
        .collect();
    assert!(
        !serpent_lairs.is_empty() && serpent_lairs.iter().all(|l| !l.prey.is_empty()),
        "sea serpents must find marine prey and establish deep-sea lairs"
    );
    assert!(
        wildlife.lairs.iter().all(|l| l.lineage != unicorn_lin),
        "unicorns must never emit monster lair records"
    );
}
