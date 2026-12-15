use super::*;
use crate::{
    crafts::testing::{site, SHORE},
    hydrology::{HydroClimate, Outlet, OutletKind, Reach},
};
use atlas_catalogue::Closed;
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;

const FRAME: Bounds = Bounds(0., 0., 600_000., 400_000.);

fn mild() -> HydroClimate {
    HydroClimate {
        temperature_c: 14.,
        seasonal_range_c: 10.,
        rainfall_mm_year: 800.,
        ..Default::default()
    }
}

fn ridge_ground(p: Point) -> Site {
    let ridge = (p[0] - 380_000.).abs() < 25_000.;
    site(p, if ridge { 3_000. } else { 150. }, mild())
}

fn plain_with_highland(p: Point) -> Site {
    let high = (360_000. ..=540_000.).contains(&p[0]) && (100_000. ..=340_000.).contains(&p[1]);
    site(p, if high { 2_500. } else { 150. }, mild())
}

fn lowland_with_strait(p: Point) -> Site {
    let mut s = site(p, 150., mild());
    if (290_000. ..330_000.).contains(&p[0]) {
        s.height = -40.;
        s.coast = -((p[0] - 310_000.).abs() - 20_000.).abs().max(1.);
    }
    s
}

fn flat(p: Point) -> Site {
    site(p, 150., mild())
}

fn run_inputs<'a>(
    k: &'a NativeGeos,
    outline: &'a Geometry,
    land: Option<&'a Geometry>,
    water: &'a WaterNetwork,
    sample: &'a dyn Fn(Point) -> Result<Site, String>,
) -> LanguageInputs<'a> {
    LanguageInputs {
        kernel: k,
        frame: FRAME,
        wrap: None,
        outline,
        land,
        detail: None,
        lineage: Lineage::of_world(3),
        seed: 3,
        sample,
        water,
    }
}

fn largest_share(f: &LanguageFamilies) -> f64 {
    let total: f64 = f
        .current_extents
        .iter()
        .map(|e| e.area_km2)
        .sum::<f64>()
        .max(1.);
    let most = f
        .current_extents
        .iter()
        .map(|e| e.area_km2)
        .fold(0.0_f64, f64::max);
    most / total
}

#[test]
fn speech_spreads_over_lowland_and_stops_at_a_ridge() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let land = rectangle(Bounds(0., SHORE, 600_000., 400_000.));
    let water = WaterNetwork::default();
    let sample = |p| Ok(ridge_ground(p));
    let inputs = run_inputs(&k, &outline, Some(&land), &water, &sample);
    let env = LangEnv::new(&inputs).unwrap();
    let homes = vec![
        HomelandSeed {
            at: [150_000., 220_000.],
            homeground: Homeground {
                temperature_c: 14.,
                rainfall_mm: 800.,
                height_m: 150.,
                river: false,
            },
            coast: 100_000.,
        },
        HomelandSeed {
            at: [450_000., 220_000.],
            homeground: Homeground {
                temperature_c: 14.,
                rainfall_mm: 800.,
                height_m: 150.,
                river: false,
            },
            coast: 100_000.,
        },
    ];
    let spread = initial_spread(&env, &homes).unwrap();
    let (extents, neighbours) = (spread.extents, spread.neighbours);
    let lf = LanguageFamilies {
        families: homes
            .iter()
            .enumerate()
            .map(|(n, h)| Family {
                id: Id::from_name(&format!("fam-{n}")),
                homeland: h.at,
                voice: Voice::simple(BaseVoice::KEYS[n], n as u64),
                homeground: h.homeground,
                expansion: None,
                kept: 1.,
            })
            .collect(),
        frame: Some(FRAME),
        current_extents: extents.clone(),
        oldest_extents: extents,
        ..Default::default()
    };
    let lk = lf.lookup(&k).unwrap();
    assert_eq!(
        lk.at([335_000., 220_000.]).map(|f| f.id),
        Some(lf.families[0].id)
    );
    assert_eq!(
        lk.at([450_000., 220_000.]).map(|f| f.id),
        Some(lf.families[1].id)
    );
    let voices = assign_voices(&homes, &neighbours, 3);
    assert_ne!(voices[0].culture, voices[1].culture);
}

#[test]
fn a_river_carries_speech_further() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let land = rectangle(Bounds(0., SHORE, 600_000., 400_000.));
    let sample = |p| Ok(flat(p));
    let homes = vec![
        HomelandSeed {
            at: [100_000., 220_000.],
            homeground: Homeground {
                temperature_c: 14.,
                rainfall_mm: 800.,
                height_m: 150.,
                river: true,
            },
            coast: 100_000.,
        },
        HomelandSeed {
            at: [500_000., 220_000.],
            homeground: Homeground {
                temperature_c: 14.,
                rainfall_mm: 800.,
                height_m: 150.,
                river: false,
            },
            coast: 100_000.,
        },
    ];
    let east_river = WaterNetwork {
        reaches: vec![Reach {
            id: Id::from_name("east-river"),
            pinned: false,
            geometry: Geometry::LineString {
                coordinates: vec![
                    Position::XY([100_000., 220_000.]),
                    Position::XY([360_000., 220_000.]),
                ],
            },
            contributing_area_m2: 1e10,
            runoff_m3_s: 300.,
            width_m: 120.,
            depth_m: 3.0,
            stages_m: [2.0, 4.5],
            slope: 0.001,
            perennial: true,
            metric: false,
            downstream: None,
            outlet: Outlet {
                id: Id::from_name("east-river-out"),
                kind: OutletKind::Ocean,
                position: [360_000., 220_000.],
            },
        }],
        ..Default::default()
    };
    let west_area = |water: &WaterNetwork| {
        let inputs = run_inputs(&k, &outline, Some(&land), water, &sample);
        let env = LangEnv::new(&inputs).unwrap();
        let extents = initial_spread(&env, &homes).unwrap().extents;
        extents
            .iter()
            .find(|e| e.family == 0)
            .map_or(0., |e| e.area_km2)
    };
    let without = west_area(&WaterNetwork::default());
    let with = west_area(&east_river);
    assert!(
        with > without + 4_000.,
        "with river {with:.0} km², without {without:.0} km²"
    );
}

#[test]
fn more_diversity_makes_more_families() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let land = rectangle(Bounds(0., SHORE, 600_000., 400_000.));
    let water = WaterNetwork::default();
    let sample = |p| Ok(flat(p));
    let count = |diversity: f64| {
        let inputs = run_inputs(&k, &outline, Some(&land), &water, &sample);
        let f = LanguageFamilies::spread(
            &inputs,
            &LanguageControls {
                diversity,
                expansions: 0,
            },
        )
        .unwrap();
        assert!(f.families.len() as u32 <= f.wanted);
        f.families.len()
    };
    let (few, many) = (count(3.), count(12.));
    assert!(
        many >= few + 2,
        "{few} families at low diversity, {many} at high"
    );
}

#[test]
fn families_cover_the_land_and_answer_where_they_are_spoken() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let land = rectangle(Bounds(0., SHORE, 600_000., 400_000.));
    let water = WaterNetwork::default();
    let sample = |p| Ok(ridge_ground(p));
    let inputs = run_inputs(&k, &outline, Some(&land), &water, &sample);
    let families = LanguageFamilies::spread(
        &inputs,
        &LanguageControls {
            diversity: 6.,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(families.families.len() >= 2);
    let lk = families.lookup(&k).unwrap();
    assert!(lk.at([200_000., 220_000.]).is_some());
    assert!(lk.branch_at([200_000., 220_000.]).is_some());
    // Sea takes nearest shore's family.
    let shore = lk.at([200_000., SHORE + 5_000.]).map(|f| f.id);
    assert!(shore.is_some());
    assert_eq!(lk.at([200_000., 5_000.]).map(|f| f.id), shore);
}

#[test]
fn an_expansion_flows_round_a_highland_where_the_older_speech_survives() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let land = rectangle(Bounds(0., SHORE, 600_000., 400_000.));
    let water = WaterNetwork::default();
    let sample = |p| Ok(plain_with_highland(p));
    let inputs = run_inputs(&k, &outline, Some(&land), &water, &sample);
    let env = LangEnv::new(&inputs).unwrap();
    let homes = vec![
        HomelandSeed {
            at: [100_000., 220_000.],
            homeground: Homeground {
                temperature_c: 14.,
                rainfall_mm: 800.,
                height_m: 150.,
                river: false,
            },
            coast: 100_000.,
        },
        HomelandSeed {
            at: [575_000., 220_000.],
            homeground: Homeground {
                temperature_c: 14.,
                rainfall_mm: 800.,
                height_m: 150.,
                river: false,
            },
            coast: 100_000.,
        },
    ];
    let oldest = initial_spread(&env, &homes).unwrap().extents;
    let mut families: Vec<Family> = homes
        .iter()
        .enumerate()
        .map(|(n, h)| Family {
            id: Id::from_name(&format!("exp-fam-{n}")),
            homeland: h.at,
            voice: Voice::simple(BaseVoice::KEYS[n], n as u64),
            homeground: h.homeground,
            expansion: None,
            kept: 1.,
        })
        .collect();
    let mut current = oldest.clone();
    history::overrun(&env, &mut current, &mut families, &[0], 1_000_000.).unwrap();
    let (branches, branch_extents) =
        branches::part(&env, &current, &oldest, &families, 1e11).unwrap();
    let lf = LanguageFamilies {
        families,
        branches,
        frame: Some(FRAME),
        current_extents: current,
        oldest_extents: oldest,
        branch_extents,
        ..Default::default()
    };
    let lk = lf.lookup(&k).unwrap();
    assert_eq!(
        lk.at([575_000., 220_000.]).map(|f| f.id),
        Some(lf.families[0].id)
    );
    assert_eq!(
        lk.first_at([575_000., 220_000.]).map(|f| f.id),
        Some(lf.families[1].id)
    );
    assert_eq!(
        lk.at([460_000., 220_000.]).map(|f| f.id),
        Some(lf.families[1].id)
    );
    let held = lk.branch_at([460_000., 220_000.]).unwrap();
    assert_eq!(held.family, 1);
    assert_eq!(
        held.cause,
        BranchCause::Relict {
            refuge: Refuge::Highland
        }
    );
    assert!(held.voice.drift.is_some());
}

#[test]
fn a_strait_parts_a_family_into_branches() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let west = rectangle(Bounds(0., SHORE, 290_000., 400_000.));
    let east = rectangle(Bounds(330_000., SHORE, 600_000., 400_000.));
    let land = k.union_all(&[west, east]).unwrap().unwrap();
    let water = WaterNetwork::default();
    let sample = |p| Ok(lowland_with_strait(p));
    let inputs = run_inputs(&k, &outline, Some(&land), &water, &sample);
    let env = LangEnv::new(&inputs).unwrap();
    let homes = vec![HomelandSeed {
        at: [100_000., 220_000.],
        homeground: Homeground {
            temperature_c: 14.,
            rainfall_mm: 800.,
            height_m: 150.,
            river: false,
        },
        coast: 100_000.,
    }];
    let extents = initial_spread(&env, &homes).unwrap().extents;
    let families = vec![Family {
        id: Id::from_name("strait-fam"),
        homeland: homes[0].at,
        voice: Voice::simple(BaseVoice::Isles, 1),
        homeground: homes[0].homeground,
        expansion: None,
        kept: 1.,
    }];
    let (branches, branch_extents) =
        branches::part(&env, &extents, &extents, &families, 1e11).unwrap();
    let lf = LanguageFamilies {
        families,
        branches,
        frame: Some(FRAME),
        current_extents: extents.clone(),
        oldest_extents: extents,
        branch_extents,
        ..Default::default()
    };
    let lk = lf.lookup(&k).unwrap();
    let core = lk.branch_at([100_000., 220_000.]).unwrap();
    let beyond = lk.branch_at([520_000., 220_000.]).unwrap();
    assert_eq!(core.cause, BranchCause::Core);
    assert_eq!(beyond.cause, BranchCause::AcrossSea);
    assert!(core.voice.drift.is_none());
    assert!(beyond.voice.drift.is_some());
    assert_ne!(core.voice.seed, beyond.voice.seed);
}

#[test]
fn expansions_widen_the_largest_family() {
    let k = NativeGeos::new(0.01).unwrap();
    let outline = rectangle(FRAME);
    let land = rectangle(Bounds(0., SHORE, 600_000., 400_000.));
    let water = WaterNetwork::default();
    let sample = |p| Ok(flat(p));
    let share = |expansions: u32| {
        let inputs = run_inputs(&k, &outline, Some(&land), &water, &sample);
        largest_share(
            &LanguageFamilies::spread(
                &inputs,
                &LanguageControls {
                    diversity: 12.,
                    expansions,
                },
            )
            .unwrap(),
        )
    };
    let (none, one) = (share(0), share(1));
    assert!(
        one > none + 0.08,
        "largest share {none:.3} without expansion, {one:.3} with one"
    );
}
