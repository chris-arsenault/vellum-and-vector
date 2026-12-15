use super::*;
use crate::{
    crafts::testing::{domain, site},
    hydrology::{HydroClimate, HydroFeature},
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Position};
use atlas_spatial::geometry::NativeGeos;

const PAN_AT: Point = [300_000., 250_000.];
/// Warm, with the given rain.
fn climate(rain: f64) -> HydroClimate {
    HydroClimate {
        temperature_c: 20.,
        seasonal_range_c: 14.,
        rainfall_mm_year: rain,
        ..Default::default()
    }
}
fn pan() -> WaterNetwork {
    WaterNetwork {
        landforms: vec![HydroFeature {
            id: Id::v5(Id::NIL, b"pan"),
            cause: Id::NIL,
            kind: "salt-pan".into(),
            layer: "lakes".into(),
            geometry: rectangle(Bounds(280_000., 235_000., 320_000., 265_000.)),
            attributes: Default::default(),
            subject: Default::default(),
        }],
        ..Default::default()
    }
}
/// A craft's landscape of `kind` over `area`.
fn holding(kind: LandscapeKind, area: Bounds) -> CraftProduct {
    CraftProduct {
        landscapes: vec![Landscape {
            id: Id::v5(Id::NIL, format!("{kind:?}").as_bytes()),
            source: Id::NIL,
            carrier: Id::NIL,
            kind,
            geometry: rectangle(area),
            strength: 1.,
            reach_m: 30_000.,
        }],
        ..Default::default()
    }
}
/// The ground falls eastward.
fn salted(k: &NativeGeos, rain: f64, with_fire: bool) -> CraftProduct {
    let d = domain(k, move |p| site(p, 900. - p[0] * 0.002, climate(rain)));
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let water = pan();
    let fire = holding(
        LandscapeKind::ActiveVein,
        Bounds(285_000., 240_000., 315_000., 260_000.),
    );
    let inputs = Inputs {
        water: &water,
        wind: &|_| Some([0., 1.]),
        fire: with_fire.then_some(&fire),
        pressure: None,
    };
    crust(&g, &inputs, &CraftControls::default()).unwrap()
}
fn covers(k: &NativeGeos, out: &CraftProduct, kind: LandscapeKind, p: Point) -> bool {
    out.landscapes
        .iter()
        .filter(|s| s.kind == kind)
        .any(|s| k.covers_points(&s.geometry, &[Position::XY(p)]).unwrap()[0])
}

/// A dry pan crusts, its driest core turns to glass, its brine seeps downslope and not
/// up, and its dust lies downwind.
#[test]
fn a_dry_pan_crusts_seeps_downslope_and_blows_downwind() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = salted(&k, 200., false);
    assert!(covers(&k, &out, LandscapeKind::SaltPan, PAN_AT));
    assert!(covers(&k, &out, LandscapeKind::GlassFlat, PAN_AT));
    let east = [PAN_AT[0] + 40_000., PAN_AT[1]];
    let west = [PAN_AT[0] - 40_000., PAN_AT[1]];
    assert!(
        covers(&k, &out, LandscapeKind::BrineSeep, east),
        "no seep downslope"
    );
    assert!(
        !covers(&k, &out, LandscapeKind::BrineSeep, west),
        "seep upslope"
    );
    let dust: Vec<_> = out
        .landscapes
        .iter()
        .filter(|s| s.kind == LandscapeKind::BrineDust)
        .collect();
    assert!(!dust.is_empty(), "the crust blows downwind");
    let Bounds(_, s, _, n) = k.bounds(&dust[0].geometry).unwrap();
    assert!(
        0.5 * (s + n) > PAN_AT[1] + 20_000.,
        "dust lies north, downwind"
    );
}

/// Rain dissolves the crust and flushes the brine: a wet basin holds no pan, no glass and
/// no seep.
#[test]
fn rain_flushes_salt() {
    let k = NativeGeos::new(0.01).unwrap();
    let wet = salted(&k, 1_500., false);
    assert!(wet.landscapes.is_empty(), "{:?}", wet.landscapes);
}

/// A mass burial salts its ground and the slope below it into barrow heath; where
/// Aurora's charge holds the heath the dead are preserved, and nowhere else.
#[test]
fn a_mass_burial_leaves_barrow_heath_downslope_and_aurora_preserves_its_dead() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| site(p, 900. - p[0] * 0.002, climate(300.)));
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let burial = Practice {
        id: Id::v5(Id::NIL, b"siege"),
        evidence: Id::v5(Id::NIL, b"burials"),
        kind: PracticeKind::DeathSite,
        geometry: rectangle(Bounds(200_000., 190_000., 220_000., 210_000.)),
        reach_m: 20_000.,
        strength: 1.,
    };
    let aurora = holding(
        LandscapeKind::RimeGround,
        Bounds(200_000., 180_000., 260_000., 220_000.),
    );
    let burials = std::slice::from_ref(&burial);
    let plain = heath(&g, burials, None, &CraftControls::default()).unwrap();
    let held = heath(&g, burials, Some(&aurora), &CraftControls::default()).unwrap();
    let heaths: Vec<_> = plain
        .landscapes
        .iter()
        .filter(|s| s.kind == LandscapeKind::BarrowHeath)
        .collect();
    assert!(!heaths.is_empty(), "the burial salts its ground");
    let Bounds(w, _, e, _) = k.bounds(&heaths[0].geometry).unwrap();
    assert!(
        e - 220_000. > 1.5 * (200_000. - w).max(1.),
        "heath reaches {:.0} km downslope and {:.0} km upslope",
        (e - 220_000.) / 1e3,
        (200_000. - w) / 1e3
    );
    let preserved = |out: &CraftProduct| {
        out.meetings
            .iter()
            .any(|m| m.reaction == Reaction::PreservedDead)
    };
    assert!(preserved(&held) && !preserved(&plain));
}

/// Fire burns salt ground clean where it holds the pan: the pan's heart is no longer
/// salt, and the burning is recorded where it happened.
#[test]
fn fire_burns_salt_ground_clean() {
    let k = NativeGeos::new(0.01).unwrap();
    let (plain, burnt) = (salted(&k, 200., false), salted(&k, 200., true));
    assert!(covers(&k, &plain, LandscapeKind::SaltPan, PAN_AT));
    assert!(!covers(&k, &burnt, LandscapeKind::SaltPan, PAN_AT));
    assert!(burnt
        .meetings
        .iter()
        .any(|m| m.reaction == Reaction::BurntClean));
}

/// Barrow heath responds monotonically to `strength`, `extent`, death-site weight, and rain.
#[test]
fn barrow_heath_controls_and_rain_flush_move_outcome_predictably() {
    let k = NativeGeos::new(0.01).unwrap();
    let dry_d = domain(&k, |p| site(p, 900. - p[0] * 0.002, climate(300.)));
    let wet_d = domain(&k, |p| site(p, 900. - p[0] * 0.002, climate(1_500.)));
    let dry_g = Ground::new(&dry_d, 3, dry_d.spacing).unwrap();
    let wet_g = Ground::new(&wet_d, 3, wet_d.spacing).unwrap();
    let death = |strength: f64| Practice {
        id: Id::v5(Id::NIL, b"battle"),
        evidence: Id::v5(Id::NIL, b"fallen"),
        kind: PracticeKind::DeathSite,
        geometry: rectangle(Bounds(200_000., 190_000., 212_000., 202_000.)),
        reach_m: 12_000.,
        strength,
    };
    let off = heath(
        &dry_g,
        &[death(0.7)],
        None,
        &CraftControls {
            strength: 0.,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(off.landscapes.is_empty(), "strength 0 suppresses barrows");

    let wet = heath(&wet_g, &[death(0.7)], None, &CraftControls::default()).unwrap();
    assert!(
        wet.landscapes.is_empty(),
        "rain above BARROW_DISSOLVING_RAIN_MM flushes burial brine"
    );

    let area = |p: &CraftProduct| -> f64 {
        p.landscapes
            .iter()
            .filter(|s| s.kind == LandscapeKind::BarrowHeath)
            .map(|s| k.area(&s.geometry).unwrap())
            .sum()
    };
    let narrow = heath(
        &dry_g,
        &[death(0.7)],
        None,
        &CraftControls {
            extent: 0.5,
            ..Default::default()
        },
    )
    .unwrap();
    let wide = heath(
        &dry_g,
        &[death(0.7)],
        None,
        &CraftControls {
            extent: 1.5,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        area(&wide) > area(&narrow) * 1.2,
        "larger extent must widen barrow heath: wide={:.0} vs narrow={:.0}",
        area(&wide),
        area(&narrow)
    );

    let burial = heath(&dry_g, &[death(0.35)], None, &CraftControls::default()).unwrap();
    let battle = heath(&dry_g, &[death(0.70)], None, &CraftControls::default()).unwrap();
    assert!(
        area(&battle) > area(&burial),
        "battlefield brine must form a wider barrow heath than a burial ground"
    );
}
