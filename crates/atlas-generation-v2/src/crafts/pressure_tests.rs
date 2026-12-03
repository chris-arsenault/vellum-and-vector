use super::*;
use crate::{
    crafts::testing::domain,
    hydrology::{HydroClimate, Mesh, Site},
    magic_foundations::Source,
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Position};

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
        crater: false,
        climate: HydroClimate {
            temperature_c: 12.,
            seasonal_range_c: 10.,
            rainfall_mm_year: 600.,
            ..Default::default()
        },
    }
}
/// A source out at sea sending one ray to each coast.
fn source() -> Source {
    let origin = [300_000., 40_000.];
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
/// Fire's warmth on the deep western coast.
fn fire(m: &Mesh) -> CraftProduct {
    let at = [150_000., 160_000.];
    let warmth: Vec<f32> = m
        .points
        .iter()
        .map(|p| (2. * (-((p[0] - at[0]).hypot(p[1] - at[1]) / 30_000.).powi(2)).exp()) as f32)
        .collect();
    CraftProduct {
        field: Some(CraftField {
            grid: m.grid(None),
            stock: warmth,
        }),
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
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let fire = fire(&m);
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

/// The wind carries fog inland off the shelf, thinning as it goes.
#[test]
fn fog_thins_inland() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = pressed(&k, false);
    let air = out.air.as_ref().unwrap();
    let wet = |y: f64| air.grid.blend(&air.wetting_mm, [450_000., y]);
    assert!(
        wet(160_000.) > 20.,
        "fog at the coast adds {:.0} mm",
        wet(160_000.)
    );
    assert!(
        wet(160_000.) > 1.5 * wet(200_000.),
        "fog does not thin inland"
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
