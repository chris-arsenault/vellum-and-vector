use super::*;
use crate::{
    crafts::testing::{domain, site},
    hydrology::{HydroClimate, HydroFeature, Mesh},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds};

const PAN_AT: Point = [300_000., 250_000.];
/// Ground falling eastward, with the given rain.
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
        }],
        ..Default::default()
    }
}
fn fire(m: &Mesh) -> CraftProduct {
    let warmth: Vec<f32> = m
        .points
        .iter()
        .map(|p| {
            (2. * (-((p[0] - PAN_AT[0]).hypot(p[1] - PAN_AT[1]) / 30_000.).powi(2)).exp()) as f32
        })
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
            geometry: rectangle(Bounds(285_000., 240_000., 315_000., 260_000.)),
            strength: 1.,
            reach_m: 30_000.,
        }],
        ..Default::default()
    }
}
fn salted(k: &NativeGeos, rain: f64, with_fire: bool) -> CraftProduct {
    let d = domain(k, move |p| site(p, 900. - p[0] * 0.002, climate(rain)));
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let water = pan();
    let fire = fire(&m);
    let inputs = Inputs {
        water: &water,
        wind: &|_| Some([0., 1.]),
        fire: with_fire.then_some(&fire),
        pressure: None,
    };
    crust(&g, &inputs, &CraftControls::default()).unwrap()
}
fn brine(out: &CraftProduct, p: Point) -> f64 {
    out.field.as_ref().unwrap().at(p)
}

/// A dry pan crusts, its driest core turns to glass, its brine seeps downslope and its
/// dust lies downwind.
#[test]
fn a_dry_pan_crusts_seeps_downslope_and_blows_downwind() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = salted(&k, 200., false);
    let has = |kind| out.landscapes.iter().any(|s| s.kind == kind);
    assert!(has(LandscapeKind::SaltPan) && has(LandscapeKind::GlassFlat));
    let (east, west) = (
        brine(&out, [PAN_AT[0] + 40_000., PAN_AT[1]]),
        brine(&out, [PAN_AT[0] - 40_000., PAN_AT[1]]),
    );
    assert!(east > 2. * west, "downslope {east:.3}, upslope {west:.3}");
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

/// Rain flushes the brine: a wet basin holds far less, and no glass.
#[test]
fn rain_flushes_salt() {
    let k = NativeGeos::new(0.01).unwrap();
    let (dry, wet) = (salted(&k, 200., false), salted(&k, 1_500., false));
    let at = [PAN_AT[0] + 40_000., PAN_AT[1]];
    assert!(brine(&wet, at) < 0.5 * brine(&dry, at));
    assert!(!wet
        .landscapes
        .iter()
        .any(|s| s.kind == LandscapeKind::GlassFlat));
}

/// A mass burial salts its ground and the slope below it into barrow heath; where
/// Aurora's charge holds the heath the dead are preserved, and nowhere else.
#[test]
fn a_mass_burial_leaves_barrow_heath_downslope_and_aurora_preserves_its_dead() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| site(p, 900. - p[0] * 0.002, climate(300.)));
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let burial = Practice {
        id: Id::v5(Id::NIL, b"siege"),
        evidence: Id::v5(Id::NIL, b"burials"),
        kind: PracticeKind::DeathSite,
        geometry: rectangle(Bounds(200_000., 190_000., 220_000., 210_000.)),
        reach_m: 20_000.,
        strength: 1.,
    };
    // Aurora's charge stands over the heath, as Fire's warmth stands over the pan above.
    let mut aurora = fire(&m);
    aurora.field = Some(CraftField {
        grid: m.grid(None),
        stock: m
            .points
            .iter()
            .map(|p| {
                (0.3 * (-((p[0] - 220_000.).hypot(p[1] - 200_000.) / 40_000.).powi(2)).exp()) as f32
            })
            .collect(),
    });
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

/// Fire burns salt ground clean where it holds the pan.
#[test]
fn fire_burns_salt_ground_clean() {
    let k = NativeGeos::new(0.01).unwrap();
    let (plain, burnt) = (salted(&k, 200., false), salted(&k, 200., true));
    assert!(brine(&burnt, PAN_AT) < 0.5 * brine(&plain, PAN_AT));
    assert!(burnt
        .meetings
        .iter()
        .any(|m| m.reaction == Reaction::BurntClean));
}
