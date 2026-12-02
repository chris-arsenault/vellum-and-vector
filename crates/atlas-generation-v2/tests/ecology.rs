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
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Id};
use atlas_publication::identity::Lineage;
use std::sync::Arc;

fn run_biomes(
    d: &Domain<'_>,
    soils: &Soils,
    seed: u64,
    c: &BiomeControls,
    parent: Option<&Biomes>,
) -> Result<Biomes, String> {
    Biomes::generate(d, &Upstream::of(Biomes::ID).with(soils), seed, c, parent)
}
fn run_cover(
    d: &Domain<'_>,
    soils: &Soils,
    biomes: &Biomes,
    seed: u64,
    c: &CoverControls,
    parent: Option<&Cover>,
) -> Result<Cover, String> {
    let up = Upstream::of(Cover::ID).with(soils).with(biomes);
    Cover::generate(d, &up, seed, c, parent)
}
/// The reads of the resources owner, supplied with its three ecology products.
fn resource_reads<'a>(soils: &'a Soils, biomes: &'a Biomes, cover: &'a Cover) -> Upstream<'a> {
    Upstream::of(Resources::ID)
        .with(soils)
        .with(biomes)
        .with(cover)
}

fn ground() -> Terrain {
    let frame = Bounds(0., 0., 480., 360.);
    let id = Id::from_name("island");
    let land = rectangle(Bounds(15., 15., 465., 345.));
    let fault = Graph::drawn(id, &[[90., 240.], [390., 160.]], Corridor::Fault).unwrap();
    Terrain {
        frame,
        geography: None,
        sampling_metres: Some(1.),
        constructed: false,
        local: false,
        footprint: None,
        wavelength: 920.,
        belt_width: None,
        seed: 18,
        roughness: 0.02,
        earthworks: vec![],
        continents: Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id,
                geometry: land.clone(),
                origin: Default::default(),
                pinned: false,
            })],
        }),
        structure: Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                id: Id::from_name("sedimentary shelf"),
                pinned: false,
                parent: id,
                geometry: land,
                center: [240., 180.],
                material: Material::Sedimentary,
                bearing: 0.,
                length: 400.,
                corridors: fault,
            })],
            belts: vec![],
        }),
        forms: Arc::new(Landforms { forms: vec![] }),
        anchors: vec![],
        grades: vec![],
        parent: None,
    }
}
fn support(id: &str, kind: SupportKind, b: Bounds) -> Support {
    Support {
        id: Id::from_name(id),
        kind,
        geometry: rectangle(b),
        strength: 1.,
        width_m: 4.,
    }
}
fn air(_: [f64; 2]) -> Result<Atmosphere, String> {
    Ok(Atmosphere {
        mean_c: 17.,
        annual_mm: 1450.,
        aridity: 0.2,
    })
}
fn world() -> Lineage {
    Lineage::of_world(78)
}

#[test]
fn entirely_marine_frames_support_storms_and_fisheries_without_terrestrial_ecology() {
    let k = NativeGeos::new(0.02).unwrap();
    let mut t = ground();
    t.continents = Arc::new(Continents { land: vec![] });
    t.structure = Arc::new(Structure {
        provinces: vec![],
        belts: vec![],
    });
    let storm = support("offshore gyre", SupportKind::Pressure, t.frame);
    for supports in [&[][..], std::slice::from_ref(&storm)] {
        for detail in [Detail::World, Detail::Ground] {
            let d = Domain::new(&k, &t, detail, world(), supports, &air).unwrap();
            let soil = Soils::generate(&d, 1, &Default::default(), None).unwrap();
            let biome = run_biomes(&d, &soil, 2, &Default::default(), None).unwrap();
            let cover = run_cover(&d, &soil, &biome, 3, &Default::default(), None).unwrap();
            let c = ResourceControls {
                hazards: 1.,
                abundance: 1.,
                fish: 1.,
                ..Default::default()
            };
            let resources =
                Resources::generate(&d, &resource_reads(&soil, &biome, &cover), 4, &c, None)
                    .unwrap();
            assert!(
                soil.features().is_empty()
                    && biome.features().is_empty()
                    && cover.features().is_empty()
            );
            if supports.is_empty() {
                assert!(resources.sites.is_empty());
            } else {
                assert!(resources
                    .sites
                    .iter()
                    .any(|s| s.kind == ResourceKind::Storm && s.severity > 0.));
                assert!(resources
                    .sites
                    .iter()
                    .any(|s| s.kind == ResourceKind::Fish && s.grade > 0.));
            }
        }
    }
}

#[test]
fn river_deposits_and_salt_brines_have_different_fertility_and_supported_habitats() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = ground();
    let settings = [
        support(
            "river sediment",
            SupportKind::Alluvium,
            Bounds(45., 112., 430., 135.),
        ),
        support("brine", SupportKind::Salt, Bounds(305., 170., 415., 265.)),
        support(
            "grove",
            SupportKind::Greenwood,
            Bounds(50., 155., 115., 266.),
        ),
        support(
            "maintained grove boundary",
            SupportKind::Hallowed,
            Bounds(72., 165., 94., 220.),
        ),
    ];
    let d = Domain::new(&k, &t, Detail::World, world(), &settings, &air).unwrap();
    let soils = Soils::generate(&d, 2, &Default::default(), None).unwrap();
    let query = soils.query(&k).unwrap();
    let wet = query.at([209., 121.]).unwrap().unwrap();
    let salt = query.at([340., 216.]).unwrap().unwrap();
    assert!(wet.kind == SoilKind::Alluvial && salt.kind == SoilKind::Saline);
    assert!(wet.fertility > salt.fertility + 0.2, "{wet:?} {salt:?}");
    assert!(query.at([4., 4.]).unwrap().is_none());
    let habitats = run_biomes(&d, &soils, 3, &Default::default(), None).unwrap();
    let q = habitats.query(&k).unwrap();
    assert_eq!(
        q.at([340., 216.]).unwrap().unwrap().primary,
        Habitat::SaltPan
    );
    assert_eq!(
        q.at([80., 190.]).unwrap().unwrap().primary,
        Habitat::Deepwood
    );
    assert!(q.at([80., 190.]).unwrap().unwrap().protected);
    assert!(!q.at([60., 190.]).unwrap().unwrap().protected);
    assert_ne!(
        q.at([232., 191.]).unwrap().unwrap().primary,
        Habitat::Deepwood
    );
}
#[test]
fn canopy_abundance_changes_metric_crowns_while_roads_and_protected_objects_hold() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = ground();
    let exclusions = [support(
        "road",
        SupportKind::Exclusion,
        Bounds(226., 15., 254., 345.),
    )];
    let d = Domain::new(&k, &t, Detail::Street, world(), &exclusions, &air).unwrap();
    let soils = Soils::generate(&d, 1, &Default::default(), None).unwrap();
    let habitats = run_biomes(&d, &soils, 2, &Default::default(), None).unwrap();
    let forest = Zone {
        id: Id::from_name("oak grove"),
        geometry: rectangle(Bounds(20., 20., 458., 336.)),
        kind: CoverKind::Woodland,
    };
    let mut c = CoverControls {
        abundance: 0.11,
        zones: vec![forest],
        ..Default::default()
    };
    let sparse = run_cover(&d, &soils, &habitats, 41, &c, None).unwrap();
    c.abundance = 0.83;
    let dense = run_cover(&d, &soils, &habitats, 41, &c, None).unwrap();
    assert!(dense.objects.len() > sparse.objects.len() * 2);
    assert!(dense
        .objects
        .iter()
        .all(|o| o.point[0] + o.crown_m * 0.5 <= 226. || o.point[0] - o.crown_m * 0.5 >= 254.));
    let first = &dense.objects[0];
    assert!(first.crown_m > 1. && first.crown_m < 10.);
    let clear = CoverChange {
        cause: Id::from_name("hay common"),
        kind: CoverKind::Clearing,
        footprint: rectangle(Bounds(20., 20., 220., 335.)),
    };
    assert!(
        dense.amended(&k, &clear).is_err(),
        "authored oak grove must survive clearance"
    );
}
#[test]
fn pinned_parent_deposit_survives_refinement_and_flood_extent_follows_the_given_bank() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = ground();
    let flood = support(
        "reworked flood terrace",
        SupportKind::Floodplain,
        Bounds(25., 100., 443., 127.),
    );
    let supports = [flood.clone()];
    let d = Domain::new(&k, &t, Detail::World, world(), &supports, &air).unwrap();
    let soil = Soils::generate(&d, 1, &Default::default(), None).unwrap();
    let biome = run_biomes(&d, &soil, 2, &Default::default(), None).unwrap();
    let cover = run_cover(&d, &soil, &biome, 3, &Default::default(), None).unwrap();
    let c = ResourceControls {
        abundance: 0.,
        diversity: 1.,
        hazards: 1.,
        zones: vec![Zone {
            id: Id::from_name("quarry vein"),
            kind: ResourceKind::MineralVein,
            geometry: rectangle(Bounds(160., 160., 300., 240.)),
        }],
        ..Default::default()
    };
    let world_resources =
        Resources::generate(&d, &resource_reads(&soil, &biome, &cover), 4, &c, None).unwrap();
    let risk = world_resources.query(&k).unwrap();
    assert!(risk.at([240., 112.]).unwrap() > 0.27);
    assert_eq!(risk.at([240., 90.]).unwrap(), 0.);
    let vein = world_resources
        .sites
        .iter()
        .find(|s| s.kind == ResourceKind::MineralVein && s.pinned)
        .unwrap();
    let b = k.bounds(&vein.geometry).unwrap();
    let mid = [(b.0 + b.2) * 0.5, (b.1 + b.3) * 0.5];
    let mut child = t.clone();
    child.frame = Bounds(mid[0] - 30., mid[1] - 30., mid[0] + 30., mid[1] + 30.);
    let local = Domain::new(
        &k,
        &child,
        Detail::Ground,
        world().refined(b"quarry tract"),
        &supports,
        &air,
    )
    .unwrap();
    let ss = Soils::generate(&local, 9, &Default::default(), Some(&soil)).unwrap();
    let bs = run_biomes(&local, &ss, 10, &Default::default(), Some(&biome)).unwrap();
    let cs = run_cover(&local, &ss, &bs, 11, &Default::default(), Some(&cover)).unwrap();
    let sites = Resources::generate(
        &local,
        &resource_reads(&ss, &bs, &cs),
        12,
        &c,
        Some(&world_resources),
    )
    .unwrap();
    let found: Vec<_> = sites
        .sites
        .iter()
        .filter(|s| s.source == vein.source && s.kind == vein.kind && s.pinned)
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, vein.id);
    assert!(k.area(&found[0].geometry).unwrap() < k.area(&vein.geometry).unwrap());
}
