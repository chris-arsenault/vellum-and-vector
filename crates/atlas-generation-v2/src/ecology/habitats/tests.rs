use super::*;
use atlas_map::regions::rectangle;

/// A site under air with this rain, demand `drying` times it, and dry season.
fn site(mean_c: f64, range_c: f64, annual_mm: f64, drying: f64, dry_season: f64) -> Site {
    Site {
        air: Atmosphere {
            mean_c,
            seasonal_range_c: range_c,
            annual_mm,
            demand_mm: annual_mm * drying,
            seasonal_contrast: dry_season,
            ..Default::default()
        },
        soil: Soil {
            kind: SoilKind::Residual,
            position: SlopePosition::Slope,
            water: WaterSource::None,
            fertility: 0.6,
            depth_m: 1.2,
            drainage: 0.6,
            salinity: 0.,
            texture: 0.45,
            retention: 0.5,
            flooding: 0.,
            organic: 0.3,
            decomposition: 0.5,
            anaerobic: 0.,
            leached: 0.,
        },
        height: 300.,
        slope: 0.03,
        relief: 40.,
        coast_m: 200_000.,
    }
}
fn weight(options: &[(Habitat, f64)], h: Habitat) -> f64 {
    options.iter().find(|o| o.0 == h).map_or(0., |o| o.1)
}

/// With the same rain and warmth, a long dry season tips the balance from closed
/// forest toward open woodland; both remain possible.
#[test]
fn a_dry_season_favours_open_woodland_over_closed_forest_at_the_same_rain() {
    let c = BiomeControls::default();
    let even = viable(&site(22., 8., 1_100., 0.8, 0.1), &c);
    let seasonal = viable(&site(22., 8., 1_100., 0.8, 0.7), &c);
    let ratio =
        |o: &[(Habitat, f64)]| weight(o, Habitat::Woodland) / weight(o, Habitat::SeasonalForest);
    assert!(weight(&seasonal, Habitat::SeasonalForest) > 0.);
    assert!(
        ratio(&seasonal) > ratio(&even) * 1.5,
        "{even:?} {seasonal:?}"
    );
}
/// Each limit holds on its own: hard winters keep out rain forest however wet,
/// short cool summers keep out trees, salt keeps out forest, and waterlogged
/// ground admits only wetland regimes.
#[test]
fn each_limit_excludes_the_regimes_it_forbids_without_compensation() {
    let c = BiomeControls::default();
    let frozen = viable(&site(2., 40., 2_400., 0.3, 0.1), &c);
    assert_eq!(weight(&frozen, Habitat::RainForest), 0.);
    assert!(weight(&frozen, Habitat::NeedleleafForest) > 0.);
    let cool = viable(&site(-6., 20., 800., 0.6, 0.1), &c);
    assert!(cool.iter().all(|(h, _)| !h.wooded()), "{cool:?}");
    let mut salty = site(18., 10., 300., 2.5, 0.4);
    salty.soil.salinity = 0.8;
    let salt = viable(&salty, &c);
    assert!(weight(&salt, Habitat::SaltPan) > 0. && salt.iter().all(|(h, _)| !h.wooded()));
    let mut wet = site(14., 12., 1_200., 0.6, 0.2);
    wet.soil.anaerobic = 0.9;
    wet.soil.kind = SoilKind::Fen;
    wet.soil.water = WaterSource::Ground;
    let fen = viable(&wet, &c);
    assert!(fen.iter().all(|(h, _)| h.wet()), "{fen:?}");
    assert!(weight(&fen, Habitat::Fen) > 0.);
}
/// Organic, moist, decaying ground admits a fungal canopy, more readily as the
/// fungi control rises.
#[test]
fn rich_decaying_ground_admits_fungal_canopy_as_the_fungi_lean() {
    let mut rich = site(14., 10., 1_600., 0.5, 0.1);
    rich.soil.organic = 0.6;
    rich.soil.decomposition = 0.6;
    let low = BiomeControls {
        fungi: 0.1,
        ..Default::default()
    };
    let high = BiomeControls {
        fungi: 0.9,
        ..Default::default()
    };
    let (a, b) = (viable(&rich, &low), viable(&rich, &high));
    assert!(weight(&b, Habitat::FungalForest) > weight(&a, Habitat::FungalForest) * 3.);
    let poor = viable(&site(14., 10., 400., 1.5, 0.1), &high);
    assert_eq!(weight(&poor, Habitat::FungalForest), 0.);
}
/// The forest, grassland and desert controls each strengthen their own regimes against
/// the others on ground that admits them all.
#[test]
fn forest_grassland_and_desert_controls_each_widen_their_regimes() {
    let temperate = site(14., 14., 900., 0.9, 0.4);
    // Water about 0.3 of demand: desert and scrub both admitted.
    let dry = site(20., 14., 150., 3.5, 0.4);
    let with = |c: &BiomeControls, s: &Site, h: Habitat| weight(&viable(s, c), h);
    let low = BiomeControls {
        forest: 0.2,
        grassland: 0.2,
        desert: 0.2,
        ..Default::default()
    };
    let high = |f: f64, g: f64, d: f64| BiomeControls {
        forest: f,
        grassland: g,
        desert: d,
        ..Default::default()
    };
    let forest = |c: &BiomeControls| {
        with(c, &temperate, Habitat::SeasonalForest) / with(c, &temperate, Habitat::Grassland)
    };
    assert!(forest(&high(0.9, 0.2, 0.2)) > forest(&low) * 1.5);
    let grass = |c: &BiomeControls| {
        with(c, &temperate, Habitat::Grassland) / with(c, &temperate, Habitat::SeasonalForest)
    };
    assert!(grass(&high(0.2, 0.9, 0.2)) > grass(&low) * 1.5);
    let desert = |c: &BiomeControls| with(c, &dry, Habitat::Desert) / with(c, &dry, Habitat::Scrub);
    assert!(desert(&high(0.2, 0.2, 0.9)) > desert(&low) * 1.5);
}
/// A region records why its regime holds: the first limit that keeps trees out of open
/// ground, trees where they grow, open ground holding against trees where they could
/// grow, and an author's favour.
#[test]
fn each_regime_records_why_it_holds_its_ground() {
    let cause = |h: Habitat, s: &Site| h.cause(s, false);
    let tundra = site(-4., 24., 500., 0.6, 0.2);
    assert_eq!(cause(Habitat::Tundra, &tundra), RegimeCause::TooCold);
    let dry = site(20., 14., 260., 2.4, 0.4);
    assert_eq!(cause(Habitat::Desert, &dry), RegimeCause::TooDry);
    let mut thin = site(14., 14., 900., 0.9, 0.2);
    thin.soil.depth_m = 0.25;
    assert_eq!(cause(Habitat::Grassland, &thin), RegimeCause::ThinSoil);
    let temperate = site(14., 14., 900., 0.9, 0.4);
    assert_eq!(cause(Habitat::Grassland, &temperate), RegimeCause::Held);
    assert_eq!(
        cause(Habitat::SeasonalForest, &temperate),
        RegimeCause::Trees
    );
    assert_eq!(cause(Habitat::Fen, &temperate), RegimeCause::Waterlogged);
    assert_eq!(cause(Habitat::EmberGrove, &temperate), RegimeCause::Craft);
    assert_eq!(
        Habitat::FungalForest.cause(&temperate, true),
        RegimeCause::Favoured
    );
}
/// `n` places each admitting `options`, drawn at diversity one half as `generate` draws
/// them, keyed by each place's identity; the share that take grassland.
fn share_of_grassland(n: usize, options: &[(Habitat, f64)]) -> f64 {
    let draw = Chance::for_seed(7, "biome regimes");
    let power = POWER[0] + POWER[1] * 0.5;
    (0..n as u32)
        .filter(|&r| {
            let id = natural_region(r).id;
            drawn(options, power, draw.about(&id.to_bytes()).unit([0., 0.]))
                == Some(Habitat::Grassland)
        })
        .count() as f64
        / n as f64
}
fn natural_region(r: u32) -> NaturalRegion {
    NaturalRegion {
        id: Id::v5(Id::NIL, &r.to_be_bytes()),
        within: None,
        geometry: rectangle(atlas_map::Bounds(0., 0., 1., 1.)),
        area_km2: 1.,
        character: Character {
            relief: Relief::Plain,
            landform: None,
            crust: None,
            warmth: Warmth::Temperate,
            wetness: Wetness::Humid,
        },
        share: 1.,
        conditions: Default::default(),
    }
}
/// A regime at r of a rival's weight wins about r³ / (1 + r³) of the places they share
/// at diversity one half; an author's favour, doubling its weight, about eight ninths.
#[test]
fn a_weaker_regime_wins_about_the_cube_of_its_weight_ratio_of_places() {
    for r in [0.8_f64, 0.6, 2.] {
        let got = share_of_grassland(3_000, &[(Habitat::Woodland, 1.), (Habitat::Grassland, r)]);
        let law = r.powi(3) / (1. + r.powi(3));
        assert!(
            (got - law).abs() < 0.04,
            "ratio {r}: share {got}, law {law}"
        );
    }
}
/// A map draws the regimes something makes — beyond the arid limit or the treeline, on
/// standing water, by a craft or fungi — and leaves the woodland, grassland and scrub a
/// moderate climate admits undrawn.
#[test]
fn only_regimes_something_makes_are_figures() {
    for h in [
        Habitat::Desert,
        Habitat::Tundra,
        Habitat::Alpine,
        Habitat::Marsh,
        Habitat::Bog,
        Habitat::EmberGrove,
        Habitat::FungalForest,
    ] {
        assert!(h.figure(), "{h:?}");
    }
    for h in [
        Habitat::Woodland,
        Habitat::Grassland,
        Habitat::Scrub,
        Habitat::SeasonalForest,
        Habitat::RainForest,
        Habitat::NeedleleafForest,
    ] {
        assert!(!h.figure(), "{h:?}");
    }
}
/// A craft that remade most of a region's ground takes the whole region, whatever chance
/// would draw there; one that remade less leaves the region to chance.
#[test]
fn a_craft_holding_most_of_a_region_takes_all_of_it() {
    // Fire's landscape covers six tenths of the first region and three of the second.
    let mut natural = NaturalRegions {
        regions: (0..2).map(natural_region).collect(),
        least_km2: 1.,
        links: vec![],
        bodies: vec![],
    };
    natural.regions[0].conditions.crafts = vec![(SupportKind::Fire, 0.6)];
    natural.regions[1].conditions.crafts = vec![(SupportKind::Fire, 0.3)];
    assert_eq!(craft(&natural, Place::Region(0)), Some(SupportKind::Fire));
    assert_eq!(craft(&natural, Place::Region(1)), None);
    let warm = site(14., 16., 900., 0.8, 0.2);
    assert_eq!(crafted(SupportKind::Fire, &warm), Some(Habitat::EmberGrove));
}
/// A place admitting a single regime always takes it.
#[test]
fn a_place_admitting_one_regime_takes_it() {
    assert_eq!(share_of_grassland(200, &[(Habitat::Grassland, 0.3)]), 1.);
}
/// After a great cold, sheltered floors hold the cold regimes more strongly, the more
/// so the stronger the refugia; open slopes do not.
#[test]
fn refugia_hold_past_regimes_on_sheltered_ground_only() {
    let past = |refugia: f64| Past {
        cold: refugia,
        wet: 0.,
    };
    let mut floor = site(4., 24., 700., 0.6, 0.2);
    floor.soil.position = SlopePosition::Floor;
    let slope = site(4., 24., 700., 0.6, 0.2);
    let h = Habitat::NeedleleafForest;
    assert!(past(0.8).holds(h, &floor) > past(0.2).holds(h, &floor));
    assert_eq!(past(0.8).holds(h, &slope), 1.);
}

/// When a child map's refined relief raises part of a warm parent forest region above
/// the treeline, the uplifted place switches to alpine/tundra while warm lowland retains
/// soft continuity toward the parent forest, and published features emit bounded kinds.
#[test]
fn child_map_biomes_adapt_when_refined_terrain_rises_above_treeline() {
    use crate::materials::Crust;
    use crate::{
        continents::{Continents, LandOrigin, Landmass},
        elevation::Terrain,
        landforms::Landforms,
        spatial::Graph,
        structure::{Province, Structure},
    };
    use atlas_spatial::geometry::NativeGeos;
    use std::sync::Arc;

    let k = NativeGeos::new(0.01).unwrap();
    let frame = atlas_map::Bounds(0., 0., 20_000., 10_000.);
    let cover = rectangle(frame);
    let terrain = Terrain {
        earthworks: vec![],
        belt_width: None,
        wavelength: 10_000.,
        sampling_metres: Some(250.),
        adaptive_multiplier: Some(1),
        geography: None,
        constructed: true,
        local: false,
        frame,
        footprint: None,
        seed: 23,
        roughness: 0.05,
        continents: Arc::new(Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("test-land"),
                origin: LandOrigin::Continental,
                geometry: cover.clone(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        }),
        structure: Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                pinned: false,
                id: Id::from_name("test-prov"),
                parent: Id::NIL,
                geometry: cover.clone(),
                center: [10_000., 5_000.],
                crust: Crust::Shield,
                bearing: 0.,
                length: 20_000.,
                corridors: Graph::default(),
            })],
            belts: vec![],
        }),
        forms: Arc::new(Landforms::default()),
        anchors: vec![],
        grades: vec![],
        ..Terrain::default()
    };
    let climate = |_: Point| Ok(site(14., 14., 1_000., 0.8, 0.2).air);
    let d = Domain::new(
        &k,
        &terrain,
        Detail::Region,
        Lineage::of_world(23),
        &[],
        &climate,
    )
    .unwrap();

    let parent_id = Id::from_name("parent-forest-region");
    let old_lake = Id::from_name("an old lake");
    let mut lowland_reg = natural_region(0);
    lowland_reg.id = parent_id;
    lowland_reg.within = Some(parent_id);
    lowland_reg.geometry = rectangle(atlas_map::Bounds(0., 0., 10_000., 10_000.));
    let mut ridge_reg = natural_region(1);
    ridge_reg.within = Some(parent_id);
    ridge_reg.geometry = rectangle(atlas_map::Bounds(10_000., 0., 20_000., 10_000.));
    let natural = NaturalRegions {
        regions: vec![lowland_reg, ridge_reg],
        least_km2: 10.,
        links: vec![],
        bodies: vec![Body {
            id: Id::from_name("this map's lake bed"),
            kind: BodyKind::LakeBed,
            cause: old_lake,
            geometry: rectangle(atlas_map::Bounds(2_000., 2_000., 6_000., 6_000.)),
            area_km2: 16.,
            region: Some(0),
            conditions: Default::default(),
        }],
    };
    let parents = |name: &str, source, habitat| Patch {
        id: Id::from_name(name),
        source,
        geometry: cover.clone(),
        value: Regime {
            habitat,
            cause: RegimeCause::Trees,
            summer_c: 21.,
            winter_c: 7.,
            rain_mm: 1_000.,
            water: 1.2,
            dry_season: 0.2,
            shown: false,
        },
        scale_m: 1_000.,
        seed: 1,
        pinned: false,
    };
    let parent_biomes = Biomes {
        held: vec![
            (parent_id, Habitat::SeasonalForest),
            (old_lake, Habitat::Grassland),
        ],
        regions: vec![parents("parent-patch", None, Habitat::SeasonalForest)],
        ..Default::default()
    };
    let c = BiomeControls::default();
    let weighing = Weighing {
        d: &d,
        natural: &natural,
        past: Past { cold: 0., wet: 0. },
        parent: Some(&parent_biomes),
        favoured: &[],
        c: &c,
    };
    let lowland_site = site(14., 14., 1_000., 0.8, 0.2);
    let mut alpine_site = site(-3., 14., 1_100., 0.5, 0.2);
    alpine_site.height = 2_600.;
    alpine_site.relief = 900.;
    alpine_site.slope = 0.28;

    let lowland_opts = weighing.options(Place::Region(0), &lowland_site).unwrap();
    let alpine_opts = weighing.options(Place::Region(1), &alpine_site).unwrap();
    assert!(weight(&lowland_opts, Habitat::SeasonalForest) > 0.);
    assert_eq!(
        weight(&alpine_opts, Habitat::SeasonalForest),
        0.,
        "uplifted ridge above treeline must shed the parent's warm forest: {alpine_opts:?}"
    );
    assert!(
        alpine_opts
            .iter()
            .all(|(h, _)| matches!(h, Habitat::Alpine | Habitat::Tundra)),
        "uplifted ridge must admit cold alpine/tundra regimes: {alpine_opts:?}"
    );

    // The parent's regime stays on its ground where the ground admits it, and on the same body.
    let forest = weighing.kept(Place::Region(0), &lowland_opts);
    assert_eq!(forest, Some(Habitat::SeasonalForest));
    assert_eq!(weighing.kept(Place::Region(1), &alpine_opts), None);
    let lake_bed = weighing.kept(Place::Body(0), &lowland_opts);
    assert_eq!(lake_bed, Some(Habitat::Grassland));

    // The forest left below the treeline is still the parent's forest; the ridge is new ground.
    let held = [forest, Some(Habitat::Alpine), lake_bed];
    let bed_site = site(14., 14., 1_000., 0.8, 0.2);
    let sites = [Some(lowland_site), Some(alpine_site), Some(bed_site)];
    let (joined, _) = regions::Joining {
        d: &d,
        natural: &natural,
        held: &held,
        sites: &sites,
        favoured: &[],
        zones: &[],
        parent: Some(&parent_biomes),
    }
    .regions()
    .unwrap();
    let of = |h| joined.iter().find(|b| b.value.habitat == h).unwrap().id;
    assert_eq!(of(Habitat::SeasonalForest), Id::from_name("parent-patch"));
    assert_ne!(of(Habitat::Alpine), Id::from_name("parent-patch"));
    assert_eq!(of(Habitat::Grassland), Id::v5(old_lake, b"grassland"));

    let marsh_patch = Patch {
        id: Id::from_name("marsh-patch"),
        source: None,
        geometry: rectangle(atlas_map::Bounds(0., 0., 5_000., 5_000.)),
        value: Regime {
            habitat: Habitat::SaltMarsh,
            cause: RegimeCause::Waterlogged,
            summer_c: 18.,
            winter_c: 6.,
            rain_mm: 900.,
            water: 1.5,
            dry_season: 0.2,
            shown: true,
        },
        scale_m: 250.,
        seed: 2,
        pinned: false,
    };
    let f = biome_feature(&marsh_patch);
    assert_eq!(f.layer, "biomes");
    assert_eq!(f.kind, "wetland");
    assert_eq!(f.attributes["wetlandKind"], "salt-marsh");
}
