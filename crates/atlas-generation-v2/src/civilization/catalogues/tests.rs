use super::{
    craft_slot,
    devotion::DevotionFacts,
    folk::{FolkKind, FolkOrigin},
    ways::{choose_building, choose_rite, compose_ways},
    PointGround,
};
use crate::{
    chance::Chance,
    civilization::{
        ancestries::Ancestry,
        peoples::{Building, Devotion, Pattern, Rite},
    },
    crafts::Craft,
    ecology::{Relief, Warmth, Wetness},
    forming::{self, Extent, Ground, Seed, Style, Swell},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Id};

#[test]
fn folk_tolerances_gate_unpeopled_and_match_ground() {
    let dwarf = FolkKind::of_ancestry(Ancestry::Dwarf);
    let elf = FolkKind::of_ancestry(Ancestry::Elf);
    let mountain = PointGround {
        relief: Relief::Mountain,
        height_m: 1_800.,
        woodland: 0.1,
        crafts: {
            let mut c = [0.; 7];
            c[craft_slot(Craft::Fire)] = 0.8;
            c
        },
        ..Default::default()
    };
    let forest = PointGround {
        relief: Relief::Plain,
        height_m: 150.,
        woodland: 0.9,
        moisture: 0.9,
        crafts: {
            let mut c = [0.; 7];
            c[craft_slot(Craft::Greenwood)] = 0.8;
            c
        },
        ..Default::default()
    };
    let danger = PointGround {
        hard_unpeopled: true,
        ..forest
    };
    assert!(dwarf.ground_favour(&mountain) > elf.ground_favour(&mountain));
    assert!(elf.ground_favour(&forest) > dwarf.ground_favour(&forest));
    assert_eq!(dwarf.ground_favour(&danger), 0.);
    assert_eq!(elf.ground_favour(&danger), 0.);
}

#[test]
fn emergent_folk_synthesizes_tolerances_for_extreme_niches() {
    let draw = Chance::for_seed(42, "emergent-test");
    let salt_basin = PointGround {
        wetness: Wetness::Arid,
        moisture: 0.05,
        mean_c: 26.,
        woodland: 0.02,
        crafts: {
            let mut c = [0.; 7];
            c[craft_slot(Craft::Salt)] = 0.85;
            c
        },
        ..Default::default()
    };
    let aurora_ice = PointGround {
        relief: Relief::Ice,
        warmth: Warmth::Polar,
        mean_c: -12.,
        winter_c: -24.,
        crafts: {
            let mut c = [0.; 7];
            c[craft_slot(Craft::Aurora)] = 0.85;
            c
        },
        ..Default::default()
    };
    let salt_folk = FolkKind::synthesize_emergent(&salt_basin, draw, 1.);
    let ice_folk = FolkKind::synthesize_emergent(&aurora_ice, draw, 2.);
    assert!(matches!(salt_folk.origin, FolkOrigin::Emergent { .. }));
    assert!(salt_folk.tolerates_arid);
    assert!(salt_folk.ground_favour(&salt_basin) > 0.);
    assert!(ice_folk.tolerates_polar);
    assert!(ice_folk.ground_favour(&aurora_ice) > 0.);
    // Standard human cannot enter polar ice.
    assert_eq!(
        FolkKind::of_ancestry(Ancestry::Human).ground_favour(&aurora_ice),
        0.
    );
    let ways = compose_ways(&salt_basin, &salt_folk, draw);
    assert!(ways.crafts.iter().any(|p| p.craft == Craft::Salt));
}

/// Mobile peoples draw khanates and clans, urban seafarers merchant rule, each by its
/// weight rather than always: a form drawn often in one setting is drawn rarely in another.
#[test]
fn governance_is_drawn_toward_the_forms_a_peoples_life_favours() {
    use super::ways::GovernanceGround;
    use crate::civilization::peoples::Governance;
    assert_eq!(atlas_catalogue::check_closed::<Governance>(), Ok(()));
    let tally = |ground: &GovernanceGround| {
        let mut n = [0usize; 6];
        for seed in 0..600 {
            let draw = Chance::for_seed(seed, "governance-test");
            n[Governance::choose(ground, draw) as usize] += 1;
        }
        n
    };
    let ground = |pattern, urbanism, seafaring| GovernanceGround {
        pattern,
        urbanism,
        seafaring,
        openness: 0.5,
        default: Governance::Kingship,
    };
    let mobile = tally(&ground(Pattern::Mobile, 0.04, 0.));
    let steppe = mobile[Governance::Khanate as usize] + mobile[Governance::Clans as usize];
    assert!(steppe > 360, "{mobile:?}");
    assert!(mobile[Governance::Merchants as usize] < 30, "{mobile:?}");
    let port = tally(&ground(Pattern::Urban, 0.45, 1.));
    assert!(
        port[Governance::Merchants as usize] > 3 * mobile[Governance::Merchants as usize].max(5),
        "{port:?} against {mobile:?}"
    );
    assert!(port[Governance::Khanate as usize] < 30, "{port:?}");
    // More than one form appears in each setting.
    assert!(mobile.iter().filter(|&&c| c > 0).count() >= 3, "{mobile:?}");
    assert!(port.iter().filter(|&&c| c > 0).count() >= 3, "{port:?}");
}

#[test]
fn catalogues_ground_building_rite_and_walk_vow_invariant() {
    let draw = Chance::for_seed(7, "ways-test");
    let dwarf = FolkKind::of_ancestry(Ancestry::Dwarf);
    let mtn = PointGround {
        height_m: 1_800.,
        woodland: 0.05,
        moisture: 0.65,
        ..Default::default()
    };
    assert_eq!(
        choose_building(&mtn, Pattern::Nucleated, 0., &dwarf, draw),
        Building::Stone
    );
    assert_eq!(
        choose_building(&mtn, Pattern::Mobile, 0., &dwarf, draw),
        Building::Hide
    );
    assert_eq!(
        choose_rite(
            &mtn,
            Pattern::Nucleated,
            &|c| if c == Craft::Salt { 0.7 } else { 0. },
            draw
        ),
        Rite::Salt
    );
    let walk = DevotionFacts::of(Devotion::Walk);
    for k in 0..20 {
        assert!(walk.draws_vow(draw, f64::from(k)));
    }
}

#[test]
fn form_by_seed_respects_per_seed_tolerances_and_leaves_unpeopled_empty() {
    let k = NativeGeos::new(0.01).unwrap();
    let area = rectangle(Bounds(0., 0., 600_000., 300_000.));
    let ground = Ground {
        area: &area,
        parts: &[],
    };
    // West half temperate, east half polar ice, middle strip dangerous.
    let style = Style {
        purpose: "seed-favour-test",
        seed: 9,
        mesh_m: 20_000.,
        detail: None,
        sample: &|p| Ok((p[0] >= 350_000., (280_000. ..320_000.).contains(&p[0]))),
        favour: &|&(_, danger)| if danger { 0. } else { 1. },
        toll: &|_, _| 0.,
        drag: None,
        seeds: vec![
            Seed {
                at: [100_000., 150_000.],
                cause: Some(Id::from_name("temperate-folk")),
                km2: 200_000.,
                reach_m: 500_000.,
            },
            Seed {
                at: [480_000., 150_000.],
                cause: Some(Id::from_name("polar-folk")),
                km2: 80_000.,
                reach_m: 500_000.,
            },
        ],
        scattered: None,
        extent: Extent::Budget,
        pace: Swell {
            strength: 0.,
            scale_m: 0.,
        },
        warp: Swell {
            strength: 0.,
            scale_m: 0.,
        },
    };
    let places = forming::form_by_seed(&k, &ground, &style, &|si, &(polar, _)| {
        if si == 0 && polar {
            0.
        } else {
            1.
        }
    })
    .unwrap();
    assert_eq!(places.len(), 2);
    // Temperate folk (seed 0) must stay west of the dangerous strip / polar ice.
    let west = places
        .iter()
        .find(|p| p.cause == Some(Id::from_name("temperate-folk")))
        .unwrap();
    let wb = k.bounds(&west.geometry).unwrap();
    assert!(
        wb.2 <= 300_000.,
        "temperate folk crossed into danger/polar: max x = {}",
        wb.2
    );
}
