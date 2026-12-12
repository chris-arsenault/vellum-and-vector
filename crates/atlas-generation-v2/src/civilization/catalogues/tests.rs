use super::{
    folk::{FolkKind, FolkOrigin},
    ways::compose_ways,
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
use atlas_catalogue::Closed;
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
            c[Craft::Fire.ordinal()] = 0.8;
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
            c[Craft::Greenwood.ordinal()] = 0.8;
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
            c[Craft::Salt.ordinal()] = 0.85;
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
            c[Craft::Aurora.ordinal()] = 0.85;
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

/// Every civilization catalogue holds one item per key, in key order.
#[test]
fn civilization_catalogues_are_closed() {
    use crate::civilization::{affiliation::Form, catalogues::Living, livelihood::Good};
    use atlas_catalogue::check_closed;
    assert_eq!(check_closed::<Good>(), Ok(()));
    assert_eq!(check_closed::<Devotion>(), Ok(()));
    assert_eq!(check_closed::<Living>(), Ok(()));
    assert_eq!(check_closed::<Building>(), Ok(()));
    assert_eq!(check_closed::<Rite>(), Ok(()));
    assert_eq!(check_closed::<Ancestry>(), Ok(()));
    assert_eq!(check_closed::<Form>(), Ok(()));
    assert_eq!(check_closed::<crate::civilization::LandUse>(), Ok(()));
    assert_eq!(check_closed::<crate::civilization::PlaceKind>(), Ok(()));
    assert_eq!(check_closed::<super::places::GreatWork>(), Ok(()));
    for craft in Craft::ALL {
        assert_eq!(Devotion::of(craft).item().source_craft(), Some(craft));
    }
}

/// Mountain stone country draws stone building and a salt-practising people salt barrows,
/// each most of the time; a moving people on the same ground mostly takes to hide, and
/// the Walk's faithful always vow.
#[test]
fn building_and_rite_are_drawn_toward_their_ground() {
    use super::ways::{BuildingGround, RiteGround};
    let mtn = PointGround {
        height_m: 1_800.,
        woodland: 0.05,
        moisture: 0.65,
        ..Default::default()
    };
    let building = |pattern| BuildingGround {
        ground: &mtn,
        pattern,
        greenwood: 0.,
        alpine: true,
    };
    let rite = RiteGround {
        ground: &mtn,
        pattern: Pattern::Nucleated,
        salt: 0.7,
        aurora: 0.,
        fire: 0.,
    };
    let (mut stone, mut hide, mut salt) = (0, 0, 0);
    for seed in 0..400 {
        let draw = Chance::for_seed(seed, "ways-test");
        stone +=
            usize::from(Building::choose(&building(Pattern::Nucleated), draw) == Building::Stone);
        hide += usize::from(Building::choose(&building(Pattern::Mobile), draw) == Building::Hide);
        salt += usize::from(Rite::choose(&rite, draw) == Rite::Salt);
    }
    assert!(stone > 380, "stone {stone} of 400");
    assert!(hide > 220, "hide {hide} of 400");
    assert!(salt > 340, "salt {salt} of 400");
    let draw = Chance::for_seed(7, "ways-test");
    let walk = Devotion::Walk.item();
    for k in 0..20 {
        assert!(walk.draws_vow(draw, f64::from(k)));
    }
}

/// A people on strong craft ground keeps that craft's devotion; on open high ground with
/// no craft it draws the sky more often than in deep fertile woodland.
#[test]
fn devotion_follows_craft_then_open_ground() {
    let fire = PointGround {
        crafts: {
            let mut c = [0.; 7];
            c[Craft::Fire.ordinal()] = 0.6;
            c
        },
        ..Default::default()
    };
    let draw = Chance::for_seed(3, "devotion-test");
    assert_eq!(
        Devotion::choose_for_ground(&fire, draw, 1.),
        Devotion::Hearth
    );
    let high = PointGround {
        height_m: 1_500.,
        woodland: 0.,
        moisture: 0.2,
        ..Default::default()
    };
    let wood = PointGround {
        height_m: 100.,
        woodland: 0.95,
        moisture: 0.9,
        floodplain: 0.3,
        ..Default::default()
    };
    let sky = |g: &PointGround| {
        (0..400)
            .filter(|&k| Devotion::choose_for_ground(g, draw, f64::from(k)) == Devotion::Sky)
            .count()
    };
    assert!(
        sky(&high) > 2 * sky(&wood),
        "{} against {}",
        sky(&high),
        sky(&wood)
    );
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

#[test]
fn great_works_are_drawn_from_what_the_city_allows_by_their_weight() {
    use super::places::{GreatWork, WorkSite, GREAT_WORKS};
    use crate::civilization::{Settlement, SettlementRole};
    use atlas_catalogue::CatalogueItem;
    let mut town = Settlement::new(
        Id::v5(Id::NIL, b"port"),
        [0., 0.],
        rectangle(Bounds(-1_000., -1_000., 1_000., 1_000.)),
    );
    town.functions = vec![SettlementRole::Port];
    // A low-lying port on a river's plain: no court, no cliff, no shared lake.
    let site = WorkSite {
        town: &town,
        capital: false,
        stone: true,
        relief_m: 40.,
        lake: false,
        floodplain: true,
    };
    let mut n = [0usize; 13];
    for seed in 0..400 {
        let works =
            Chance::for_seed(seed, "great-work-test").items(&GREAT_WORKS, [10., 0.], &site, 2);
        assert_eq!(works.len(), 2);
        assert_ne!(works[0].key(), works[1].key());
        for w in works {
            n[w.key().ordinal()] += 1;
        }
    }
    for barred in [
        GreatWork::CourtPalace,
        GreatWork::CliffFace,
        GreatWork::LakeSanctuary,
        GreatWork::IceLibrary,
        GreatWork::TwoDoors,
    ] {
        assert_eq!(n[barred.ordinal()], 0, "{barred:?} drawn where barred");
    }
    let (cradle, walls) = (
        n[GreatWork::FleetCradle.ordinal()],
        n[GreatWork::CityWalls.ordinal()],
    );
    assert!(cradle > walls + 60, "fleet cradle {cradle}, walls {walls}");
    assert!(n[GreatWork::FloodStair.ordinal()] > 0);
}
