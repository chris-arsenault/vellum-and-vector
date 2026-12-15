use super::*;
use crate::{
    crafts::testing::{domain, record, site},
    hydrology::HydroClimate,
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds};
use atlas_spatial::geometry::NativeGeos;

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
const SNOW: Bounds = Bounds(350_000., 200_000., 500_000., 260_000.);
const RELICT: Bounds = Bounds(100_000., 100_000., 300_000., 160_000.);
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
/// Fire's warm ground reaching onto the ice cap's eastern edge.
fn fire() -> CraftProduct {
    CraftProduct {
        landscapes: vec![Landscape {
            id: Id::v5(Id::NIL, b"vein"),
            source: Id::NIL,
            carrier: Id::NIL,
            kind: LandscapeKind::ActiveVein,
            geometry: rectangle(Bounds(230_000., 320_000., 280_000., 360_000.)),
            strength: 1.,
            reach_m: 25_000.,
        }],
        ..Default::default()
    }
}
fn charged(k: &NativeGeos, with_fire: bool) -> CraftProduct {
    let d = domain(k, |p| site(p, 400., climate(p)));
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let ice = ice();
    let fire = fire();
    let inputs = Inputs {
        sources: &[],
        ice: &ice,
        fire: with_fire.then_some(&fire),
        wind: None,
    };
    gather(&g, &inputs, &CraftControls::default()).unwrap()
}
fn of(out: &CraftProduct, kind: LandscapeKind) -> Vec<&Landscape> {
    out.landscapes.iter().filter(|s| s.kind == kind).collect()
}

/// Thick ice holds the charge that thin ice lets go: the cap is charged ice that outlasts
/// its climate and cools the air; the snowfield is not, and what it lets go rimes the
/// colder ground north of it rather than the warmer ground south.
#[test]
fn thick_ice_holds_charge_and_thin_ice_drains_toward_the_cold() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = charged(&k, false);
    let ice = of(&out, LandscapeKind::ChargedIce);
    assert_eq!(ice.len(), 1, "only the cap is charged ice");
    assert_eq!(ice[0].carrier, record("cap", "ice-cap", CAP).id);
    assert!(ice[0].air().0 < -0.3, "charged ice cools the air");
    assert!(out
        .changes
        .iter()
        .any(|x| matches!(x, WorldChange::PreserveIce { .. })));
    let rime = of(&out, LandscapeKind::RimeGround);
    let off_snow = rime
        .iter()
        .find(|s| s.carrier == record("snow", "snowfield", SNOW).id)
        .expect("the snowfield's drained charge rimes the ground");
    let side = |b: Bounds| {
        k.overlay(&off_snow.geometry, &rectangle(b), Overlay::Intersection)
            .unwrap()
            .map_or(0., |g| k.area(&g).unwrap())
    };
    let (north, south) = (
        side(Bounds(300_000., 260_000., 550_000., 400_000.)),
        side(Bounds(300_000., 20_000., 550_000., 200_000.)),
    );
    assert!(
        north > 4. * south,
        "rime {:.0} km² north, {:.0} km² south",
        north / 1e6,
        south / 1e6
    );
}

/// Where the charge falls away at the ice's edge a melt line runs, outside the ice, and
/// the ground the old ice left stays cold.
#[test]
fn a_melt_line_runs_outside_the_ice_edge_and_old_ice_ground_stays_cold() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = charged(&k, false);
    let line = of(&out, LandscapeKind::MeltLine);
    assert!(!line.is_empty(), "no melt line");
    let inside = k
        .overlay(&line[0].geometry, &rectangle(CAP), Overlay::Intersection)
        .unwrap()
        .map_or(0., |g| k.area(&g).unwrap());
    assert!(inside < 0.05 * k.area(&line[0].geometry).unwrap());
    assert!(!of(&out, LandscapeKind::RelictColdValley).is_empty());
}

/// Fire's warm ground over charged ice cracks the ground they share; without Fire there
/// is no rim.
#[test]
fn fire_over_charged_ice_cracks_a_rim() {
    let k = NativeGeos::new(0.01).unwrap();
    let rim = |out: &CraftProduct| {
        out.meetings
            .iter()
            .any(|m| m.reaction == Reaction::CrackedRim)
    };
    assert!(rim(&charged(&k, true)));
    assert!(!rim(&charged(&k, false)));
}

#[test]
fn mixed_dimension_snapped_ice_and_protection_overlays_never_fail() {
    use atlas_map::Position;
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| site(p, 400., climate(p)));
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let mut mixed_ice = ice();
    let sliver = Geometry::LineString {
        coordinates: vec![
            Position::XY([250_000., 300_000.]),
            Position::XY([260_000., 300_000.]),
        ],
    };
    let speck = Geometry::Point {
        coordinates: Position::XY([255_000., 305_000.]),
    };
    mixed_ice.records[0].geometry = Geometry::GeometryCollection {
        geometries: vec![rectangle(CAP), sliver.clone(), speck.clone()],
    };
    mixed_ice.records[2].geometry = Geometry::GeometryCollection {
        geometries: vec![rectangle(RELICT), sliver.clone()],
    };
    let mut controls = CraftControls::default();
    controls.protected.push(Geometry::GeometryCollection {
        geometries: vec![
            rectangle(Bounds(120_000., 310_000., 160_000., 340_000.)),
            sliver,
            speck,
        ],
    });
    let fire = fire();
    let inputs = Inputs {
        sources: &[],
        ice: &mixed_ice,
        fire: Some(&fire),
        wind: None,
    };
    let mut out = gather(&g, &inputs, &controls).expect("mixed-dimension ice overlay succeeds");
    out.protect(&k, &controls)
        .expect("mixed-dimension protection mask succeeds");
    assert!(!of(&out, LandscapeKind::ChargedIce).is_empty());
}
