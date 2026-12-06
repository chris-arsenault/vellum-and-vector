use super::*;
use crate::{
    crafts::testing::{domain, site},
    hydrology::HydroClimate,
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, Bounds};

/// Four places where Fire's ground meets Aurora's across a narrow front.
const FRONTS: [Point; 4] = [
    [120_000., 120_000.],
    [450_000., 120_000.],
    [120_000., 320_000.],
    [450_000., 320_000.],
];
/// A craft's landscapes of `kind` and `strength`: a square 50 km across about each place,
/// offset by `shift` along x.
fn craft(kind: LandscapeKind, strength: f64, shift: f64) -> CraftProduct {
    CraftProduct {
        landscapes: FRONTS
            .iter()
            .enumerate()
            .map(|(n, c)| Landscape {
                id: Id::v5(Id::NIL, format!("{kind:?} {n}").as_bytes()),
                source: Id::NIL,
                carrier: Id::NIL,
                kind,
                geometry: rectangle(Bounds(
                    c[0] + shift - 25_000.,
                    c[1] - 25_000.,
                    c[0] + shift + 25_000.,
                    c[1] + 25_000.,
                )),
                strength,
                reach_m: 25_000.,
            })
            .collect(),
        ..Default::default()
    }
}
fn torn(k: &NativeGeos, crafts: [Option<CraftProduct>; 3]) -> CraftProduct {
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
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let [fire, aurora, greenwood] = crafts;
    let inputs = Inputs {
        fire: fire.as_ref(),
        aurora: aurora.as_ref(),
        pressure: None,
        salt: None,
        greenwood: greenwood.as_ref(),
    };
    tear(&g, &inputs, &CraftControls::default()).unwrap()
}
fn fire() -> CraftProduct {
    craft(LandscapeKind::ActiveVein, 1., -20_000.)
}
fn aurora() -> CraftProduct {
    craft(LandscapeKind::ChargedIce, 1., 20_000.)
}

/// No Veil with one craft; where Fire meets Aurora, space tears at each front, and
/// stable tears pair into doors.
#[test]
fn space_tears_only_where_two_crafts_meet_and_stable_tears_pair_into_doors() {
    let k = NativeGeos::new(0.01).unwrap();
    let alone = torn(&k, [Some(fire()), None, None]);
    assert!(alone.tears.is_empty(), "Veil with a single craft");
    let met = torn(&k, [Some(fire()), Some(aurora()), None]);
    assert_eq!(
        met.tears.len(),
        4,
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

/// Weaker crafts strain their front less: below a door's strain, a tear is a wild zone
/// with another survey's ground.
#[test]
fn weak_crafts_tear_wild_zones_not_doors() {
    let k = NativeGeos::new(0.01).unwrap();
    let weak = torn(
        &k,
        [
            Some(craft(LandscapeKind::ActiveVein, 0.4, -20_000.)),
            Some(craft(LandscapeKind::ChargedIce, 0.4, 20_000.)),
            None,
        ],
    );
    assert!(!weak.tears.is_empty());
    assert!(weak
        .tears
        .iter()
        .all(|t| t.partner.is_none() && t.alternate.is_some()));
}

/// Living Greenwood ground relaxes the strain that tears space.
#[test]
fn living_ground_relaxes_the_strain() {
    let k = NativeGeos::new(0.01).unwrap();
    let total = |out: &CraftProduct| out.landscapes.iter().map(|s| s.strength).sum::<f64>();
    let bare = torn(&k, [Some(fire()), Some(aurora()), None]);
    let living = torn(
        &k,
        [
            Some(fire()),
            Some(aurora()),
            Some(craft(LandscapeKind::Deepwood, 1., 0.)),
        ],
    );
    assert!(total(&living) < 0.8 * total(&bare));
}
