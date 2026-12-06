use super::catena::{catena_of, Setting};
use super::*;

/// Air with this rain, and evaporative demand `drying` times it.
fn air(annual_mm: f64, drying: f64) -> Atmosphere {
    Atmosphere {
        mean_c: 12.,
        seasonal_range_c: 14.,
        annual_mm,
        demand_mm: annual_mm * drying,
        seasonal_contrast: 0.2,
        ..Default::default()
    }
}
/// A place rising from `low` to `high` metres, each of its five levels an equal share of
/// its ground at its fifth of the height, with the slopes given, on `rock`.
fn place(air: Atmosphere, low: f64, high: f64, slopes: [f64; 5], rock: Rock) -> Conditions {
    let mut c = Conditions {
        air,
        low_m: low,
        high_m: high,
        height_m: (low + high) / 2.,
        rock: Some(rock),
        half_width_m: 30_000.,
        ..Default::default()
    };
    for (n, level) in c.catena.iter_mut().enumerate() {
        *level = Level {
            share: 0.2,
            height_m: low + (high - low) * (n as f64 + 0.5) / 5.,
            slope: slopes[n],
            air,
        };
    }
    c.slope = slopes.iter().sum::<f64>() / 5.;
    c
}
fn region() -> Setting {
    Setting {
        body: None,
        river: false,
        loess_m: None,
    }
}
fn soils(c: &Conditions, s: &Setting, controls: &SoilControls) -> [Soil; 5] {
    let catena = catena_of(c, s, controls);
    std::array::from_fn(|n| catena.levels[n].expect("every level holds ground"))
}
const HILLS: [f64; 5] = [0.01, 0.06, 0.15, 0.2, 0.12];

/// Up a hill region's catena: deep gathered soil at the foot, thin soil on the crest;
/// the crest is a crest and the foot a footslope.
#[test]
fn a_catena_thins_at_its_crest_and_gathers_at_its_foot() {
    let c = place(air(900., 0.9), 100., 600., HILLS, Rock::Strata);
    let s = soils(&c, &region(), &SoilControls::default());
    assert_eq!(s[4].position, SlopePosition::Crest, "{s:?}");
    assert_eq!(s[1].position, SlopePosition::Footslope, "{s:?}");
    assert!(s[4].depth_m < s[1].depth_m, "{s:?}");
    assert!(s[1].productivity() > s[4].productivity(), "{s:?}");
}
/// A river's plain floods on its floor and lays alluvium there; the same ground beside
/// no river does not flood.
#[test]
fn a_river_plain_floods_on_its_floor() {
    let c = place(air(900., 0.9), 50., 52., [0.001; 5], Rock::Strata);
    let plain = soils(
        &c,
        &Setting {
            body: Some(BodyKind::RiverPlain),
            river: true,
            loess_m: None,
        },
        &SoilControls::default(),
    );
    let dry = soils(&c, &region(), &SoilControls::default());
    assert!(plain[0].flooding > 0.3, "{plain:?}");
    assert_eq!(plain[0].position, SlopePosition::Floodplain, "{plain:?}");
    assert!(dry[0].flooding < plain[0].flooding, "{dry:?}");
}
/// In dry country a closed place's floor gathers salt; its slopes stay fresh.
#[test]
fn salt_gathers_on_a_dry_closed_floor_not_on_its_slopes() {
    let mut c = place(air(150., 3.), 0., 300., HILLS, Rock::Strata);
    c.closed = true;
    let s = soils(&c, &region(), &SoilControls::default());
    assert_eq!(s[0].kind, SoilKind::Saline, "{s:?}");
    assert!(
        s[3].salinity < 0.2 && s[3].salinity < s[0].salinity,
        "{s:?}"
    );
}
/// The rock beneath decides the soil where nothing was laid on it: basalt weathers to a
/// rich volcanic soil, granite under heavy rain to a washed podzol, and basalt's soil is
/// richer than granite's.
#[test]
fn the_rock_beneath_decides_the_soil_on_it() {
    let mild = air(900., 0.8);
    let on = |rock, a| {
        soils(
            &place(a, 100., 400., HILLS, rock),
            &region(),
            &Default::default(),
        )
    };
    let basalt = on(Rock::Basalt, mild);
    let granite = on(Rock::Granite, mild);
    assert_eq!(basalt[2].kind, SoilKind::Volcanic, "{basalt:?}");
    assert!(basalt[2].fertility > granite[2].fertility);
    assert_eq!(
        on(Rock::Granite, air(2_400., 0.3))[2].kind,
        SoilKind::Podzol
    );
}
/// A loess sheet blankets every level; without it the slopes stand on rock.
#[test]
fn loess_blankets_a_place_it_covers() {
    let c = place(air(600., 1.4), 100., 300., HILLS, Rock::Granite);
    let sheet = Setting {
        loess_m: Some(6.),
        ..region()
    };
    let under = soils(&c, &sheet, &Default::default());
    let bare = soils(&c, &region(), &Default::default());
    assert!(under.iter().all(|s| s.kind == SoilKind::Loess), "{under:?}");
    assert!(bare.iter().all(|s| s.kind != SoilKind::Loess), "{bare:?}");
    assert!(under[3].fertility > bare[3].fertility);
}
/// A lake holds no soil.
#[test]
fn a_lake_holds_no_soil() {
    let c = place(air(900., 0.9), 0., 1., [0.; 5], Rock::Strata);
    let catena = catena_of(
        &c,
        &Setting {
            body: Some(BodyKind::Lake),
            ..region()
        },
        &Default::default(),
    );
    assert!(catena.levels.iter().all(Option::is_none));
}
/// Each control moves its outcome: fertility raises what the ground yields, contrast
/// thins crest soils.
#[test]
fn soil_controls_move_their_outcomes() {
    let c = place(air(900., 0.9), 100., 600., HILLS, Rock::Strata);
    let with = |controls: SoilControls| soils(&c, &region(), &controls)[4];
    let poor = with(SoilControls {
        fertility: 0.2,
        ..Default::default()
    });
    let rich = with(SoilControls {
        fertility: 0.9,
        ..Default::default()
    });
    assert!(rich.fertility > poor.fertility);
    let soft = with(SoilControls {
        contrast: 0.1,
        ..Default::default()
    });
    let sharp = with(SoilControls {
        contrast: 1.,
        ..Default::default()
    });
    assert!(sharp.depth_m < soft.depth_m);
}
