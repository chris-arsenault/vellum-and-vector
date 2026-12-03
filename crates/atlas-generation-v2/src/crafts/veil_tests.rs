use super::*;
use crate::{
    crafts::testing::{domain, site},
    hydrology::{HydroClimate, Mesh},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, Bounds};

/// Four places where Fire's warmth meets Aurora's charge across a narrow front.
const FRONTS: [Point; 4] = [
    [120_000., 120_000.],
    [450_000., 120_000.],
    [120_000., 320_000.],
    [450_000., 320_000.],
];
/// A craft's stock: a bell of `peak` about each place, offset by `shift` along x.
fn craft(m: &Mesh, peak: f64, shift: f64) -> CraftProduct {
    let stock = m
        .points
        .iter()
        .map(|p| {
            FRONTS
                .iter()
                .map(|c| {
                    peak * (-((p[0] - c[0] - shift).hypot(p[1] - c[1]) / 25_000.).powi(2)).exp()
                })
                .fold(0., f64::max) as f32
        })
        .collect();
    CraftProduct {
        field: Some(CraftField {
            grid: m.grid(None),
            stock,
        }),
        landscapes: vec![Landscape {
            id: Id::v5(Id::NIL, &peak.to_le_bytes()),
            source: Id::NIL,
            carrier: Id::NIL,
            kind: LandscapeKind::ActiveVein,
            geometry: rectangle(Bounds(0., 0., 10_000., 10_000.)),
            strength: 1.,
            reach_m: 25_000.,
        }],
        ..Default::default()
    }
}
fn torn(k: &NativeGeos, crafts: &dyn Fn(&Mesh) -> [Option<CraftProduct>; 3]) -> CraftProduct {
    let d = domain(k, |p| {
        site(
            p,
            300.,
            HydroClimate {
                temperature_c: 5.,
                rainfall_mm_year: 700.,
                ..Default::default()
            },
        )
    });
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let [fire, aurora, greenwood] = crafts(&m);
    let inputs = Inputs {
        fire: fire.as_ref(),
        aurora: aurora.as_ref(),
        pressure: None,
        salt: None,
        greenwood: greenwood.as_ref(),
    };
    tear(&g, &inputs, &CraftControls::default()).unwrap()
}

/// No Veil with one craft; where Fire meets Aurora sharply, space tears, and stable tears
/// pair into doors.
#[test]
fn space_tears_only_where_two_crafts_meet_and_stable_tears_pair_into_doors() {
    let k = NativeGeos::new(0.01).unwrap();
    let alone = torn(&k, &|m| [Some(craft(m, 3., -20_000.)), None, None]);
    assert!(alone.tears.is_empty(), "Veil with a single craft");
    let met = torn(&k, &|m| {
        [
            Some(craft(m, 3., -20_000.)),
            Some(craft(m, 0.5, 20_000.)),
            None,
        ]
    });
    assert!(
        met.tears.len() >= 4,
        "{} tears at four fronts",
        met.tears.len()
    );
    let doors: Vec<_> = met.tears.iter().filter(|t| t.partner.is_some()).collect();
    assert!(doors.len() >= 2, "{} doors", doors.len());
    for d in &doors {
        let partner = met.tears.iter().find(|t| Some(t.id) == d.partner).unwrap();
        assert_eq!(partner.partner, Some(d.id), "doors pair with each other");
    }
    // A wild zone that is not a door keeps another survey's ground.
    assert!(met
        .tears
        .iter()
        .filter(|t| t.partner.is_none())
        .all(|t| t.alternate.is_some()));
}

/// Living Greenwood ground relaxes the strain that tears space.
#[test]
fn living_ground_relaxes_the_strain() {
    let k = NativeGeos::new(0.01).unwrap();
    let total = |out: &CraftProduct| out.landscapes.iter().map(|s| s.strength).sum::<f64>();
    let bare = torn(&k, &|m| {
        [
            Some(craft(m, 3., -20_000.)),
            Some(craft(m, 0.5, 20_000.)),
            None,
        ]
    });
    let living = torn(&k, &|m| {
        [
            Some(craft(m, 3., -20_000.)),
            Some(craft(m, 0.5, 20_000.)),
            Some(craft(m, 1., 0.)),
        ]
    });
    assert!(total(&living) < 0.8 * total(&bare));
}
