use super::*;
use crate::{
    crafts::testing::domain,
    hydrology::{HydroClimate, Site},
    magic_foundations::Source,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Position};
use atlas_spatial::geometry::NativeGeos;

/// The coast runs east and west 150 km into the map; sea south of it.
const COAST: f64 = 150_000.;
/// West of the middle the sea floor falls away to the deep right at the coast; east of it
/// a shallow shelf lies before the coast.
fn site(p: Point) -> Site {
    let height = if p[1] >= COAST {
        200. + (p[1] - COAST) * 0.002
    } else if p[0] < 300_000. {
        -2_500.
    } else {
        -80.
    };
    Site {
        height,
        coast: p[1] - COAST,
        inland_sea: false,
        permeability: 0.35,
        hardness: 0.5,
        crater: false,
        climate: HydroClimate {
            temperature_c: 12.,
            seasonal_range_c: 10.,
            rainfall_mm_year: 600.,
            ..Default::default()
        },
        ..Site::default()
    }
}
/// A source out at sea sending one ray to each coast, far enough out that where its two
/// rays' half forces meet, about 95 km out along them, still lies off the coast's waters.
fn source() -> Source {
    let origin = [300_000., 5_000.];
    let ray = |end: Point| vec![Position::XY(origin), Position::XY(end)];
    Source {
        id: Id::v5(Id::NIL, b"deep"),
        evidence: Id::NIL,
        origin,
        geometry: Geometry::MultiLineString {
            coordinates: vec![ray([150_000., 148_000.]), ray([450_000., 148_000.])],
        },
        radius_m: 50_000.,
        body: SourceBody::DeepWater {
            pressure: 1.,
            reflections: vec![],
        },
        pinned: false,
    }
}
/// Fire's warm ground on the deep western coast.
fn fire() -> CraftProduct {
    CraftProduct {
        landscapes: vec![Landscape {
            id: Id::v5(Id::NIL, b"vein"),
            source: Id::NIL,
            carrier: Id::NIL,
            kind: LandscapeKind::ActiveVein,
            geometry: rectangle(Bounds(130_000., 150_000., 170_000., 180_000.)),
            strength: 1.,
            reach_m: 30_000.,
        }],
        ..Default::default()
    }
}
fn pressed(k: &NativeGeos, with_fire: bool) -> CraftProduct {
    let d = domain(k, site);
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let fire = fire();
    let inputs = Inputs {
        sources: &[source()],
        routes: &[],
        storms: &[],
        wind: &|_| Some([0., 1.]),
        fire: with_fire.then_some(&fire),
        aurora: None,
    };
    press(&g, &inputs, &CraftControls::default()).unwrap()
}
fn sides(k: &NativeGeos, out: &CraftProduct, kind: LandscapeKind) -> [bool; 2] {
    let mut seen = [false; 2];
    for s in out.landscapes.iter().filter(|s| s.kind == kind) {
        let Bounds(w, _, e, _) = k.bounds(&s.geometry).unwrap();
        seen[usize::from(0.5 * (w + e) > 300_000.)] = true;
    }
    seen
}

/// A coast with deep water before it takes the force whole and is crushed and worn back;
/// a coast behind a shelf takes it broken, as upwelling and fog.
#[test]
fn deep_water_crushes_a_coast_and_a_shelf_fogs_one() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = pressed(&k, false);
    assert_eq!(sides(&k, &out, LandscapeKind::CrushShore), [true, false]);
    assert!(sides(&k, &out, LandscapeKind::FogCoast)[1]);
    let worn: Vec<_> = out
        .changes
        .iter()
        .filter_map(|x| match x {
            WorldChange::Coast { geometry, .. } => Some(k.bounds(geometry).unwrap()),
            _ => None,
        })
        .collect();
    assert!(!worn.is_empty(), "the crushed coast is worn back");
    assert!(
        worn.iter().all(|b| b.2 < 330_000.),
        "only the open coast is worn"
    );
}

/// The wind carries fog inland off the shelf, wetting and cooling the coast, and it thins
/// away before the rising ground: the fog coast holds the shore, not the heights.
#[test]
fn fog_lies_inland_off_the_shelf_and_thins_away() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = pressed(&k, false);
    let fogged: Vec<&Landscape> = out
        .landscapes
        .iter()
        .filter(|s| s.kind == LandscapeKind::FogCoast)
        .collect();
    let covers = |p: Point| {
        fogged
            .iter()
            .any(|s| k.covers_points(&s.geometry, &[Position::XY(p)]).unwrap()[0])
    };
    assert!(covers([450_000., 160_000.]), "no fog on the shelf coast");
    assert!(!covers([450_000., 380_000.]), "fog reaches the heights");
    let (cooling, wetting) = fogged[0].air();
    assert!(
        cooling < 0. && wetting > 20.,
        "fog cools {cooling:.1} °C, wets {wetting:.0} mm"
    );
}

/// Where Fire holds a pressed coast the shore boils into steam; without Fire it does not.
#[test]
fn fire_on_a_pressed_coast_makes_a_steam_shore() {
    let k = NativeGeos::new(0.01).unwrap();
    let steam = |out: &CraftProduct| {
        out.meetings
            .iter()
            .any(|m| m.reaction == Reaction::SteamShore)
    };
    assert!(steam(&pressed(&k, true)));
    assert!(!steam(&pressed(&k, false)));
}

#[test]
fn a_storm_track_inherits_its_currents_arriving_force_and_fades_over_mountains() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| Site {
        // Sea south of 150 km, coastal plain to 260 km, then a 2,400 m mountain barrier.
        height: if p[1] < COAST {
            -1_500.
        } else if p[1] < 260_000. {
            120.
        } else {
            2_400.
        },
        ..site(p)
    });
    let g = Ground::new(&d, 5, d.spacing).unwrap();
    let src = source();
    let route_id = Id::v5(src.id, b"wake route");
    let route = CurrentRoute {
        id: route_id,
        basin: Id::NIL,
        points: vec![[300_000., 20_000.], [300_000., 140_000.]],
        width_metres: 40_000.,
        strength: 0.42,
        deep: false,
        pressure_source: Some(src.id),
    };
    let storm = StormTrack {
        id: Id::v5(route_id, b"pressure storm"),
        source: src.id,
        points: vec![
            [300_000., 140_000.],
            [300_000., 230_000.],
            [300_000., 360_000.],
        ],
        width_metres: 50_000.,
    };
    let out = press(
        &g,
        &Inputs {
            sources: &[src],
            routes: &[route],
            storms: &[storm],
            wind: &|_| Some([0., 1.]),
            fire: None,
            aurora: None,
        },
        &CraftControls::default(),
    )
    .unwrap();
    let track = out
        .landscapes
        .iter()
        .find(|s| s.kind == LandscapeKind::StormTrack)
        .expect("storm track forms over low coastal plain");
    assert!(
        track.strength < 0.42,
        "storm strength {:.2} must not reset above parent route's 0.42",
        track.strength
    );
    assert!(
        !k.covers_points(&track.geometry, &[Position::XY([300_000., 350_000.])])
            .unwrap()[0],
        "storm track should dissipate over the 2,400 m mountain barrier"
    );
}
