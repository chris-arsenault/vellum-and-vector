use super::*;
use crate::{
    crafts::testing::{domain, site},
    hydrology::{HydroClimate, Mesh},
};
use atlas_gis::geometry::NativeGeos;

/// A mild lowland with a high ridge running north and south 380 km along it.
fn ground(p: Point) -> crate::hydrology::Site {
    let ridge = (p[0] - 380_000.).abs() < 25_000.;
    site(
        p,
        if ridge { 3_000. } else { 150. },
        HydroClimate {
            temperature_c: 14.,
            seasonal_range_c: 10.,
            rainfall_mm_year: 800.,
            ..Default::default()
        },
    )
}

/// Speech crosses lowland readily and a ridge slowly: between homelands at 150 and
/// 450 km, the border lies at the ridge, not half way between them.
#[test]
fn speech_spreads_over_lowland_and_stops_at_a_ridge() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, ground);
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let l = Lattice::new(&g);
    let homes = [
        l.station([150_000., 200_000.]).unwrap(),
        l.station([450_000., 200_000.]).unwrap(),
    ];
    let first = settle(&l, &vec![false; l.len()], &homes);
    let at = |x: f64| first[l.station([x, 200_000.]).unwrap()];
    // Beyond the half-way point, but short of the ridge: the western speech got there.
    assert_eq!(
        at(340_000.),
        Some(0),
        "the eastern speech crossed the ridge first"
    );
    assert_eq!(at(450_000.), Some(1));
    let voices = voices(&l, &first, 2, 3);
    assert_ne!(
        voices[0].culture, voices[1].culture,
        "neighbouring families sound alike"
    );
}

/// A world's families cover its land, and each place reads the family that reached it.
#[test]
fn families_cover_the_land_and_answer_where_they_are_spoken() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, ground);
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    let families = LanguageFamilies::spread(
        &g,
        &WaterNetwork::default(),
        &LanguageControls { diversity: 6. },
    )
    .unwrap();
    assert!(
        families.families.len() >= 2,
        "{} families",
        families.families.len()
    );
    assert!(families.at([200_000., 200_000.]).is_some());
    // The sea takes the family of its nearest shore.
    let shore = families.at([200_000., 25_000.]).map(|f| f.id);
    assert!(shore.is_some());
    assert_eq!(families.at([200_000., 5_000.]).map(|f| f.id), shore);
}
