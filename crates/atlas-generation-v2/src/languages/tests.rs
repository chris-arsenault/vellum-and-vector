use super::*;
use crate::{
    crafts::testing::{domain, site, SHORE},
    hydrology::{HydroClimate, Mesh},
};
use atlas_gis::geometry::NativeGeos;

fn mild() -> HydroClimate {
    HydroClimate {
        temperature_c: 14.,
        seasonal_range_c: 10.,
        rainfall_mm_year: 800.,
        ..Default::default()
    }
}
/// A mild lowland with a high ridge running north and south 380 km along it.
fn ground(p: Point) -> Site {
    let ridge = (p[0] - 380_000.).abs() < 25_000.;
    site(p, if ridge { 3_000. } else { 150. }, mild())
}
/// A mild lowland with a highland block standing out of it east of the middle.
fn plain_with_highland(p: Point) -> Site {
    let high = (360_000. ..=540_000.).contains(&p[0]) && (100_000. ..=340_000.).contains(&p[1]);
    site(p, if high { 2_500. } else { 150. }, mild())
}
/// A mild lowland cut north to south by a strait 40 km wide.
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
/// Run `test` on the 600 × 400 km test world with `at` for its ground.
fn on(at: fn(Point) -> Site, test: impl FnOnce(&Lattice<'_, '_>)) {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, at);
    let m = Mesh::sample(&d, 3).unwrap();
    let g = Ground {
        d: &d,
        m: &m,
        seed: 3,
    };
    test(&Lattice::new(&g));
}
fn family(l: &Lattice<'_, '_>, home: usize, culture: &str) -> Family {
    Family {
        id: l.g.d.id("language family", home),
        homeland: l.g.m.points[home],
        voice: Voice {
            culture: culture.into(),
            seed: home as u64,
        },
        homeground: homeground(l, &vec![false; l.len()], home),
        expansion: None,
        kept: 1.,
    }
}
/// The share of the land the most widely spoken family holds.
fn largest_share(f: &LanguageFamilies) -> f64 {
    let land: Vec<u16> = f.ground.iter().flatten().copied().collect();
    let most = (0..f.families.len() as u16)
        .map(|k| land.iter().filter(|&&g| g == k).count())
        .max()
        .unwrap_or(0);
    most as f64 / land.len().max(1) as f64
}

/// Speech crosses lowland readily and a ridge slowly: between homelands at 150 and
/// 450 km, the border lies at the ridge, not half way between them.
#[test]
fn speech_spreads_over_lowland_and_stops_at_a_ridge() {
    on(ground, |l| {
        let homes = [
            l.station([150_000., 200_000.]).unwrap(),
            l.station([450_000., 200_000.]).unwrap(),
        ];
        let first = settle(l, &vec![false; l.len()], &homes);
        let at = |x: f64| first[l.station([x, 200_000.]).unwrap()];
        // Beyond the half-way point, but short of the ridge: the western speech got there.
        assert_eq!(
            at(340_000.),
            Some(0),
            "the eastern speech crossed the ridge first"
        );
        assert_eq!(at(450_000.), Some(1));
        let voices = voices(l, &first, 2, 3);
        assert_ne!(
            voices[0].culture, voices[1].culture,
            "neighbouring families sound alike"
        );
    });
}

/// A river carries speech along it: a western speech whose river runs east from its
/// homeland part of the way holds more of the ground between two homelands along that
/// river than it does without it.
#[test]
fn a_river_carries_speech_further() {
    on(flat, |l| {
        let homes = [
            l.station([100_000., 200_000.]).unwrap(),
            l.station([500_000., 200_000.]).unwrap(),
        ];
        let mut river = vec![false; l.len()];
        for x in (100_000..340_000).step_by(5_000) {
            if let Some(i) = l.station([f64::from(x), 200_000.]) {
                river[i] = true;
            }
        }
        let western = |rivers: &[bool]| {
            let first = settle(l, rivers, &homes);
            (0..60)
                .filter_map(|c| l.station([5_000. + 10_000. * f64::from(c), 200_000.]))
                .filter(|&i| first[i] == Some(0))
                .count()
        };
        let without = western(&vec![false; l.len()]);
        let with = western(&river);
        assert!(
            with >= without + 2,
            "with the river the west holds {with} stations along it, without {without}"
        );
    });
}

/// More diversity makes more, smaller families, and the count rule is kept beside them.
#[test]
fn more_diversity_makes_more_families() {
    on(flat, |l| {
        let count = |diversity: f64| {
            let f = LanguageFamilies::spread(
                l.g,
                &WaterNetwork::default(),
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
    });
}

/// A world's families cover its land, and each place reads the family that reached it.
#[test]
fn families_cover_the_land_and_answer_where_they_are_spoken() {
    on(ground, |l| {
        let families = LanguageFamilies::spread(
            l.g,
            &WaterNetwork::default(),
            &LanguageControls {
                diversity: 6.,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            families.families.len() >= 2,
            "{} families",
            families.families.len()
        );
        assert!(families.at([200_000., 200_000.]).is_some());
        assert!(families.branch_at([200_000., 200_000.]).is_some());
        // The sea takes the family of its nearest shore.
        let shore = families.at([200_000., SHORE + 5_000.]).map(|f| f.id);
        assert!(shore.is_some());
        assert_eq!(families.at([200_000., 5_000.]).map(|f| f.id), shore);
    });
}

/// An expansion over open plain flows round a highland block: the older speech, whose
/// homeland on the plain falls, survives in the highland as a relict pocket sheltered
/// by its heights. The expansion keeps whose speech it overran, and the land keeps its
/// oldest speech beneath the expansion.
#[test]
fn an_expansion_flows_round_a_highland_where_the_older_speech_survives() {
    on(plain_with_highland, |l| {
        let homes = [
            l.station([100_000., 220_000.]).unwrap(),
            l.station([575_000., 220_000.]).unwrap(),
        ];
        let rivers = vec![false; l.len()];
        let oldest = settle(l, &rivers, &homes);
        let block = l.station([500_000., 220_000.]).unwrap();
        assert_eq!(
            oldest[block],
            Some(1),
            "the eastern speech first held the highland's east"
        );
        let mut families = vec![family(l, homes[0], "costa"), family(l, homes[1], "fjords")];
        let mut ground = oldest.clone();
        history::overrun(l, &rivers, &mut ground, &mut families, &[0], 1_000_000.);
        assert_eq!(
            ground[homes[1]],
            Some(0),
            "the eastern homeland fell to the expansion"
        );
        assert_eq!(
            oldest[homes[1]],
            Some(1),
            "the oldest speech is kept beneath it"
        );
        assert_eq!(ground[block], Some(1), "the highland held out");
        let expansion = families[0].expansion.as_ref().unwrap();
        assert_eq!(expansion.overran[0].family, families[1].id);
        assert!(families[1].kept < 0.9, "kept {}", families[1].kept);
        // About one branch for every 100,000 km² of a family's land.
        let (branches, speech) = branches::part(l, &rivers, &ground, &oldest, &families, 1e11);
        let held = &branches[speech[block].unwrap() as usize];
        assert_eq!(held.family, 1);
        assert_eq!(
            held.cause,
            BranchCause::Relict {
                refuge: Refuge::Highland
            }
        );
    });
}

/// A strait parts a family: ground beyond it, far in travel from the homeland, speaks a
/// branch of its own, set apart by the sea; the homeland's side speaks the core.
#[test]
fn a_strait_parts_a_family_into_branches() {
    on(lowland_with_strait, |l| {
        let homes = [l.station([100_000., 200_000.]).unwrap()];
        let rivers = vec![false; l.len()];
        let ground = settle(l, &rivers, &homes);
        let beyond = l.station([560_000., 200_000.]).unwrap();
        assert_eq!(ground[beyond], Some(0), "the speech crossed the strait");
        let families = vec![family(l, homes[0], "isles")];
        let (branches, speech) = branches::part(l, &rivers, &ground, &ground, &families, 1e11);
        let at = |i: usize| &branches[speech[i].unwrap() as usize];
        assert_eq!(at(homes[0]).cause, BranchCause::Core);
        assert_eq!(at(beyond).cause, BranchCause::AcrossSea);
        assert_ne!(at(beyond).voice.seed, at(homes[0]).voice.seed);
    });
}

/// More expansions leave more of the land to the most widely spoken family.
#[test]
fn expansions_widen_the_largest_family() {
    on(flat, |l| {
        let share = |expansions: u32| {
            largest_share(
                &LanguageFamilies::spread(
                    l.g,
                    &WaterNetwork::default(),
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
            one > none + 0.1,
            "largest share {none} without expansion, {one} with one"
        );
    });
}
