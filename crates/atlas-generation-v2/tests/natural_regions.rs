//! Natural regions on constructed ground: the land divided at its rock, its landforms and
//! its climate's lines, never into specks or ribbons.
use atlas_generation_v2::geography::{Owned, Upstream};
use atlas_generation_v2::{
    continents::{Continents, Landmass},
    ecology::*,
    elevation::Terrain,
    landforms::{Form, Landforms},
    spatial::Graph,
    structure::{Crust, Province, Structure},
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use atlas_publication::identity::Lineage;
use atlas_spatial::geometry::NativeGeos;
use serde_json::json;
use std::sync::Arc;

/// A continent 1,000 km by 600 km on one rock, sampled every 10 km, with a range across
/// it from coast to coast when `range` holds.
fn continent(range: bool) -> Terrain {
    let land = rectangle(Bounds(100_000., 100_000., 1_100_000., 700_000.));
    let crest = Graph::drawn(
        Id::from_name("crest"),
        &[
            [50_000., 400_000.],
            [600_000., 420_000.],
            [1_150_000., 400_000.],
        ],
        1.,
    )
    .unwrap();
    let form: Form = serde_json::from_value(json!({
        "id": Id::from_name("the range"),
        "kind": "Range",
        "center": [600_000., 410_000.],
        "bearing": 0.,
        "length": 550_000.,
        "width": 90_000.,
        "height": 2_500.,
        "ridges": crest,
        "pinned": false,
    }))
    .unwrap();
    Terrain {
        frame: Bounds(0., 0., 1_200_000., 800_000.),
        geography: None,
        sampling_metres: Some(10_000.),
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
            land: vec![Arc::new(Landmass {
                id: Id::from_name("land"),
                geometry: land.clone(),
                origin: Default::default(),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        }),
        structure: Arc::new(Structure {
            provinces: vec![Arc::new(Province {
                id: Id::from_name("rock"),
                pinned: false,
                parent: Id::from_name("land"),
                geometry: land,
                center: [600_000., 400_000.],
                crust: Crust::Sedimentary,
                bearing: 0.,
                length: 500_000.,
                corridors: Graph::default(),
            })],
            belts: vec![],
        }),
        forms: Arc::new(Landforms {
            forms: if range { vec![Arc::new(form)] } else { vec![] },
            ..Default::default()
        }),
        anchors: vec![],
        grades: vec![],
        parent: None,
        ..Terrain::default()
    }
}
/// Mild everywhere; rain falls from 1,500 mm in the west toward the east against a demand
/// of 1,000 mm, so the land turns arid where rain is a fifth of demand, at x = 900 km.
fn drying(p: [f64; 2]) -> Result<Atmosphere, String> {
    Ok(Atmosphere {
        mean_c: 12.,
        seasonal_range_c: 20.,
        annual_mm: (1_500. - 1_300. * p[0] / 900_000.).max(20.),
        demand_mm: 1_000.,
        seasonal_contrast: 0.3,
        fog: 0.,
    })
}
/// Humid ground with a desert east of 900 km and nothing between: the desert the one
/// place dry enough to lift dust.
fn desert_east(p: [f64; 2]) -> Result<Atmosphere, String> {
    Ok(Atmosphere {
        annual_mm: if p[0] < 900_000. { 1_200. } else { 20. },
        ..drying(p)?
    })
}
fn even(_: [f64; 2]) -> Result<Atmosphere, String> {
    Ok(Atmosphere {
        mean_c: 12.,
        seasonal_range_c: 20.,
        annual_mm: 1_000.,
        demand_mm: 800.,
        seasonal_contrast: 0.3,
        fog: 0.,
    })
}
fn regions(
    k: &NativeGeos,
    t: &Terrain,
    detail: Detail,
    lineage: Lineage,
    air: &dyn Fn([f64; 2]) -> Result<Atmosphere, String>,
    parent: Option<&NaturalRegions>,
) -> NaturalRegions {
    let d = Domain::new(k, t, detail, lineage, &[], air).unwrap();
    NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), parent).unwrap()
}
fn region_at<'a>(k: &NativeGeos, r: &'a NaturalRegions, p: [f64; 2]) -> &'a NaturalRegion {
    r.regions
        .iter()
        .find(|r| k.covers_points(&r.geometry, &[Position::XY(p)]).unwrap()[0])
        .unwrap_or_else(|| panic!("no region at {p:?}"))
}

/// A range from coast to coast is a mountain region reaching to its foot, with the lands
/// on its two flanks apart; the dry east is an arid region edged where rain falls to a
/// fifth of demand; no region is smaller or narrower than a world shows.
#[test]
fn a_range_and_a_dry_line_divide_a_continent() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(true);
    let r = regions(&k, &t, Detail::World, Lineage::of_world(9), &drying, None);
    let range = region_at(&k, &r, [600_000., 420_000.]);
    assert_eq!(range.character.relief, Relief::Mountain);
    // The range region lies within the range's reach.
    let reach = k
        .buffer(&t.forms.forms[0].geometry(), 90_000. * 1.35)
        .unwrap()
        .unwrap();
    let reach_km2 = k.area(&reach).unwrap() / 1e6;
    assert!(
        range.area_km2 < reach_km2,
        "range region {:.0} km², reach {reach_km2:.0}",
        range.area_km2
    );
    let (north, south) = (
        region_at(&k, &r, [300_000., 600_000.]),
        region_at(&k, &r, [300_000., 200_000.]),
    );
    assert_ne!(north.id, south.id, "the flanks are one region");
    assert_eq!(
        region_at(&k, &r, [1_050_000., 600_000.]).character.wetness,
        Wetness::Arid
    );
    assert_ne!(
        region_at(&k, &r, [750_000., 600_000.]).character.wetness,
        Wetness::Arid
    );
    for g in &r.regions {
        assert!(g.area_km2 >= 20_000., "a region of {:.0} km²", g.area_km2);
    }
}
/// Biomes take their regions from the natural regions: the humid west and the arid east
/// hold different regimes, the east's drawn for the dryness that holds it, and each biome
/// region is whole natural regions, so its edge is theirs.
#[test]
fn biomes_follow_the_natural_regions_edges() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(false);
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &drying).unwrap();
    let natural = NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), None).unwrap();
    let wind = |_: [f64; 2]| -> Result<[f64; 2], String> { Ok([5., 0.]) };
    let bodies = Bodies {
        natural: Some(&natural),
    };
    let soils = Soils::generate(&d, &wind, bodies, &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&natural);
    let biomes = Biomes::generate(&d, &up, 2, &Default::default(), None).unwrap();
    let at = |p: [f64; 2]| {
        biomes
            .regions
            .iter()
            .find(|r| k.covers_points(&r.geometry, &[Position::XY(p)]).unwrap()[0])
            .unwrap_or_else(|| panic!("no biome at {p:?}"))
    };
    let (west, east) = (at([300_000., 400_000.]), at([1_050_000., 400_000.]));
    assert_ne!(west.value.habitat, east.value.habitat);
    assert!(
        matches!(east.value.cause, RegimeCause::TooDry) && east.value.shown,
        "{:?} for {:?} in the arid east",
        east.value.cause,
        east.value.habitat
    );
    // The map draws figures, not the land wall to wall: the humid west's woods and grass
    // are left unpainted.
    let drawn: f64 = biomes
        .regions
        .iter()
        .filter(|r| r.value.shown)
        .map(|r| k.area(&r.geometry).unwrap() / 1e6)
        .sum();
    assert!(
        drawn > 0. && drawn < 0.5 * 600_000.,
        "biomes drawn over {drawn:.0} of 600,000 km²"
    );
    assert!(
        !west.value.shown,
        "{:?} drawn in the humid west",
        west.value
    );
    // Each biome region is whole natural regions.
    for r in biomes.regions.iter().filter(|r| r.source.is_none()) {
        let km2 = k.area(&r.geometry).unwrap() / 1e6;
        let made: f64 = natural
            .regions
            .iter()
            .filter(|n| {
                let p = k.interior_position(&n.geometry).unwrap();
                k.covers_points(&r.geometry, &[p]).unwrap()[0]
            })
            .map(|n| n.area_km2)
            .sum();
        assert!(
            (km2 - made).abs() < km2 * 0.01,
            "{km2:.0} km² of biome, {made:.0} of regions"
        );
    }
}
/// The biomes of `t` under `air` with `supports`, for each of `rolls`.
fn biomes_over(
    k: &NativeGeos,
    t: &Terrain,
    supports: &[Support],
    air: &dyn Fn([f64; 2]) -> Result<Atmosphere, String>,
    rolls: std::ops::Range<u64>,
) -> (NaturalRegions, Vec<Biomes>) {
    let d = Domain::new(k, t, Detail::World, Lineage::of_world(9), supports, air).unwrap();
    let natural = NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), None).unwrap();
    let wind = |_: [f64; 2]| -> Result<[f64; 2], String> { Ok([5., 0.]) };
    let bodies = Bodies {
        natural: Some(&natural),
    };
    let soils = Soils::generate(&d, &wind, bodies, &Default::default(), None).unwrap();
    let up = Upstream::of(Biomes::ID).with(&soils).with(&natural);
    let all = rolls
        .map(|roll| Biomes::generate(&d, &up, roll, &Default::default(), None).unwrap())
        .collect();
    (natural, all)
}
/// A range whose crest stands in air too cold for trees, in a land humid enough for
/// forest: the range's own regime is its lower slopes', and the ground above the treeline
/// is a belt of cold open ground on the heights, edged by a contour, not the range's edge.
#[test]
fn the_treeline_belts_a_range_along_its_contour() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(true);
    // Humid and mild, the air colder toward the crest: summers under the treeline within
    // about 30 km of it.
    let cooling = |p: [f64; 2]| -> Result<Atmosphere, String> {
        let dy = (p[1] - 410_000.) / 40_000.;
        Ok(Atmosphere {
            mean_c: 12. - 16. * (-dy * dy).exp(),
            annual_mm: 1_500.,
            ..drying(p)?
        })
    };
    let (natural, all) = biomes_over(&k, &t, &[], &cooling, 2..3);
    let biomes = &all[0];
    let range = natural
        .regions
        .iter()
        .find(|r| r.character.relief == Relief::Mountain)
        .expect("the range is a region");
    let belt = biomes
        .belts
        .iter()
        .find(|b| b.source == Some(range.id) && b.value.cause == RegimeCause::TooCold)
        .expect("no treeline belt on the range");
    assert!(!belt.value.habitat.wooded(), "{:?}", belt.value.habitat);
    let inside = |p: [f64; 2]| k.covers_points(&belt.geometry, &[Position::XY(p)]).unwrap()[0];
    // The range's ground sampled every 10 km, with its height.
    let ev = t.evaluator(&k).unwrap();
    let Bounds(x0, y0, x1, y1) = k.bounds(&range.geometry).unwrap();
    let mut ground = vec![];
    for i in 0..=((x1 - x0) / 10_000.) as usize {
        for j in 0..=((y1 - y0) / 10_000.) as usize {
            let p = [x0 + i as f64 * 10_000., y0 + j as f64 * 10_000.];
            if k.covers_points(&range.geometry, &[Position::XY(p)])
                .unwrap()[0]
            {
                ground.push((p, ev.height(p, 10_000.).unwrap()));
            }
        }
    }
    let by_height = |a: &&([f64; 2], f64), b: &&([f64; 2], f64)| a.1.total_cmp(&b.1);
    let (top, _) = *ground.iter().max_by(by_height).unwrap();
    let (foot, _) = *ground.iter().min_by(by_height).unwrap();
    assert!(
        inside(top),
        "the range's highest ground is outside the belt"
    );
    assert!(!inside(foot), "the belt reaches the range's lowest ground");
    // The belt is the high ground: what it holds stands well above the rest of the range.
    let mean = |held: bool| {
        let h: Vec<f64> = ground
            .iter()
            .filter(|(p, _)| inside(*p) == held)
            .map(|g| g.1)
            .collect();
        h.iter().sum::<f64>() / h.len() as f64
    };
    assert!(
        mean(true) > mean(false) + 500.,
        "belt {:.0} m, rest {:.0} m",
        mean(true),
        mean(false)
    );
    // A point query finds the belt's regime.
    let query = biomes.query(&k, &natural).unwrap();
    assert_eq!(query.at(top).unwrap(), Some(belt.value.habitat));
}
/// A river across country too dry for trees: where a draw gives its banks trees, they lie
/// along the river as far as the water table keeps them, never off it; and some of a
/// handful of draws do.
#[test]
fn trees_line_a_river_through_dry_country() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(false);
    let semi_arid = |p: [f64; 2]| -> Result<Atmosphere, String> {
        Ok(Atmosphere {
            annual_mm: 300.,
            ..drying(p)?
        })
    };
    let river = Support::new(
        Id::from_name("the river"),
        SupportKind::River,
        Geometry::LineString {
            coordinates: vec![
                Position::XY([1_100_000., 380_000.]),
                Position::XY([700_000., 420_000.]),
                Position::XY([100_000., 400_000.]),
            ],
        },
        200.,
        1.,
    );
    let (_, all) = biomes_over(&k, &t, std::slice::from_ref(&river), &semi_arid, 0..30);
    let near = k.buffer(&river.geometry, 25_000.).unwrap().unwrap();
    let mut lined = 0;
    for biomes in &all {
        for belt in biomes.belts.iter().filter(|b| b.value.habitat.wooded()) {
            lined += 1;
            let off = k
                .overlay(
                    &belt.geometry,
                    &near,
                    atlas_map::spatial::Overlay::Difference,
                )
                .unwrap()
                .map_or(0., |g| k.area(&g).unwrap());
            assert!(off < 1e6, "wooded banks {:.0} km² off the river", off / 1e6);
        }
    }
    assert!(lined > 0, "no draw of 30 gave the river's banks trees");
}
/// Wind off the arid east lays a loess sheet westward across a rock contact: its black
/// earth is one land edged by the sheet, lying on both rocks, not cut at the contact.
#[test]
fn black_earth_lies_on_its_loess_sheet_across_the_rock() {
    let k = NativeGeos::new(0.02).unwrap();
    let mut t = continent(false);
    let half = |name: &str, x0: f64, x1: f64, crust| {
        Arc::new(Province {
            id: Id::from_name(name),
            pinned: false,
            parent: Id::from_name("land"),
            geometry: rectangle(Bounds(x0, 100_000., x1, 700_000.)),
            center: [(x0 + x1) / 2., 400_000.],
            crust,
            bearing: 0.,
            length: 300_000.,
            corridors: Graph::default(),
        })
    };
    t.structure = Arc::new(Structure {
        provinces: vec![
            half("west rock", 100_000., 650_000., Crust::Sedimentary),
            half("east rock", 650_000., 1_100_000., Crust::Shield),
        ],
        belts: vec![],
    });
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &drying).unwrap();
    let natural = NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), None).unwrap();
    let westward = |_: [f64; 2]| -> Result<[f64; 2], String> { Ok([-6., 0.]) };
    let bodies = Bodies {
        natural: Some(&natural),
    };
    let soils = Soils::generate(&d, &westward, bodies, &Default::default(), None).unwrap();
    let black: Vec<&SoilRegion> = soils
        .regions
        .iter()
        .filter(|r| r.kind == SoilKind::Loess)
        .collect();
    assert!(!black.is_empty(), "no black earth downwind of the desert");
    let on = |r: &SoilRegion, x0: f64, x1: f64| {
        k.overlay(
            &r.geometry,
            &rectangle(Bounds(x0, 100_000., x1, 700_000.)),
            atlas_map::spatial::Overlay::Intersection,
        )
        .unwrap()
        .is_some_and(|g| k.area(&g).unwrap() > 1e9)
    };
    assert!(
        black
            .iter()
            .any(|r| on(r, 100_000., 650_000.) && on(r, 650_000., 1_100_000.)),
        "the black earth stops at the rock contact"
    );
    // The sheet drapes whatever lies under it: no deposit punches holes in it.
    for r in &black {
        let holes = match &r.geometry {
            Geometry::Polygon { coordinates } => coordinates.len() - 1,
            Geometry::MultiPolygon { coordinates } => coordinates.iter().map(|p| p.len() - 1).sum(),
            _ => 0,
        };
        assert_eq!(holes, 0, "a black earth land with {holes} holes");
    }
}
/// A range's region is edged where the terrain falls to its foot: its edge follows one
/// height, the lowland's plus the rise that makes mountains, and so wanders nearer and
/// farther from the crest as the range's flanks do, rather than running parallel to it.
#[test]
fn a_ranges_edge_is_the_contour_at_its_foot() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(true);
    let r = regions(&k, &t, Detail::World, Lineage::of_world(9), &even, None);
    let range = region_at(&k, &r, [600_000., 420_000.]);
    let terrain = t.evaluator(&k).unwrap();
    let edge = k.boundary(&range.geometry).unwrap().unwrap();
    let crest = t.forms.forms[0].geometry();
    let land = rectangle(Bounds(110_000., 110_000., 1_090_000., 690_000.));
    let mut heights = vec![];
    let mut reach = vec![];
    for path in trace(&edge) {
        // Every 5 km along the edge.
        let mut points = vec![];
        for w in path.windows(2) {
            let length = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = (length / 5_000.).ceil().max(1.) as usize;
            for s in 0..n {
                let t = s as f64 / n as f64;
                points.push([
                    w[0][0] + t * (w[1][0] - w[0][0]),
                    w[0][1] + t * (w[1][1] - w[0][1]),
                ]);
            }
        }
        for p in points {
            // The edge along the coast is the coast's.
            if !k.covers_points(&land, &[Position::XY(p)]).unwrap()[0] {
                continue;
            }
            heights.push(terrain.height(p, 10_000.).unwrap());
            let at = Geometry::Point {
                coordinates: Position::XY(p),
            };
            reach.push(k.distance(&at, &crest).unwrap());
        }
    }
    assert!(
        heights.len() > 10,
        "{} inland edge points of {:?}",
        heights.len(),
        trace(&edge).iter().map(|p| p.len()).collect::<Vec<_>>()
    );
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let spread = |v: &[f64]| {
        let m = mean(v);
        (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
    };
    assert!(
        spread(&heights) < 150.,
        "edge heights spread {:.0} m about {:.0} m",
        spread(&heights),
        mean(&heights)
    );
    assert!(
        spread(&reach) > mean(&reach) * 0.05,
        "the edge runs {:.0} ± {:.0} m from the crest, parallel to it",
        mean(&reach),
        spread(&reach)
    );
}
/// The continent with its range, under air that cools with height, and its regions.
fn cooled() -> (NativeGeos, Terrain, NaturalRegions) {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(true);
    let cooling = |p: [f64; 2]| -> Result<Atmosphere, String> {
        let mut a = even(p)?;
        a.mean_c -= 0.0062 * t.evaluator(&k)?.height(p, 10_000.)?;
        Ok(a)
    };
    let r = regions(&k, &t, Detail::World, Lineage::of_world(9), &cooling, None);
    (k, t, r)
}
/// Each region carries what it holds: the range its height from foot to crest, colder
/// at its crests than at its foot.
#[test]
fn regions_hold_their_conditions() {
    let (k, _, r) = cooled();
    let range = region_at(&k, &r, [600_000., 420_000.]);
    let c = &range.conditions;
    assert!(c.high_m > 2_000., "the range rises to {:.0} m", c.high_m);
    assert!(c.low_m < c.height_m && c.height_m < c.high_m);
    let crest = c.catena[4];
    let floor = c.catena[0];
    assert!(crest.share > 0. && floor.share > 0.);
    assert!(
        crest.air.mean_c < floor.air.mean_c - 3.,
        "crest {:.1} °C, floor {:.1} °C",
        crest.air.mean_c,
        floor.air.mean_c
    );
    let share: f64 = c.catena.iter().map(|l| l.share).sum();
    assert!((share - 1.).abs() < 1e-6);
}
/// The flanks meet the range across a landform's edge at a pass no higher than the
/// range's crests, the terrain's own height there.
#[test]
fn regions_meet_at_passes() {
    let (k, t, r) = cooled();
    let range = region_at(&k, &r, [600_000., 420_000.]);
    let c = &range.conditions;
    let n = r.regions.iter().position(|g| g.id == range.id).unwrap();
    let flanks: Vec<_> = r.neighbours(n).collect();
    assert!(
        flanks.len() >= 2,
        "the range meets {} regions",
        flanks.len()
    );
    let terrain = t.evaluator(&k).unwrap();
    for (_, link) in flanks {
        assert_eq!(link.edge, Edge::Landform);
        let around = terrain.height(link.pass, 10_000.).unwrap();
        assert!((around - link.pass_m).abs() < 1.);
        assert!(link.pass_m <= c.high_m);
    }
}
/// A lake is a place of its own inside the region around it: a point in it finds the
/// lake, a point beside it the region; the lake is measured as a region is.
#[test]
fn a_lake_is_a_place_inside_its_region() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(false);
    let lake = rectangle(Bounds(500_000., 300_000., 560_000., 340_000.));
    let supports = [Support::new(
        Id::from_name("the lake"),
        SupportKind::Lake,
        lake,
        0.,
        1.,
    )];
    let d = Domain::new(
        &k,
        &t,
        Detail::World,
        Lineage::of_world(9),
        &supports,
        &even,
    )
    .unwrap();
    let r = NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), None).unwrap();
    // The sea around the continent is a place too; the lake is the one body on land.
    assert!(r.bodies.iter().any(|b| b.kind.sea()));
    let lakes: Vec<usize> = (0..r.bodies.len())
        .filter(|&b| !r.bodies[b].kind.sea())
        .collect();
    assert_eq!(lakes.len(), 1);
    let body = &r.bodies[lakes[0]];
    assert_eq!(body.kind, BodyKind::Lake);
    assert!((body.area_km2 - 2_400.).abs() < 50.);
    assert!(body.conditions.lake > 0.95);
    assert_eq!(body.region, Some(0));
    let places = r.places(&k).unwrap();
    assert_eq!(
        places.at([530_000., 320_000.]).unwrap(),
        Some(Place::Body(lakes[0]))
    );
    assert_eq!(
        places.at([300_000., 320_000.]).unwrap(),
        Some(Place::Region(0))
    );
    assert!(r.regions[0].conditions.lake > 0. && r.regions[0].conditions.lake < 0.01);
}
fn trace(g: &Geometry) -> Vec<Vec<[f64; 2]>> {
    match g {
        Geometry::LineString { coordinates } => vec![coordinates.iter().map(xy).collect()],
        Geometry::MultiLineString { coordinates } => coordinates
            .iter()
            .map(|l| l.iter().map(xy).collect())
            .collect(),
        _ => vec![],
    }
}
fn xy(p: &Position) -> [f64; 2] {
    match *p {
        Position::XY(p) => p,
        Position::XYZ([x, y, _]) => [x, y],
    }
}
/// A loess sheet lies downwind of the desert it rose from and ends where its depth falls
/// below the two metres soils read as loess; where the wind turns, the sheet turns with
/// it.
#[test]
fn a_loess_sheet_runs_downwind_as_far_as_its_depth_holds_and_bends_with_the_wind() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(false);
    let d = Domain::new(
        &k,
        &t,
        Detail::World,
        Lineage::of_world(9),
        &[],
        &desert_east,
    )
    .unwrap();
    let natural = NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), None).unwrap();
    let lay = |wind: &dyn Fn([f64; 2]) -> Result<[f64; 2], String>| {
        Soils::generate(
            &d,
            wind,
            Bodies {
                natural: Some(&natural),
            },
            &Default::default(),
            None,
        )
        .unwrap()
    };
    let west = |_: [f64; 2]| -> Result<[f64; 2], String> { Ok([-6., 0.]) };
    let soils = lay(&west);
    assert_eq!(soils.sheets.len(), 1, "{} sheets", soils.sheets.len());
    let sheet = &soils.sheets[0];
    let b = k.bounds(&sheet.geometry).unwrap();
    let source = k.bounds(&sheet.source).unwrap();
    let reach = 200_000. * (sheet.depth_m / 2.).ln();
    // The world's noise speeds and slows the dust by up to three tenths; the warp moves
    // the edge a few kilometres more.
    assert!(
        (source.0 - b.0 - reach).abs() < 0.3 * reach + 10_000.,
        "the sheet runs {:.0} km west of its source, the depth holds {:.0} km",
        (source.0 - b.0) / 1e3,
        reach / 1e3
    );
    // A wind turning south as it goes west carries the sheet's far end south: a path
    // carried along it drifts south by (900 km − x)² / 600 km by the time it reaches x.
    let turning = |p: [f64; 2]| -> Result<[f64; 2], String> {
        Ok([-6., -6. * ((900_000. - p[0]) / 300_000.).max(0.)])
    };
    let turned = lay(&turning);
    let bent = &turned.sheets[0];
    let x = source.0 - reach * 0.7;
    let drift = (900_000. - x).powi(2) / 600_000.;
    // The sheet spans the land from coast to coast and widens a fifth of the way it is
    // carried, which near the coast hides part of the drift; but in the far north-west,
    // beyond the line and within 100 km of the north coast, a sheet carried south holds
    // clearly less ground than one carried straight.
    let corner = rectangle(Bounds(100_000., 600_000., x, 700_000.));
    let held = |g: &Geometry| {
        k.overlay(g, &corner, atlas_map::spatial::Overlay::Intersection)
            .unwrap()
            .map_or(0., |c| k.area(&c).unwrap() / 1e6)
    };
    let (straight, bent) = (held(&sheet.geometry), held(&bent.geometry));
    assert!(
        bent < 0.85 * straight,
        "west of x {:.0} km and north of 600 km a turning wind's sheet holds {bent:.0} km², \
         a straight one's {straight:.0} km² (drift there {:.0} km)",
        x / 1e3,
        drift / 1e3
    );
}
/// A feature held over regions grows its heart in the region it is strongest in and
/// reaches into the others by its strength there: strong in the arid east alone, it
/// fills that region and covers its others' ground in proportion, so it covers about
/// the region plus a quarter of the rest, most of the east and well under half of the
/// rest.
#[test]
fn a_features_heart_fills_its_strongest_region_and_thins_across_the_rest() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(false);
    let d = Domain::new(&k, &t, Detail::World, Lineage::of_world(9), &[], &drying).unwrap();
    let r = NaturalRegions::generate(&d, &Upstream::of(NaturalRegions::ID), None).unwrap();
    let east = r
        .regions
        .iter()
        .position(|g| g.character.wetness == Wetness::Arid)
        .unwrap();
    let held: Vec<usize> = (0..r.regions.len()).collect();
    let shapes: Vec<Geometry> = r.regions.iter().map(|g| g.geometry.clone()).collect();
    let ground = k.union_all(&shapes).unwrap().unwrap();
    let weight = |n: usize| if n == east { 1. } else { 0.25 };
    let g = heart(&d, &r, &ground, &held, &weight, Id::from_name("a feature"))
        .unwrap()
        .unwrap();
    let area = |g: &Geometry| k.area(g).unwrap() / 1e6;
    let rest: f64 = held
        .iter()
        .filter(|&&n| n != east)
        .map(|&n| r.regions[n].area_km2)
        .sum();
    let expected = r.regions[east].area_km2 + 0.25 * rest;
    assert!(
        (area(&g) - expected).abs() <= 0.15 * expected,
        "the heart covers {:.0} km² for {expected:.0}",
        area(&g)
    );
    let within = |n: usize| {
        k.overlay(
            &g,
            &r.regions[n].geometry,
            atlas_map::spatial::Overlay::Intersection,
        )
        .unwrap()
        .map_or(0., |x| area(&x))
            / r.regions[n].area_km2
    };
    assert!(
        within(east) >= 0.8,
        "the east is {:.2} covered",
        within(east)
    );
    let others: f64 = held
        .iter()
        .filter(|&&n| n != east)
        .map(|&n| within(n) * r.regions[n].area_km2)
        .sum::<f64>()
        / rest;
    assert!(others < 0.5, "the rest is {others:.2} covered");
}
/// A uniform plain on one rock under one climate is one region, however large.
#[test]
fn a_uniform_plain_on_one_rock_is_one_region() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(false);
    let r = regions(&k, &t, Detail::World, Lineage::of_world(9), &even, None);
    assert_eq!(r.regions.len(), 1);
    assert!((r.regions[0].area_km2 - 600_000.).abs() < 6_000.);
}
/// A refined map keeps its parent's regions, cut to its frame, with their identities.
#[test]
fn a_refined_map_keeps_its_parents_regions() {
    let k = NativeGeos::new(0.02).unwrap();
    let t = continent(true);
    let world = regions(&k, &t, Detail::World, Lineage::of_world(9), &drying, None);
    let mut child = t.clone();
    child.frame = Bounds(400_000., 250_000., 800_000., 550_000.);
    child.sampling_metres = Some(3_000.);
    let region = regions(
        &k,
        &child,
        Detail::Region,
        Lineage::of_world(9).refined(b"middle"),
        &drying,
        Some(&world),
    );
    let ids: Vec<Id> = world.regions.iter().map(|r| r.id).collect();
    assert!(region.regions.len() >= 3);
    for r in &region.regions {
        assert!(
            ids.contains(&r.id),
            "a refined region the world does not hold"
        );
    }
}
