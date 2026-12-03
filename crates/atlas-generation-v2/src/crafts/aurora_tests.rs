use super::*;
use crate::{
    crafts::testing::{domain, record, site},
    hydrology::{HydroClimate, Mesh},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, Bounds};

/// Colder northward, from 10 °C at the shore to -10 °C at the northern edge, with the
/// same sky supply everywhere.
fn climate(p: Point) -> HydroClimate {
    HydroClimate {
        temperature_c: 10. - p[1] / 20_000.,
        seasonal_range_c: 12.,
        rainfall_mm_year: 600.,
        aurora_potential: 0.5,
        ..Default::default()
    }
}
const CAP: Bounds = Bounds(100_000., 300_000., 250_000., 380_000.);
const SNOW: Bounds = Bounds(350_000., 300_000., 500_000., 380_000.);
const RELICT: Bounds = Bounds(100_000., 180_000., 500_000., 240_000.);
fn ice() -> IceGeography {
    IceGeography {
        records: vec![
            record("cap", "ice-cap", CAP),
            record("snow", "snowfield", SNOW),
            record("old ice", "relict-icefield", RELICT),
        ],
        ..Default::default()
    }
}
/// Fire's warmth beside the ice cap's eastern edge.
fn fire(m: &Mesh) -> CraftProduct {
    let at = [265_000., 340_000.];
    let warmth = m
        .points
        .iter()
        .map(|p| 3. * (-((p[0] - at[0]).hypot(p[1] - at[1]) / 25_000.).powi(2)).exp())
        .collect::<Vec<f64>>();
    CraftProduct {
        field: Some(CraftField {
            grid: m.grid(None),
            stock: warmth.iter().map(|&w| w as f32).collect(),
        }),
        landscapes: vec![Landscape {
            id: Id::v5(Id::NIL, b"vein"),
            source: Id::NIL,
            carrier: Id::NIL,
            kind: LandscapeKind::ActiveVein,
            geometry: rectangle(Bounds(250_000., 320_000., 280_000., 360_000.)),
            strength: 1.,
            reach_m: 25_000.,
        }],
        ..Default::default()
    }
}
fn charged(k: &NativeGeos, with_fire: bool) -> CraftProduct {
    let d = domain(k, |p| site(p, 400., climate(p)));
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let ice = ice();
    let fire = fire(&m);
    let inputs = Inputs {
        sources: &[],
        ice: &ice,
        fire: with_fire.then_some(&fire),
    };
    gather(&g, &inputs, &CraftControls::default()).unwrap()
}
fn mean(out: &CraftProduct, b: Bounds) -> f64 {
    let f = out.field.as_ref().unwrap();
    let mut sum = 0.;
    let mut n = 0.;
    let mut y = b.1 + 5_000.;
    while y < b.3 {
        let mut x = b.0 + 5_000.;
        while x < b.2 {
            sum += f.at([x, y]);
            n += 1.;
            x += 10_000.;
        }
        y += 10_000.;
    }
    sum / n
}

/// Thick ice holds the charge that thin ice lets drain, and the charge runs toward the
/// cold.
#[test]
fn thick_ice_holds_charge_and_charge_drains_toward_the_cold() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = charged(&k, false);
    let (cap, snow) = (mean(&out, CAP), mean(&out, SNOW));
    assert!(cap > 1.5 * snow, "ice cap {cap:.3}, snowfield {snow:.3}");
    let cold = mean(&out, Bounds(540_000., 330_000., 590_000., 390_000.));
    let warm = mean(&out, Bounds(540_000., 40_000., 590_000., 100_000.));
    assert!(
        cold > 2. * warm,
        "cold ground {cold:.3}, warm ground {warm:.3}"
    );
    assert!(out
        .landscapes
        .iter()
        .any(|s| s.kind == LandscapeKind::ChargedIce));
    assert!(out
        .changes
        .iter()
        .any(|x| matches!(x, WorldChange::PreserveIce { .. })));
    let air = out.air.as_ref().unwrap();
    assert!(air.grid.blend(&air.warming_c, [175_000., 340_000.]) < -0.3);
}

/// Where the charge falls away at the ice's edge a melt line runs, and the ground the
/// old ice left stays cold.
#[test]
fn a_melt_line_runs_at_the_ice_edge_and_old_ice_ground_stays_cold() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = charged(&k, false);
    assert!(out
        .landscapes
        .iter()
        .any(|s| s.kind == LandscapeKind::MeltLine));
    assert!(out
        .landscapes
        .iter()
        .any(|s| s.kind == LandscapeKind::RelictColdValley));
}

/// Fire's warmth beside charged ice cracks the ground between them; without Fire there
/// is no rim.
#[test]
fn fire_beside_charged_ice_cracks_a_rim() {
    let k = NativeGeos::new(0.01).unwrap();
    let rim = |out: &CraftProduct| {
        out.meetings
            .iter()
            .any(|m| m.reaction == Reaction::CrackedRim)
    };
    assert!(rim(&charged(&k, true)));
    assert!(!rim(&charged(&k, false)));
}
