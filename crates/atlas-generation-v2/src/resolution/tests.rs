use super::*;
use crate::{
    forming::Edge,
    scale::{Quality, Scale, ScaleContext},
    spatial::Point,
    store::MemoryStore,
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TestDomain {
    power: f64,
}

fn test_scale(frame: Bounds, regional: bool) -> ScaleContext {
    ScaleContext::of(
        frame,
        Scale {
            quality: Quality::Standard,
            level: if regional { 2 } else { 0 },
            adaptive: None,
        },
        None,
        regional,
        None,
    )
}

#[test]
fn subject_set_persists_in_bytestore_and_slices_off_map_effect_and_body() {
    let volcano_id = Id::from_name("off-map-volcano");
    let summit = Geometry::Point {
        coordinates: Position::XY([-12_000., 0.]),
    };
    let apron = Geometry::Polygon {
        coordinates: vec![vec![
            Position::XY([-22_000., -10_000.]),
            Position::XY([-22_000., 10_000.]),
            Position::XY([4_000., 10_000.]),
            Position::XY([4_000., -10_000.]),
            Position::XY([-22_000., -10_000.]),
        ]],
    };
    let roles = RoleSet::default()
        .with_locus([-12_000., 0.], 1_000.)
        .with_body(Body::new(apron, 13_000.))
        .with_effect(Effect::new(
            EffectMedium::Heat,
            [-12_000., 0.],
            28_000.,
            0.9,
        ));
    let subject =
        Subject::new(volcano_id, "volcano", summit, TestDomain { power: 95. }).with_roles(roles);

    let store = std::sync::Arc::new(MemoryStore::default());
    let set = SubjectSet::from_subjects(vec![subject]);
    set.write_to(store.as_ref(), "test/volcanoes").unwrap();

    // The child window lies wholly east of the summit and of the apron, inside the reach of
    // the volcano's heat.
    let child_frame = Bounds(6_000., -5_000., 20_000., 5_000.);
    let sliced =
        SubjectSet::<TestDomain>::load_from(store, "test/volcanoes", Some(child_frame)).unwrap();
    assert_eq!(sliced.len(), 1);
    let captured = sliced.get(volcano_id).unwrap().unwrap();
    assert!(captured.roles.body.is_some());

    let k = NativeGeos::new(0.01).unwrap();
    let seen = Presences::gather([sliced.presences(FamilyKey::Volcanics).unwrap()]);
    let (source, heat) = seen
        .strongest(&k, EffectMedium::Heat, [8_000., 0.])
        .unwrap()
        .expect("heat reaches the child map from beyond its edge");
    assert_eq!(source, volcano_id);
    assert!(heat > 0.1);
    assert_eq!(
        seen.strongest(&k, EffectMedium::Spray, [8_000., 0.])
            .unwrap(),
        None
    );
}

/// Springs along a road: a family small enough to read in one screen, that fills in the whole
/// contract. A population's budget is in "flow"; a member's sizes grow with its share.
struct Springs {
    road: Geometry,
    /// The populations this map reports evidence for.
    evidence: Vec<Opening<TestDomain>>,
}

const SPRING_EXTENT_PER_FLOW: f64 = 40.;
const SPRING_RENOWN_PER_FLOW: f64 = 400.;
const SPRING_STATION_M: f64 = 250.;
/// A spring's two pools are each this share of it across, and known this share as far.
const SPRING_POOL_SHARE: f64 = 0.25;
/// A flow great enough that a spring of it is known across the sheet of the country.
const WELL_KNOWN_FLOW: f64 = 8.;

fn road() -> Geometry {
    Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([100_000., 0.])],
    }
}

fn spring_line(name: &str, budget: f64, concentration: f64) -> Opening<TestDomain> {
    Opening {
        id: Id::from_name(name),
        kind: "spring-line".into(),
        population: Population::new(road(), budget, 3_000.).with_character(concentration, 0.3),
        anchor: CarrierAnchor::Free,
        domain: TestDomain { power: budget },
    }
}

impl Family for Springs {
    type Domain = TestDomain;
    const KEY: FamilyKey = FamilyKey::Cascades;

    fn openings(&self, _: ScaleContext) -> Result<Vec<Opening<TestDomain>>, String> {
        Ok(self.evidence.clone())
    }

    fn sizes(&self, _: &Subject<TestDomain>, magnitude: f64) -> Sizes {
        let renown = SPRING_RENOWN_PER_FLOW * magnitude;
        Sizes::of_extent(SPRING_EXTENT_PER_FLOW * magnitude)
            .with_renown(renown)
            .with_parts(SPRING_POOL_SHARE * renown)
    }

    fn sites(&self, search: &Search<'_, TestDomain>) -> Result<Vec<Site>, String> {
        let first = ((search.at[0] - search.within_m) / SPRING_STATION_M).ceil() as i64;
        let last = ((search.at[0] + search.within_m) / SPRING_STATION_M).floor() as i64;
        // The stations of the road as this map traces it, within the search.
        let north = match &self.road {
            Geometry::LineString { coordinates } => crate::spatial::xy(coordinates[0])[1],
            _ => 0.,
        };
        Ok((first..=last)
            .map(|n| Site {
                point: [n as f64 * SPRING_STATION_M, north],
                anchor: CarrierAnchor::Free,
                weight: 1.,
                bearing_rad: 0.,
            })
            .filter(|site| (0. ..=100_000.).contains(&site.point[0]))
            .filter(|site| {
                (site.point[0] - search.at[0]).hypot(site.point[1] - search.at[1])
                    <= search.within_m
            })
            .collect())
    }

    fn member(
        &self,
        _: Id,
        _: &Subject<TestDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Member<TestDomain>, String> {
        Ok(Member {
            kind: "spring".into(),
            at: site.point,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: site.anchor,
            stretch: None,
            sizes: self.sizes(
                &Subject::new(Id::NIL, "", road(), TestDomain { power: 0. }),
                magnitude,
            ),
            salience: Salience::Landmark,
            domain: TestDomain { power: magnitude },
        })
    }

    fn reseat(&self, individual: &mut Subject<TestDomain>, site: &Site) -> Result<(), String> {
        individual.geometry = Geometry::Point {
            coordinates: Position::XY(site.point),
        };
        Ok(())
    }

    fn body(&self, individual: &Subject<TestDomain>) -> Result<Option<Body>, String> {
        let [x, y] = individual.locus_point();
        let half = 0.5 * individual.sizes.extent_m;
        Ok(Some(Body::new(
            atlas_map::regions::rectangle(Bounds(x - half, y - half, x + half, y + half)),
            individual.sizes.extent_m,
        )))
    }

    fn parts(&self, whole: &Subject<TestDomain>) -> Result<Vec<Member<TestDomain>>, String> {
        let [x, y] = whole.locus_point();
        let part = SPRING_POOL_SHARE * whole.sizes.extent_m;
        Ok([-1., 1.]
            .into_iter()
            .map(|side| {
                let at = [x + side * part, y];
                Member {
                    kind: "spring-pool".into(),
                    at,
                    geometry: Geometry::Point {
                        coordinates: Position::XY(at),
                    },
                    anchor: CarrierAnchor::Free,
                    stretch: None,
                    sizes: Sizes::of_extent(part),
                    salience: Salience::Subordinate,
                    domain: TestDomain {
                        power: 0.5 * whole.domain.power,
                    },
                }
            })
            .collect())
    }

    fn effects(&self, individual: &Subject<TestDomain>) -> Result<Vec<Effect>, String> {
        Ok(vec![Effect::new(
            EffectMedium::Heat,
            individual.locus_point(),
            3. * individual.sizes.extent_m,
            1.,
        )])
    }

    fn outline(&self, _: &Subject<TestDomain>, _: &Effect) -> Result<Option<Geometry>, String> {
        Ok(None)
    }

    fn cost(&self, individual: &Subject<TestDomain>) -> f64 {
        individual.domain.power
    }
}

/// A map of `frame` whose finest reading is `finest_m`.
fn map_of(frame: Bounds, finest_m: f64) -> ScaleContext {
    ScaleContext {
        finest_m,
        spacing_m: 2. * finest_m,
        ..test_scale(frame, false)
    }
}

/// A strip map along the whole road: little country, so it notes springs known only nearby.
const WHOLE_ROAD: Bounds = Bounds(-1_000., -5_000., 101_000., 5_000.);
/// A map of the country the road crosses: it notes only springs known across a good part of it.
const COUNTRY: Bounds = Bounds(-1_000., -51_000., 101_000., 51_000.);

fn springs(records: &[Record<TestDomain>]) -> Vec<&Record<TestDomain>> {
    records
        .iter()
        .filter(|r| r.on_map && r.subject.kind == "spring")
        .collect()
}

#[test]
fn a_coarse_map_shows_only_the_great_members_and_a_finer_map_shows_more_without_moving_them() {
    let k = NativeGeos::new(0.01).unwrap();
    let family = Springs {
        road: road(),
        evidence: vec![spring_line("warm-road", 100., 0.4)],
    };
    let coarse_scale = map_of(COUNTRY, 2_000.);
    let coarse = resolve(&family, &k, coarse_scale, None, Vec::new()).unwrap();
    let coarse_springs = springs(&coarse.records);
    assert!(
        !coarse_springs.is_empty(),
        "the giant stands on the coarse map"
    );
    for spring in &coarse_springs {
        assert!(spring.decided.established && spring.subject.roles.body.is_none());
        assert!(coarse_scale.notes_renown(spring.subject.sizes.renown_m));
        assert!(!spring.subject.parted);
    }

    // The finer map of the same ground reports no evidence of its own: everything it adds comes
    // from the population it inherits.
    let heir = Springs {
        road: family.road.clone(),
        evidence: Vec::new(),
    };
    let fine = resolve(
        &heir,
        &k,
        map_of(WHOLE_ROAD, 200.),
        Some(&coarse.set),
        Vec::new(),
    )
    .unwrap();
    let fine_springs = springs(&fine.records);
    assert!(fine_springs.len() > coarse_springs.len());
    for before in &coarse_springs {
        let after = fine_springs
            .iter()
            .find(|r| r.subject.place_id == before.subject.place_id)
            .expect("a member a coarser map established is still there");
        assert!(after.inherited && !after.decided.established && after.decided.settled);
        let moved = (after.subject.locus_point()[0] - before.subject.locus_point()[0]).abs();
        assert!(moved <= before.subject.slack_m(), "moved {moved} m");
        assert!(after.subject.slack_m() < before.subject.slack_m());
        assert_eq!(after.subject.domain, before.subject.domain);
    }

    // What the finer map can show of the giant, it now holds: its body and its two pools.
    let giant = fine_springs
        .iter()
        .max_by(|a, b| a.subject.domain.power.total_cmp(&b.subject.domain.power))
        .unwrap();
    assert!(giant.decided.bodied && giant.decided.parted && giant.subject.parted);
    let pools = fine
        .records
        .iter()
        .filter(|r| {
            r.subject.relations.contains(&SemanticRelation::PartOf {
                whole: giant.subject.place_id,
            })
        })
        .count();
    assert_eq!(pools, 2);
    // The least spring the finer map shows is too small for a body there.
    let least = fine_springs
        .iter()
        .min_by(|a, b| a.subject.domain.power.total_cmp(&b.subject.domain.power))
        .unwrap();
    assert!(least.subject.roles.body.is_none() && !least.subject.parted);
}

#[test]
fn neighbouring_maps_agree_on_who_is_where_and_the_budget_is_spent_once() {
    let k = NativeGeos::new(0.01).unwrap();
    let family = Springs {
        road: road(),
        evidence: vec![spring_line("warm-road", 100., 0.25)],
    };
    let world = resolve(&family, &k, map_of(COUNTRY, 2_000.), None, Vec::new()).unwrap();
    let heir = Springs {
        road: road(),
        evidence: Vec::new(),
    };
    let west = Bounds(-1_000., -5_000., 50_000., 5_000.);
    let east = Bounds(50_000., -5_000., 101_000., 5_000.);
    let mut seen = std::collections::BTreeMap::new();
    let mut spent = 0.;
    for frame in [west, east] {
        let region = resolve(&heir, &k, map_of(frame, 200.), Some(&world.set), Vec::new()).unwrap();
        for spring in springs(&region.records) {
            let first = seen
                .insert(spring.subject.place_id, spring.subject.locus_point())
                .is_none();
            assert!(first, "a spring stands on one region's ground only");
            spent += spring.subject.domain.power;
        }
    }
    assert!(seen.len() > springs(&world.records).len());
    assert!(
        spent <= 100. + 1e-9,
        "members took {spent} of a budget of 100"
    );
    assert!(spent > 50., "a fine map has spent most of the budget");
}

#[test]
fn the_same_budget_resolves_differently_by_the_populations_character() {
    let k = NativeGeos::new(0.01).unwrap();
    // The greatest and the least spring a strip map of the road notes.
    let spread_of = |concentration: f64| {
        let family = Springs {
            road: road(),
            evidence: vec![spring_line("warm-road", 100., concentration)],
        };
        let map = resolve(&family, &k, map_of(WHOLE_ROAD, 200.), None, Vec::new()).unwrap();
        let flows: Vec<f64> = springs(&map.records)
            .iter()
            .map(|r| r.subject.domain.power)
            .collect();
        assert!(flows.len() > 5, "{} springs", flows.len());
        (
            flows.iter().copied().fold(0., f64::max),
            flows.iter().copied().fold(f64::INFINITY, f64::min),
        )
    };
    let (giant, least) = spread_of(0.85);
    let (greatest_alike, least_alike) = spread_of(0.05);
    assert!(
        greatest_alike < 2. * least_alike,
        "alike: {greatest_alike} against {least_alike}"
    );
    assert!(giant > 5. * least, "unequal: {giant} against {least}");
}

/// A road twice as long with twice the flow holds more springs, not greater ones: a member's
/// size comes from the spacing between members, never from how much ground the population
/// happens to cover.
#[test]
fn a_longer_support_holds_more_members_not_greater_ones() {
    let k = NativeGeos::new(0.01).unwrap();
    let line = |length_m: f64, budget: f64| Opening {
        id: Id::from_name("warm-road"),
        kind: "spring-line".into(),
        population: Population::new(
            Geometry::LineString {
                coordinates: vec![Position::XY([0., 0.]), Position::XY([length_m, 0.])],
            },
            budget,
            1_000.,
        )
        .with_character(0.05, 0.),
        anchor: CarrierAnchor::Free,
        domain: TestDomain { power: budget },
    };
    let flows_on = |length_m: f64, budget: f64| {
        let family = Springs {
            road: road(),
            evidence: vec![line(length_m, budget)],
        };
        let map = resolve(&family, &k, map_of(WHOLE_ROAD, 200.), None, Vec::new()).unwrap();
        springs(&map.records)
            .iter()
            .map(|r| r.subject.domain.power)
            .collect::<Vec<f64>>()
    };
    let short = flows_on(50_000., 100.);
    let long = flows_on(100_000., 200.);
    let mean = |flows: &[f64]| flows.iter().sum::<f64>() / flows.len() as f64;
    assert!(
        long.len() as f64 > 1.5 * short.len() as f64,
        "{} springs on the long road against {} on the short",
        long.len(),
        short.len()
    );
    assert!(
        (mean(&long) - mean(&short)).abs() < 0.25 * mean(&short),
        "{} against {}",
        mean(&long),
        mean(&short)
    );
}

/// A sheet marks the members that stand apart on it, however far each is known: a road of a
/// hundred springs, every one known across the country, shows the greatest of each run of it.
#[test]
fn a_sheet_marks_only_the_members_that_stand_apart_on_it() {
    let k = NativeGeos::new(0.01).unwrap();
    // A hundred springs a kilometre apart and alike.
    let family = Springs {
        road: road(),
        evidence: vec![Opening {
            id: Id::from_name("famous-road"),
            kind: "spring-line".into(),
            population: Population::new(road(), 100. * WELL_KNOWN_FLOW, 1_000.)
                .with_character(0.05, 0.),
            anchor: CarrierAnchor::Free,
            domain: TestDomain {
                power: 100. * WELL_KNOWN_FLOW,
            },
        }],
    };
    let town = Bounds(40_000., -12_500., 65_000., 12_500.);
    let marked = |frame: Bounds| {
        let map = resolve(&family, &k, map_of(frame, 200.), None, Vec::new()).unwrap();
        let all = springs(&map.records);
        let in_town = all
            .iter()
            .filter(|r| crate::spatial::contains(town, r.subject.locus_point()))
            .count();
        (all.len(), in_town)
    };
    // The country sheet is a hundred kilometres across, so a spring must stand two kilometres
    // from any greater one to be marked on it: about a quarter of them do.
    let (on_country, of_them_in_town) = marked(COUNTRY);
    assert!(
        (12..=40).contains(&on_country),
        "{on_country} of a hundred springs on the sheet of the country"
    );
    // On the sheet of a town a quarter as broad, each spring stands apart.
    let (_, on_town) = marked(town);
    assert!(
        2 * on_town > 3 * of_them_in_town,
        "{on_town} on the sheet of the town against {of_them_in_town} there on the country's"
    );
}

/// Springs that bunch are one mark on a sheet too broad to part them, and a sheet of the bunch
/// itself marks them each.
#[test]
fn bunched_members_are_one_mark_until_a_sheet_can_part_them() {
    let k = NativeGeos::new(0.01).unwrap();
    // Four hundred springs, every one in a bunch a kilometre or two long.
    let family = Springs {
        road: road(),
        evidence: vec![Opening {
            id: Id::from_name("bunched-road"),
            kind: "spring-line".into(),
            population: Population::new(road(), 400. * WELL_KNOWN_FLOW, SPRING_STATION_M)
                .with_character(0.05, 1.),
            anchor: CarrierAnchor::Free,
            domain: TestDomain {
                power: 400. * WELL_KNOWN_FLOW,
            },
        }],
    };
    let marks_on = |frame: Bounds| {
        let scale = map_of(frame, 100.);
        let map = resolve(&family, &k, scale, None, Vec::new()).unwrap();
        let at: Vec<Point> = springs(&map.records)
            .iter()
            .map(|r| r.subject.locus_point())
            .collect();
        (at, scale.noted_m())
    };
    let nearest_pair = |at: &[Point]| {
        let mut least = f64::INFINITY;
        for (n, a) in at.iter().enumerate() {
            for b in &at[n + 1..] {
                least = least.min((a[0] - b[0]).hypot(a[1] - b[1]));
            }
        }
        least
    };
    // Each mark settles within one station of where the sequence put it.
    let (on_country, apart_m) = marks_on(COUNTRY);
    assert!(on_country.len() >= 5, "{} marks", on_country.len());
    assert!(
        nearest_pair(&on_country) >= apart_m - 2. * SPRING_STATION_M,
        "two marks {:.0} m apart on a sheet that tells apart {apart_m:.0} m",
        nearest_pair(&on_country)
    );
    // A sheet of the ground about one mark parts the bunch it stood for.
    let [x, y] = on_country[0];
    let about = Bounds(x - 5_000., y - 5_000., x + 5_000., y + 5_000.);
    let (on_town, _) = marks_on(about);
    let there = |at: &[Point]| {
        at.iter()
            .filter(|&&p| crate::spatial::contains(about, p))
            .count()
    };
    assert!(
        there(&on_town) > there(&on_country),
        "{} marks on the sheet of the bunch against {} there on the country's",
        there(&on_town),
        there(&on_country)
    );
}

/// A spring's pools lie within it, so a sheet marks them only once it can tell them apart,
/// however far a pool is known.
#[test]
fn parts_are_marked_once_a_sheet_can_tell_them_apart() {
    let k = NativeGeos::new(0.01).unwrap();
    let family = Springs {
        road: road(),
        evidence: Vec::new(),
    };
    // A spring 2.4 km across whose pools are each known six kilometres off.
    let giant = || {
        Subject::new(
            Id::from_name("old-faithful"),
            "spring",
            Geometry::Point {
                coordinates: Position::XY([40_000., 0.]),
            },
            TestDomain { power: 60. },
        )
        .with_sizes(
            Sizes::of_extent(2_400.)
                .with_renown(24_000.)
                .with_parts(6_000.),
        )
    };
    let pools_on = |frame: Bounds| {
        let map = resolve(&family, &k, map_of(frame, 200.), None, vec![giant()]).unwrap();
        map.records
            .iter()
            .filter(|r| r.subject.kind == "spring-pool")
            .count()
    };
    // A sheet two hundred kilometres across tells apart four kilometres: more than the spring.
    assert_eq!(pools_on(Bounds(-50_000., -100_000., 150_000., 100_000.)), 0);
    // The country's sheet tells apart two kilometres, less than the spring is broad.
    assert_eq!(pools_on(COUNTRY), 2);
}

/// A finer map that traces the road a little way off moves each spring to the nearest place on
/// it, and no further than the road itself moved.
#[test]
fn a_feature_follows_its_carrier_by_the_least_move() {
    let k = NativeGeos::new(0.01).unwrap();
    let evidence = || vec![spring_line("warm-road", 400., 0.4)];
    let coarse_family = Springs {
        road: road(),
        evidence: evidence(),
    };
    let coarse = resolve(
        &coarse_family,
        &k,
        map_of(COUNTRY, 2_500.),
        None,
        Vec::new(),
    )
    .unwrap();
    let before = springs(&coarse.records);
    assert!(before.len() >= 3, "{} springs", before.len());

    // The finer map traces the road three kilometres north: further than any spring's slack.
    const MOVED_M: f64 = 3_000.;
    let fine_family = Springs {
        road: Geometry::LineString {
            coordinates: vec![
                Position::XY([0., MOVED_M]),
                Position::XY([100_000., MOVED_M]),
            ],
        },
        evidence: evidence(),
    };
    let fine = resolve(
        &fine_family,
        &k,
        map_of(COUNTRY, 100.),
        Some(&coarse.set),
        Vec::new(),
    )
    .unwrap();
    for was in before {
        assert!(was.subject.slack_m() < MOVED_M);
        let is = fine
            .records
            .iter()
            .find(|r| r.subject.place_id == was.subject.place_id)
            .expect("a spring the coarser map established is kept");
        let (from, to) = (was.subject.locus_point(), is.subject.locus_point());
        assert_eq!(
            to[1], MOVED_M,
            "the spring is on the road as this map traces it"
        );
        let moved = (to[0] - from[0]).hypot(to[1] - from[1]);
        assert!(
            moved <= MOVED_M + SPRING_STATION_M,
            "moved {moved:.0} m when the road moved {MOVED_M:.0} m"
        );
    }
}

/// A course in two parts, as a river a lake interrupts, is read along both: a place beside the
/// lower part is found on the lower part.
#[test]
fn a_course_in_parts_is_read_along_every_part() {
    let river = Geometry::MultiLineString {
        coordinates: vec![
            vec![Position::XY([0., 0.]), Position::XY([10_000., 0.])],
            vec![Position::XY([12_000., 0.]), Position::XY([20_000., 0.])],
        ],
    };
    // Eighteen kilometres of river: nine tenths of the way along is on the lower part.
    let (at, heading) = sample_line_fraction(&river, 0.9).unwrap();
    assert!((at[0] - 18_200.).abs() < 1. && at[1] == 0., "{at:?}");
    assert!(heading[0] > 0.99);
    let (on, frac, off_m) = project_onto_line(&river, [18_000., 500.]).unwrap();
    assert!((on[0] - 18_000.).abs() < 1. && (off_m - 500.).abs() < 1.);
    assert!((frac - 16_000. / 18_000.).abs() < 1e-6, "{frac}");
    // Nothing lies in the gap: a place there is nearest the end of a part.
    let (_, _, off_m) = project_onto_line(&river, [11_000., 0.]).unwrap();
    assert!((off_m - 1_000.).abs() < 1., "{off_m}");
    // A piece of the course stops where the part it starts on stops.
    let piece = slice_line_fraction(&river, 0.5, 0.6).unwrap();
    let ends = crate::spatial::trace_paths(&piece);
    let last = crate::spatial::xy(*ends[0].last().unwrap());
    assert!((last[0] - 10_000.).abs() < 1., "{last:?}");
}

#[test]
fn a_known_giant_is_counted_first_and_an_inherited_population_is_not_opened_again() {
    let k = NativeGeos::new(0.01).unwrap();
    let giant = Subject::new(
        Id::from_name("old-faithful"),
        "spring",
        Geometry::Point {
            coordinates: Position::XY([40_000., 0.]),
        },
        TestDomain { power: 60. },
    )
    .with_sizes(Sizes::of_extent(2_400.).with_renown(24_000.));
    let family = Springs {
        road: road(),
        evidence: vec![spring_line("warm-road", 100., 0.4)],
    };
    let world = resolve(&family, &k, map_of(WHOLE_ROAD, 200.), None, vec![giant]).unwrap();
    let line = world
        .records
        .iter()
        .find(|r| r.subject.is_open())
        .expect("the population is held open");
    let held = line.subject.roles.population.as_ref().unwrap();
    assert_eq!(held.claimed, 60.);
    let drawn: f64 = springs(&world.records)
        .iter()
        .filter(|r| r.subject.place_id != Id::from_name("old-faithful"))
        .map(|r| r.subject.domain.power)
        .sum();
    assert!(
        drawn > 0. && drawn <= 40. + 1e-9,
        "members took {drawn} of the 40 left"
    );

    // A finer map sees the same warm road and reports it under its own name. The inherited
    // population already holds that ground, so nothing is opened and no second budget is spent.
    let again = Springs {
        road: road(),
        evidence: vec![spring_line("warm-road-as-the-region-sees-it", 100., 0.4)],
    };
    let region = resolve(
        &again,
        &k,
        map_of(WHOLE_ROAD, 100.),
        Some(&world.set),
        Vec::new(),
    )
    .unwrap();
    let open = region
        .records
        .iter()
        .filter(|r| r.subject.is_open())
        .count();
    assert_eq!(open, 1);
    let all: f64 = springs(&region.records)
        .iter()
        .map(|r| r.subject.domain.power)
        .sum();
    assert!(
        all <= 100. + 1e-9,
        "the road holds {all} of a budget of 100"
    );
}

#[test]
fn an_effect_with_its_own_outline_is_felt_only_inside_it() {
    let k = NativeGeos::new(0.01).unwrap();
    let downwind = atlas_map::regions::rectangle(Bounds(0., -200., 3_000., 200.));
    let falls = Presence {
        place_id: Id::from_name("falls"),
        family: FamilyKey::Cascades,
        kind: "waterfall".into(),
        at: [0., 0.],
        body: Some(atlas_map::regions::rectangle(Bounds(-50., -50., 50., 50.))),
        effects: vec![
            Effect::new(EffectMedium::Spray, [0., 0.], 3_000., 1.).with_footprint(downwind)
        ],
    };
    let seen = Presences::gather([vec![falls]]);
    let spray = |p| {
        seen.strongest(&k, EffectMedium::Spray, p)
            .unwrap()
            .map(|(_, s)| s)
    };
    let near = spray([500., 0.]).expect("spray is felt downwind");
    let far = spray([2_500., 0.]).expect("spray is felt downwind");
    assert!(near > far && far > 0.);
    assert_eq!(
        spray([-500., 0.]),
        None,
        "upwind lies within reach but outside the outline"
    );
    assert_eq!(spray([500., 900.]), None);
    assert_eq!(seen.occupying(&k, [10., 10.]).unwrap().len(), 1);
    assert!(seen.occupying(&k, [500., 0.]).unwrap().is_empty());
}

#[test]
fn organizers_and_shapers_satisfy_core_geometric_contracts() {
    let k = NativeGeos::new(0.01).unwrap();

    // 1. Anisotropic fracture network organizer allows close along-strike vents while blocking close cross-strike peers.
    let seg_a = NetworkSegment {
        id: Id::from_name("fissure-a"),
        points: vec![[0., 0.], [6_000., 0.]],
        weight: 1.0,
    };
    let seg_b = NetworkSegment {
        id: Id::from_name("fissure-parallel"),
        points: vec![[0., 400.], [6_000., 400.]],
        weight: 0.9,
    };
    let net_out = organize_on_network(
        &[seg_a, seg_b],
        &Occupied::new(),
        &NetworkOrganizeSpec {
            seed: 42,
            purpose: "flank vents",
            sample_step_m: 300.,
            along_strike_spacing_m: 900.,
            cross_strike_spacing_m: 1_500.,
            junction_boost: 0.4,
            min_score: 0.3,
        },
        &|_, _| Ok(0.8),
    )
    .unwrap();
    assert!(net_out.sites.len() >= 4);
    assert!(
        net_out.sites.iter().all(|s| s.point[1].abs() < 1.),
        "anisotropic cross-strike exclusion must suppress parallel 400 m fissure while allowing 900 m along-strike chain"
    );

    // 2. Modulated corridor shaper enforces exact total width (not 2x half-width!) and splits
    //    transverse crests cleanly around mid-corridor islands.
    let river = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([600., 0.])],
    };
    let plain_corridor = shape_modulated_corridor(
        &k,
        &river,
        &|_, _| 72.,
        &[],
        &Edge::still(7, "plain corridor", 8.),
    )
    .unwrap()
    .unwrap();
    let plain_area = k.area(&plain_corridor).unwrap();
    assert!(
        (38_000.0..=52_000.0).contains(&plain_area),
        "600 m x 72 m corridor must have ~43,200 m^2 area (catching 2x half-width bugs), got {plain_area}"
    );

    let mods = [
        CorridorModulation::Pinch {
            along_m: 300.,
            span_m: 90.,
            width_share: 0.78,
        },
        CorridorModulation::Flare {
            along_m: 320.,
            length_m: 140.,
            flare_width_m: 110.,
            asymmetry: 0.2,
        },
        CorridorModulation::Island {
            center: [300., 0.],
            length_m: 55.,
            width_m: 22.,
            bearing_rad: 0.,
        },
    ];
    let surface = shape_modulated_corridor(
        &k,
        &river,
        &|_, _| 72.,
        &mods,
        &Edge::still(7, "test corridor", 8.),
    )
    .unwrap()
    .unwrap();
    let crest =
        articulate_transverse_crest(&k, [300., 0.], [1., 0.], 72., 6., Some(&surface)).unwrap();
    assert!(
        matches!(crest, Geometry::MultiLineString { .. }),
        "mid-corridor island must split articulated transverse crest into MultiLineString arms"
    );

    // 3. Asymmetric transverse scarp holds upper bench, drops sharply across the brink, and opens
    //    monotonically downhill through its 5-tier graded lower canyon mouth (no closed dam!).
    let scarp = carve_transverse_scarp(TransverseScarpProfile {
        crest_center: [300., 0.],
        downslope_dir: [1., 0.],
        corridor_width_m: 50.,
        drop_m: 24.,
        base_incision_m: 12.,
        rim_competence: 0.85,
        recession_length_m: 480.,
    });
    assert!(scarp.evaluate([290., 0.]) >= 0.);
    assert!(scarp.evaluate([335., 0.]) < -15.);

    let valley_axis = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([1_000., 0.])],
    };
    let valley = carve_valley_corridor(
        valley_axis,
        ValleyProfile {
            channel_width_m: 50.,
            valley_half_width_m: 160.,
            incision_depth_m: 12.,
            floor_flat_share: 0.45,
            wall_steepness: 0.65,
        },
    );
    let mut pieces = valley
        .earthwork_pieces(&k, &Edge::still(9, "test valley", 8.))
        .unwrap();
    pieces.extend(scarp.earthwork_pieces());
    let amendments: Vec<crate::hydrology::Amendment> = pieces
        .into_iter()
        .map(|p| {
            let support = k.buffer(&p.axis, p.radius_m).unwrap().unwrap();
            crate::hydrology::Amendment {
                cause: Id::from_name("test-scarp"),
                kind: crate::hydrology::Earthwork::ChannelBed,
                axis: p.axis,
                support,
                radius_m: p.radius_m,
                displacement_m: p.displacement_m,
            }
        })
        .collect();
    let works = crate::hydrology::Earthworks::new(&k, &amendments).unwrap();
    let macro_h = |x: f64| 200. - 0.055 * (x - 300.);
    let eff_h = |x: f64| macro_h(x) + works.displacement([x, 0.]).unwrap();
    assert!(
        eff_h(270.) - eff_h(330.) > 24.,
        "transverse scarp must drop sharply across brink: up={}, down={}",
        eff_h(270.),
        eff_h(330.)
    );
    let mut prev_h = eff_h(330.);
    for step in 1..=26 {
        let x = 330. + (step as f64) * 20.;
        let h = eff_h(x);
        assert!(
            h <= prev_h + 1.5,
            "graded lower canyon mouth must open downhill without closed dam wall at x={x}: {h} > {prev_h}"
        );
        prev_h = h.min(prev_h);
    }
}

#[test]
fn compositional_locus_realizer_and_profile_stretch_decomposer_produce_non_uniform_assemblies() {
    let k = NativeGeos::new(0.01).unwrap();
    let course = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([1_000., 0.])],
    };

    // 1. Multi-tier travertine assembly: stepped rimstone terraces + upstream ponded sill +
    //    stepped benches + dammed lower tarn pool (zero recession gorge!).
    let travertine_asm = LocusAssembly {
        planform: PlanformOp::SteppedTiers {
            min_tiers: 3,
            max_tiers: 4,
            spacing_per_width: 0.9,
            bow_per_width: 0.12,
        },
        split: SplitOp::UpstreamImpoundment {
            length_per_width: 2.2,
            width_mult: 1.5,
            sill_rise_share: 0.10,
            depression_share: 0.25,
        },
        deform: DeformOp::SteppedBenches {
            bench_span_per_width: 3.0,
            bench_span_per_drop: 1.8,
            incision_share: 0.85,
        },
        toe: ToeOp::DammedLowerPool {
            length_per_width: 2.6,
            width_mult: 1.55,
            depression_share: 0.22,
            sill_rise_share: 0.12,
        },
    };
    let spec = CorridorLocusSpec {
        seed: 77,
        place_id: Id::from_name("travertine-cascades"),
        course: &course,
        course_len_m: 1_000.,
        frac: 0.45,
        locus_point: [450., 0.],
        corridor_width_m: 36.,
        relief_m: 18.,
        base_incision_m: 5.,
        rim_competence: 0.65,
        finest_m: 6.,
        shape_corridor: true,
        assembly: travertine_asm,
    };
    let mods = corridor_locus_modulations(&spec);
    let surface = shape_modulated_corridor(
        &k,
        &course,
        &|_, _| 36.,
        &mods,
        &Edge::still(77, "travertine surface", 6.),
    )
    .unwrap()
    .unwrap();
    let realized = realize_corridor_locus(&k, &spec, Some(&surface)).unwrap();
    assert!(
        matches!(realized.crest_geometry, Geometry::MultiLineString { .. }),
        "SteppedTiers planform must realize multiple transverse tier crests"
    );
    assert!(
        realized.recession_gorge_axis.is_none(),
        "SteppedBenches travertine deformation must not emit a deep monolithic recession gorge"
    );
    assert!(
        realized.earthworks.iter().any(|e| e.displacement_m > 0.)
            && realized.earthworks.iter().any(|e| e.displacement_m < 0.),
        "Ponded rimstone sill + dammed lower pool must combine positive sill rims and depressed pool basins"
    );

    // 2. `decompose_course_stretch` locks onto real physical shelves at x = 360 and x = 580 rather
    //    than uniform 1/N division (which would put 2 steps at 375 and 625, or 3 at 333, 500, 667).
    let steps = decompose_course_stretch(
        &StretchDecomposeSpec {
            seed: 77,
            whole_id: Id::from_name("stepped-stretch"),
            course: &course,
            course_len_m: 1_000.,
            start_frac: 0.25,
            end_frac: 0.75,
            total_drop_m: 24.,
            finest_m: 8.,
        },
        &|pt, _| {
            let s1 = if pt[0] < 352. {
                0.
            } else if pt[0] > 368. {
                -14.
            } else {
                -14. * ((pt[0] - 352.) / 16.)
            };
            let s2 = if pt[0] < 572. {
                0.
            } else if pt[0] > 588. {
                -10.
            } else {
                -10. * ((pt[0] - 572.) / 16.)
            };
            Ok(CourseStationSample {
                value: 150. - 0.005 * pt[0] + s1 + s2,
                modifier: if pt[0] < 365. { 0.85 } else { 0.55 },
                width_m: 32.,
            })
        },
    )
    .unwrap();
    assert!(steps.len() >= 2);
    assert!(
        steps.iter().any(|s| (s.point[0] - 360.).abs() <= 14.)
            && steps.iter().any(|s| (s.point[0] - 580.).abs() <= 14.),
        "profile-driven stretch decomposition must lock onto physical shelves near x=360 and x=580, got {steps:?}"
    );
}
