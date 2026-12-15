use super::*;
use crate::{
    crafts::testing::{domain, record, site},
    hydrology::{HydroClimate, HydroFeature, Outlet, OutletKind, Reach},
};
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds};
use atlas_spatial::geometry::NativeGeos;

/// Wet west of the middle, dry east of it.
fn climate(p: Point) -> HydroClimate {
    HydroClimate {
        temperature_c: 14.,
        seasonal_range_c: 12.,
        rainfall_mm_year: if p[0] < 300_000. { 1_400. } else { 250. },
        ..Default::default()
    }
}
/// Deep, well-drained soil, a fen of poorly drained ground in the west, and bare rock
/// along the middle.
fn soil(p: Point) -> Result<Option<Soil>, String> {
    let rock = (290_000.0..310_000.).contains(&p[0]);
    let fen = (90_000.0..160_000.).contains(&p[0]) && (200_000.0..320_000.).contains(&p[1]);
    Ok(Some(Soil {
        kind: if rock {
            SoilKind::Bare
        } else {
            SoilKind::Residual
        },
        position: crate::ecology::SlopePosition::Slope,
        water: crate::ecology::WaterSource::None,
        fertility: 0.6,
        depth_m: if rock { 0. } else { 1.5 },
        drainage: if fen { 0.15 } else { 0.6 },
        salinity: 0.,
        texture: 0.5,
        retention: 0.5,
        flooding: 0.,
        organic: 0.3,
        decomposition: 0.5,
        anaerobic: 0.,
        leached: 0.,
    }))
}
const WEST_SPRING: Point = [200_000., 250_000.];
const EAST_SPRING: Point = [450_000., 250_000.];
const CAP: Bounds = Bounds(200_000., 330_000., 260_000., 390_000.);
fn spring(at: Point) -> HydroFeature {
    HydroFeature {
        kind: "spring".into(),
        layer: "rivers".into(),
        ..record(
            &format!("spring {}", at[0]),
            "spring",
            Bounds(
                at[0] - 2_000.,
                at[1] - 2_000.,
                at[0] + 2_000.,
                at[1] + 2_000.,
            ),
        )
    }
}
/// Springs on either side, and a perennial river running from the dry spring to the sea.
fn water() -> WaterNetwork {
    let id = Id::v5(Id::NIL, b"desert river");
    WaterNetwork {
        landforms: vec![spring(WEST_SPRING), spring(EAST_SPRING)],
        reaches: vec![Reach {
            id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id,
                kind: OutletKind::Ocean,
                position: [560_000., 25_000.],
            },
            geometry: Geometry::LineString {
                coordinates: vec![
                    atlas_map::Position::XY(EAST_SPRING),
                    atlas_map::Position::XY([500_000., 140_000.]),
                    atlas_map::Position::XY([560_000., 25_000.]),
                ],
            },
            contributing_area_m2: 1e10,
            runoff_m3_s: 40.,
            perennial: true,
            width_m: 30.,
            depth_m: 1.5,
            stages_m: [400., 0.],
            slope: 0.002,
            metric: false,
        }],
        ..Default::default()
    }
}
/// Salt's brine soaking the western forest.
fn salt() -> CraftProduct {
    CraftProduct {
        landscapes: vec![Landscape {
            id: Id::v5(Id::NIL, b"seep"),
            source: Id::NIL,
            carrier: Id::NIL,
            kind: LandscapeKind::BrineSeep,
            geometry: rectangle(Bounds(130_000., 100_000., 170_000., 140_000.)),
            strength: 0.6,
            reach_m: 30_000.,
        }],
        ..Default::default()
    }
}
fn grown(k: &NativeGeos, with_salt: bool) -> CraftProduct {
    let d = domain(k, |p| site(p, 300., climate(p)));
    let g = Ground::new(&d, 3, d.spacing).unwrap();
    let water = water();
    let ice = IceGeography {
        records: vec![record("cap", "ice-cap", CAP)],
        ..Default::default()
    };
    let salt = salt();
    // The land in four places: the wet forest, its fen, the rock and the dry east.
    let place = |name: &str, b: Bounds| (Id::v5(Id::NIL, name.as_bytes()), rectangle(b));
    let grounds = [
        place("forest", Bounds(0., 20_000., 290_000., 200_000.)),
        place("fen", Bounds(90_000., 200_000., 160_000., 320_000.)),
        place("rock", Bounds(290_000., 20_000., 310_000., 400_000.)),
        place("desert", Bounds(310_000., 20_000., 600_000., 400_000.)),
    ];
    let inputs = Inputs {
        water: &water,
        ice: &ice,
        soil: &soil,
        grounds: &grounds,
        fire: None,
        aurora: None,
        pressure: None,
        salt: with_salt.then_some(&salt),
    };
    grow(&g, &inputs, &CraftControls::default()).unwrap()
}
fn living(k: &NativeGeos, out: &CraftProduct, p: Point) -> bool {
    out.landscapes.iter().any(|s| {
        k.covers_points(&s.geometry, &[atlas_map::Position::XY(p)])
            .unwrap()[0]
    })
}

/// Greenwood spreads through ground that roots it and stops at bare rock and ice.
#[test]
fn greenwood_crosses_rooting_ground_and_stops_at_rock_and_ice() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = grown(&k, false);
    assert!(
        living(&k, &out, [270_000., 250_000.]),
        "nothing lives west of the rock"
    );
    assert!(
        !living(&k, &out, [330_000., 250_000.]),
        "it crossed the rock"
    );
    assert!(
        !living(&k, &out, [230_000., 360_000.]),
        "it lives under the ice"
    );
}

/// The ground decides: deep wet soil grows Deepwood, poorly drained ground fen, a spring
/// in dry country a well meadow, and a perennial river an oasis chain.
#[test]
fn the_ground_decides_what_greenwood_grows() {
    let k = NativeGeos::new(0.01).unwrap();
    let out = grown(&k, false);
    let has = |kind| out.landscapes.iter().any(|s| s.kind == kind);
    assert!(has(LandscapeKind::Deepwood), "no Deepwood");
    assert!(has(LandscapeKind::WendingFen), "no fen");
    assert!(has(LandscapeKind::WellMeadow), "no well meadow");
    assert!(has(LandscapeKind::OasisChain), "no oasis chain");
    assert!(out
        .changes
        .iter()
        .any(|x| matches!(x, WorldChange::RootedBanks { .. })));
}

/// Where Salt's brine soaks Greenwood's forest the trees die; without Salt they do not.
#[test]
fn salt_kills_greenwood_trees_from_below() {
    let k = NativeGeos::new(0.01).unwrap();
    let dying = |out: &CraftProduct| {
        out.meetings
            .iter()
            .any(|m| m.reaction == Reaction::DyingTrees)
    };
    assert!(dying(&grown(&k, true)));
    assert!(!dying(&grown(&k, false)));
}
