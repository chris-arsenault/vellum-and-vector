use super::*;
use crate::{
    hydrology::{Detail, Domain, HydroClimate, HydroFeature, Outlet, OutletKind, Reach, Site},
    magic_foundations::Source,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds};
use atlas_publication::identity::Lineage;
use atlas_spatial::geometry::NativeGeos;

/// The sea along the southern edge, this many metres deep into the map.
const SHORE: f64 = 20_000.;
/// A vein warming the ground by four degrees, on a fault running east and west.
const VEIN: Point = [200_000., 200_000.];
const CRATER: Point = [470_000., 300_000.];

fn domain(k: &NativeGeos) -> Domain<'_> {
    let bounds = Bounds(0., 0., 600_000., 400_000.);
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: 10_000.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, 10_000., 1, false, false),
        lineage: Lineage::of_world(5),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(|p| {
            Ok(Site {
                height: if p[1] < SHORE { -50. } else { 300. },
                coast: p[1] - SHORE,
                inland_sea: false,
                permeability: 0.35,
                hardness: 0.5,
                crater: false,
                climate: HydroClimate {
                    temperature_c: 4.,
                    seasonal_range_c: 12.,
                    rainfall_mm_year: 700.,
                    ..Default::default()
                },
                ..Site::default()
            })
        }),
    }
}
fn source(n: u8, origin: Point, radius_m: f64, body: SourceBody) -> Source {
    let id = Id::v5(Id::NIL, &[n]);
    Source {
        id,
        evidence: id,
        origin,
        geometry: Geometry::Point {
            coordinates: Position::XY(origin),
        },
        radius_m,
        body,
        pinned: false,
    }
}
fn line(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}
fn reach(n: u8, points: &[Point], downstream: Option<Id>) -> Reach {
    let id = Id::v5(Id::NIL, &[100 + n]);
    Reach {
        id,
        pinned: false,
        downstream,
        outlet: Outlet {
            id,
            kind: OutletKind::Ocean,
            position: *points.last().unwrap(),
        },
        geometry: line(points),
        contributing_area_m2: 1e10,
        runoff_m3_s: 100.,
        perennial: true,
        width_m: 60.,
        depth_m: 2.,
        stages_m: [300., 0.],
        slope: 0.001,
        metric: false,
    }
}

/// A river running south past the vein, and the reach it flows on into toward the sea.
fn rivers() -> WaterNetwork {
    let lower = reach(2, &[[200_000., 140_000.], [260_000., 30_000.]], None);
    let upper = reach(
        1,
        &[
            [200_000., 360_000.],
            [205_000., 200_000.],
            [200_000., 140_000.],
        ],
        Some(lower.id),
    );
    WaterNetwork {
        reaches: vec![upper, lower],
        ..Default::default()
    }
}
/// An ice cap astride the fault, east of the vein.
fn ice_cap() -> IceGeography {
    let cap = HydroFeature {
        id: Id::v5(Id::NIL, b"cap"),
        cause: Id::NIL,
        kind: "ice-cap".into(),
        layer: "ice".into(),
        geometry: rectangle(Bounds(250_000., 170_000., 340_000., 250_000.)),
        attributes: Default::default(),
        subject: Default::default(),
    };
    IceGeography {
        records: vec![cap],
        ..Default::default()
    }
}

fn burned(k: &NativeGeos) -> CraftProduct {
    let d = domain(k);
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let sources = [
        source(
            1,
            VEIN,
            20_000.,
            SourceBody::FracturedRock {
                warming_c: 4.,
                relict: false,
            },
        ),
        source(
            2,
            CRATER,
            15_000.,
            SourceBody::ImpactDebris { stock_kg: 8_000. },
        ),
    ];
    let water = rivers();
    let ice = ice_cap();
    let fault = [(line(&[[60_000., 200_000.], [560_000., 200_000.]]), 20_000.)];
    let inputs = Inputs {
        sources: &sources,
        water: &water,
        ice: &ice,
        wind: &|_| Some([1., 0.]),
        rock: &|_| Ok(Some(crate::materials::Rock::Basalt)),
        faults: &fault,
    };
    burn(&g, &inputs, &CraftControls::default()).unwrap()
}
fn of(out: &CraftProduct, kind: LandscapeKind) -> Vec<&Landscape> {
    out.landscapes.iter().filter(|s| s.kind == kind).collect()
}

/// A vein's warm ground runs along the fault its fractures follow, and its edge is
/// ragged: no circle about the source.
#[test]
fn a_veins_warmth_follows_its_fault_and_ends_raggedly() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = burned(&k);
    let warm = of(&out, LandscapeKind::ActiveVein);
    let vein = warm
        .iter()
        .find(|s| {
            let b = k.bounds(&s.geometry).unwrap();
            b.0 <= VEIN[0] && VEIN[0] <= b.2
        })
        .expect("the vein warms its ground");
    let Bounds(w, s, e, n) = k.bounds(&vein.geometry).unwrap();
    assert!(
        e - w > 1.5 * (n - s),
        "warm ground {:.0} km along the fault and {:.0} km across it",
        (e - w) / 1e3,
        (n - s) / 1e3
    );
    // Distances from the source to the edge vary widely along its length.
    let ring = crate::spatial::trace_paths(&k.boundary(&vein.geometry).unwrap().unwrap());
    let reach: Vec<f64> = ring
        .iter()
        .flatten()
        .map(|&p| {
            let p = crate::spatial::xy(p);
            (p[0] - VEIN[0]).hypot(p[1] - VEIN[1])
        })
        .collect();
    let (near, far) = reach
        .iter()
        .fold((f64::INFINITY, 0f64), |(a, b), &r| (a.min(r), b.max(r)));
    assert!(
        far > 2.5 * near,
        "edge lies {near:.0} m to {far:.0} m from the vein"
    );
}

/// A river crossing the vein's ground carries warmth downstream, losing some as it goes.
#[test]
fn a_river_carries_a_veins_warmth_downstream() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = burned(&k);
    let water = rivers();
    let warming = |reach: Id| {
        out.changes.iter().find_map(|x| match x {
            WorldChange::WarmWater {
                reach: r,
                warming_c,
                ..
            } if *r == reach => Some(*warming_c),
            _ => None,
        })
    };
    let upper = warming(water.reaches[0].id).expect("the river crossing the vein warms");
    let lower = warming(water.reaches[1].id).expect("the warmth reaches the lower river");
    assert!(
        lower < upper * 0.8,
        "upper {upper:.2} °C, lower {lower:.2} °C"
    );
}

/// Warmth melts the ice over the vein's fractures and leaves a thaw belt at its edge.
#[test]
fn a_veins_warmth_melts_ice_and_leaves_a_thaw_belt() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = burned(&k);
    let cap = ice_cap().records[0].id;
    assert!(out
        .changes
        .iter()
        .any(|x| matches!(x, WorldChange::MeltIce { ice, .. } if *ice == cap)));
    assert!(!of(&out, LandscapeKind::ThawBelt).is_empty());
}

/// A fallen core's debris lies downwind of its crater, as far as the wind threw it.
#[test]
fn a_fallen_cores_debris_lies_downwind() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = burned(&k);
    let fan = of(&out, LandscapeKind::FallenDebris);
    assert!(!fan.is_empty(), "the crater throws a debris fan");
    let Bounds(w, _, e, _) = k.bounds(&fan[0].geometry).unwrap();
    let centre = 0.5 * (w + e);
    assert!(
        centre > CRATER[0] + 15_000.,
        "fan centre {:.0} km east of the crater",
        (centre - CRATER[0]) / 1e3
    );
}

/// Distance-based fracture forking keeps branch counts stable instead of exploding as
/// regional mesh resolution sharpens by 5x.
#[test]
fn distance_based_forking_stays_bounded_at_finer_mesh() {
    let k = NativeGeos::new(0.01).unwrap();
    let run_mesh = |mesh_m: f64| -> usize {
        let d = domain(&k);
        let g = Ground::new(&d, 3, mesh_m).unwrap();
        let src = source(
            1,
            VEIN,
            15_000.,
            SourceBody::FracturedRock {
                warming_c: 5.0,
                relict: false,
            },
        );
        let wind = |_: Point| Some([5., 0.]);
        let rock_fn = |_: Point| Ok(None);
        let inputs = Inputs {
            sources: std::slice::from_ref(&src),
            water: &WaterNetwork::default(),
            ice: &IceGeography::default(),
            wind: &wind,
            rock: &rock_fn,
            faults: &[],
        };
        let rock = Rock::new(&g, &inputs).unwrap();
        fractures(&g, &rock, &src, 5.0).unwrap().len()
    };
    let coarse = run_mesh(15_000.);
    let fine = run_mesh(3_000.);
    assert!(
        coarse >= 2 && fine < MOST_FRACTURES,
        "5x finer mesh ({fine} branches) must not saturate MOST_FRACTURES ({MOST_FRACTURES}) from coarse ({coarse})"
    );
}
