use super::{
    compose::{
        corridor_locus_modulations, decompose_course_stretch, realize_corridor_locus,
        CorridorLocusSpec, DeformOp, LocusAssembly, PlanformOp, SplitOp, StretchDecomposeSpec,
        ToeOp,
    },
    container::{
        Authority, Body, CarrierAnchor, Distribution, Effect, EffectMedium, Radii, Salience,
        SemanticRelation, Subject, SubjectSet,
    },
    family::{Articulation, DistributionSpec, Family, FamilyKey, Occurrence, Search, Site},
    organizers::{
        organize_along_course, organize_on_network, CourseOrganizeSpec, CourseRegime,
        CourseStationSample, NetworkOrganizeSpec, NetworkSegment,
    },
    presence::{Presence, Presences},
    runner::{project_onto_line, resolve, sample_line_fraction, slice_line_fraction, Occupied},
    shaping::{
        articulate_transverse_crest, carve_transverse_scarp, carve_valley_corridor,
        shape_modulated_corridor, CorridorModulation, TransverseScarpProfile, ValleyProfile,
    },
};
use crate::{forming::Edge, scale::ScaleContext, spatial::Point, store::MemoryStore};
use atlas_hpc::PrefixProfile;
use atlas_map::{regions::rectangle, spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn scale_of(frame: Bounds, resolve_m: f64, adaptive: u8) -> ScaleContext {
    ScaleContext::from_lengths(frame, resolve_m, adaptive, false, true)
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct ToyDomain {
    magnitude: f64,
    tier: u8,
    shaped_at_m: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
struct ToyGround {
    id: Id,
    extent_m: f64,
}

struct ToyFamily {
    line: Geometry,
    budget: f64,
    spacing_m: f64,
    concentration: f64,
    favoured_x: Option<f64>,
    detail_m: f64,
}

impl Family for ToyFamily {
    type Domain = ToyDomain;
    type Ground = ToyGround;
    const KEY: FamilyKey = FamilyKey::Cascades;

    fn distributions(
        &self,
        _scale: ScaleContext,
    ) -> Result<Vec<DistributionSpec<ToyDomain>>, String> {
        Ok(vec![DistributionSpec {
            id: Id::from_name("toy-course-distribution"),
            kind: "toy-distribution".into(),
            distribution: Distribution::new(self.line.clone(), self.budget, self.spacing_m)
                .with_uncertainty(self.spacing_m * 1.5)
                .with_character(self.concentration, 0.35),
            anchor: CarrierAnchor::course_stretch(Id::from_name("toy-course"), 0., 1.),
            domain: ToyDomain {
                magnitude: self.budget,
                tier: 0,
                shaped_at_m: None,
            },
        }])
    }

    fn radii(&self, _distribution: &Subject<ToyDomain>, magnitude: f64) -> Radii {
        let extent_m = magnitude * 20.;
        Radii::of_extent(extent_m)
            .with_localize(extent_m * 4.0)
            .with_constituents(extent_m * 1.1)
    }

    fn sites(&self, search: &Search<'_, ToyDomain>) -> Result<Vec<Site>, String> {
        let Some((_proj, mid_f, dist)) = project_onto_line(&self.line, search.at) else {
            return Ok(Vec::new());
        };
        if dist > search.within_m {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for step in -8..=8 {
            let frac = (mid_f + (step as f64) * 0.02).clamp(0., 1.);
            let Some((pt, tan)) = sample_line_fraction(&self.line, frac) else {
                continue;
            };
            if (pt[0] - search.at[0]).hypot(pt[1] - search.at[1]) > search.within_m {
                continue;
            }
            let favour =
                self.favoured_x
                    .map_or(1., |fx| if (pt[0] - fx).abs() < 400. { 18. } else { 1. });
            out.push(Site {
                point: pt,
                anchor: CarrierAnchor::course_point(Id::from_name("toy-course"), frac),
                weight: favour,
                bearing_rad: tan[1].atan2(tan[0]),
            });
        }
        Ok(out)
    }

    fn localize(
        &self,
        _id: Id,
        distribution: &Subject<ToyDomain>,
        magnitude: f64,
        site: &Site,
    ) -> Result<Occurrence<ToyDomain>, String> {
        let radii = self.radii(distribution, magnitude);
        Ok(Occurrence {
            kind: "toy-system".into(),
            at: site.point,
            geometry: Geometry::Point {
                coordinates: Position::XY(site.point),
            },
            anchor: site.anchor,
            stretch: None,
            radii,
            salience: Salience::Landmark,
            domain: ToyDomain {
                magnitude,
                tier: 1,
                shaped_at_m: None,
            },
        })
    }

    fn settle(&self, subject: &mut Subject<ToyDomain>, site: &Site) -> Result<(), String> {
        subject.geometry = Geometry::Point {
            coordinates: Position::XY(site.point),
        };
        Ok(())
    }

    fn articulate(
        &self,
        subject: &mut Subject<ToyDomain>,
    ) -> Result<Articulation<ToyGround>, String> {
        subject.domain.shaped_at_m = Some(self.detail_m);
        let half = 0.5 * subject.radii.extent_m;
        let p = subject.locus_point();
        let poly = rectangle(Bounds(p[0] - half, p[1] - half, p[0] + half, p[1] + half));
        Ok(Articulation {
            body: Some(Body::new(poly, subject.radii.extent_m)),
            ground: vec![ToyGround {
                id: subject.place_id,
                extent_m: subject.radii.extent_m,
            }],
        })
    }

    fn decompose(&self, whole: &Subject<ToyDomain>) -> Result<Vec<Occurrence<ToyDomain>>, String> {
        let p = whole.locus_point();
        let next_tier = whole.domain.tier + 1;
        let sub_extent = 0.35 * whole.radii.extent_m;
        let mut radii = Radii::of_extent(sub_extent).with_localize(sub_extent * 2.0);
        if next_tier == 2 {
            // Tier-2 constituent ("drop") can itself decompose into tier-3 ("divided arms")!
            radii = radii.with_constituents(sub_extent * 0.4);
        }
        let kind = if next_tier == 2 {
            "toy-drop"
        } else {
            "toy-arm"
        };
        Ok([-0.25, 0.25]
            .into_iter()
            .map(|off| {
                let at = [p[0] + off * whole.radii.extent_m, p[1]];
                Occurrence {
                    kind: kind.into(),
                    at,
                    geometry: Geometry::Point {
                        coordinates: Position::XY(at),
                    },
                    anchor: whole.anchor,
                    stretch: None,
                    radii,
                    salience: Salience::Subordinate,
                    domain: ToyDomain {
                        magnitude: 0.5 * whole.domain.magnitude,
                        tier: next_tier,
                        shaped_at_m: None,
                    },
                }
            })
            .collect())
    }

    fn effects(&self, subject: &Subject<ToyDomain>) -> Result<Vec<Effect>, String> {
        Ok(vec![Effect::new(
            EffectMedium::Spray,
            subject.locus_point(),
            subject.radii.extent_m * 3.0,
            0.8,
        )])
    }

    fn effect_footprint(
        &self,
        _subject: &Subject<ToyDomain>,
        effect: &Effect,
    ) -> Result<Option<Geometry>, String> {
        let p = effect.origin;
        let r = effect.reach_m;
        Ok(Some(rectangle(Bounds(
            p[0],
            p[1] - 0.5 * r,
            p[0] + r,
            p[1] + 0.5 * r,
        ))))
    }

    fn accounted_budget(&self, subject: &Subject<ToyDomain>) -> f64 {
        if subject
            .relations
            .iter()
            .any(|r| matches!(r, SemanticRelation::PartOf { .. }))
        {
            0.
        } else {
            subject.domain.magnitude
        }
    }
}

#[test]
fn progressive_localization_ground_once_and_multilevel_decomposition_hold_across_scales() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., -10_000., 100_000., 10_000.);
    let line = Geometry::LineString {
        coordinates: vec![Position::XY([2_000., 0.]), Position::XY([98_000., 0.])],
    };

    // 1. Coarse map (`spacing_m = 6,000 m`, `finest_m = 1,500 m`):
    //    Localizes only the dominant occurrence(s), without articulating sub-mesh bodies or parts.
    let coarse_scale = scale_of(frame, 6_000., 4);
    let coarse_fam = ToyFamily {
        line: line.clone(),
        budget: 260.,
        spacing_m: 4_000.,
        concentration: 0.72,
        favoured_x: None,
        detail_m: coarse_scale.detail_m,
    };
    let coarse = resolve(&coarse_fam, &k, coarse_scale, None, Vec::new()).unwrap();
    let coarse_est: Vec<_> = coarse
        .records
        .iter()
        .filter(|r| !r.subject.is_distribution())
        .collect();
    assert!(
        !coarse_est.is_empty() && coarse_est.len() <= 6,
        "coarse map should establish only the rare giant occurrences, got {}",
        coarse_est.len()
    );
    let unarticulated_giant = coarse_est
        .iter()
        .find(|r| !r.subject.articulated)
        .map(|r| r.subject.clone());

    // 2. Medium regional map (`spacing_m = 1,200 m`, `finest_m = 150 m`):
    //    Keeps every coarse occurrence, localizes smaller peers, articulates bodies + Ground ONCE
    //    for newly articulated subjects, and decomposes complexes into tier-2 `toy-drop` parts.
    let med_scale = scale_of(frame, 1_200., 8);
    let med_fam = ToyFamily {
        line: line.clone(),
        budget: 260.,
        spacing_m: 4_000.,
        concentration: 0.72,
        favoured_x: None,
        detail_m: med_scale.detail_m,
    };
    let med = resolve(&med_fam, &k, med_scale, Some(&coarse.set), Vec::new()).unwrap();
    for c_rec in &coarse_est {
        let kept = med
            .records
            .iter()
            .find(|r| r.subject.place_id == c_rec.subject.place_id)
            .expect("coarse occurrence must persist on medium map");
        if c_rec.subject.articulated {
            assert_eq!(
                kept.subject.locus_point(),
                c_rec.subject.locus_point(),
                "already-articulated occurrence must never drift"
            );
            assert!(
                !med.ground.iter().any(|g| g.id == c_rec.subject.place_id),
                "ground built on coarse map must NOT be re-emitted on medium map"
            );
        }
    }
    if let Some(prev_unart) = unarticulated_giant {
        assert!(
            med.ground.iter().any(|g| g.id == prev_unart.place_id),
            "coarse un-articulated occurrence must emit Ground once when medium mesh resolves it"
        );
    }
    assert!(
        med.records.iter().any(|r| r.subject.kind == "toy-drop"),
        "medium scale must decompose systems into tier-2 PartOf drops"
    );

    // 3. Fine local map (`spacing_m = 80 m`, `finest_m = 10 m`):
    //    Emits ZERO duplicate Ground for already-articulated medium features, while decomposing
    //    tier-2 `toy-drop` constituents further into tier-3 `toy-arm` constituents!
    let fine_scale = scale_of(frame, 80., 8);
    let fine_fam = ToyFamily {
        line: line.clone(),
        budget: 260.,
        spacing_m: 4_000.,
        concentration: 0.72,
        favoured_x: None,
        detail_m: fine_scale.detail_m,
    };
    let fine = resolve(&fine_fam, &k, fine_scale, Some(&med.set), Vec::new()).unwrap();
    for m_rec in med.records.iter().filter(|r| r.subject.articulated) {
        assert!(
            !fine.ground.iter().any(|g| g.id == m_rec.subject.place_id),
            "ground articulated on medium map must never rebuild on fine map"
        );
    }
    assert!(
        fine.records.iter().any(|r| r.subject.kind == "toy-arm"),
        "fine scale must recursively decompose tier-2 drops into tier-3 divided arms"
    );

    // 4. Direct jump (`Coarse -> Fine`, skipping Medium):
    //    Produces recursive tier-1 -> tier-2 -> tier-3 decomposition in a single pass!
    let direct = resolve(&fine_fam, &k, fine_scale, Some(&coarse.set), Vec::new()).unwrap();
    assert!(
        direct.records.iter().any(|r| r.subject.kind == "toy-drop")
            && direct.records.iter().any(|r| r.subject.kind == "toy-arm"),
        "direct Coarse -> Fine jump must resolve multi-level decomposition in one pass"
    );
}

#[test]
fn paired_drop_stay_put_and_budget_accounting_hold() {
    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., -5_000., 50_000., 5_000.);
    let line = Geometry::LineString {
        coordinates: vec![Position::XY([1_000., 0.]), Position::XY([49_000., 0.])],
    };

    // Essay §07 paired-drop counterexample: an established fall at x=12,000 with 1,500 m
    // uncertainty must stay near x=12,000 even when the fine map reveals a much stronger site at
    // x=35,000.
    let named_id = Id::from_name("known-falls-a");
    let known_a = Subject::new(
        named_id,
        "toy-system",
        Geometry::Point {
            coordinates: Position::XY([12_000., 0.]),
        },
        ToyDomain {
            magnitude: 30.,
            tier: 1,
            shaped_at_m: None,
        },
    )
    .with_anchor(CarrierAnchor::course_point(
        Id::from_name("toy-course"),
        11_000. / 48_000.,
    ))
    .with_uncertainty(1_500.)
    .with_radii(Radii::of_extent(400.).with_localize(1_600.));
    let parent_set = SubjectSet::from_subjects(vec![known_a]);

    let fine_scale = scale_of(frame, 200., 8);
    let fine_fam = ToyFamily {
        line: line.clone(),
        budget: 40.,
        spacing_m: 4_000.,
        concentration: 0.5,
        favoured_x: Some(35_000.),
        detail_m: fine_scale.detail_m,
    };
    let resolved = resolve(&fine_fam, &k, fine_scale, Some(&parent_set), Vec::new()).unwrap();
    let settled_a = resolved
        .records
        .iter()
        .find(|r| r.subject.place_id == named_id)
        .expect("established place A must survive");
    assert!(
        (settled_a.subject.locus_point()[0] - 12_000.).abs() <= 1_500.,
        "named place A must stay put within its uncertainty rather than migrating to x=35,000, got {:?}",
        settled_a.subject.locus_point()
    );

    // Budget accounting: known place A (magnitude 30) accounts for 30 of the 40 budget on the
    // newly opened distribution, leaving only <= 10 open budget.
    let dist = resolved
        .records
        .iter()
        .find(|r| r.subject.is_distribution())
        .unwrap();
    let d_role = dist.subject.roles.distribution.as_ref().unwrap();
    assert!((d_role.claimed - 30.).abs() < 1e-6);
    assert!((d_role.open_budget() - 10.).abs() < 1e-6);

    // Longer river at identical spacing holds more occurrences, not artificially taller ones.
    let long_line = Geometry::LineString {
        coordinates: vec![Position::XY([1_000., 0.]), Position::XY([97_000., 0.])],
    };
    let short_fam = ToyFamily {
        line,
        budget: 120.,
        spacing_m: 4_000.,
        concentration: 0.25,
        favoured_x: None,
        detail_m: 25.,
    };
    let long_fam = ToyFamily {
        line: long_line,
        budget: 240.,
        spacing_m: 4_000.,
        concentration: 0.25,
        favoured_x: None,
        detail_m: 25.,
    };
    let wide_frame = Bounds(0., -5_000., 100_000., 5_000.);
    let s_res = resolve(
        &short_fam,
        &k,
        scale_of(wide_frame, 200., 8),
        None,
        Vec::new(),
    )
    .unwrap();
    let l_res = resolve(
        &long_fam,
        &k,
        scale_of(wide_frame, 200., 8),
        None,
        Vec::new(),
    )
    .unwrap();
    let s_sys = s_res
        .records
        .iter()
        .filter(|r| r.subject.kind == "toy-system")
        .count();
    let l_sys = l_res
        .records
        .iter()
        .filter(|r| r.subject.kind == "toy-system")
        .count();
    assert!(
        l_sys > s_sys,
        "twice as long a support with twice the total descent at fixed spacing must localize more occurrences ({l_sys} vs {s_sys})"
    );

    // ByteStore persistence round-trips cleanly.
    let store: Arc<dyn crate::store::ByteStore> = MemoryStore::new();
    s_res
        .set
        .write_beside(store.as_ref(), FamilyKey::Cascades, "test_water")
        .unwrap();
    let load = || {
        SubjectSet::<ToyDomain>::load_beside(store.clone(), FamilyKey::Cascades, "test_water", None)
            .unwrap()
    };
    assert_eq!(load(), s_res.set);
    // A product made again with none leaves none of its old ones behind.
    SubjectSet::<ToyDomain>::default()
        .write_beside(store.as_ref(), FamilyKey::Cascades, "test_water")
        .unwrap();
    assert!(load().is_empty());
}

#[test]
fn multi_part_courses_shifted_carriers_and_authored_tolerances_behave_cleanly() {
    let k = NativeGeos::new(0.01).unwrap();
    // Multi-part river interrupted by a lake gap between x=20,000 and x=30,000.
    let split_river = Geometry::MultiLineString {
        coordinates: vec![
            vec![Position::XY([0., 0.]), Position::XY([20_000., 0.])],
            vec![Position::XY([30_000., 0.]), Position::XY([50_000., 0.])],
        ],
    };
    let (p_first, _) = sample_line_fraction(&split_river, 0.25).unwrap();
    let (p_second, _) = sample_line_fraction(&split_river, 0.75).unwrap();
    assert!((p_first[0] - 10_000.).abs() < 1.);
    assert!((p_second[0] - 40_000.).abs() < 1.);
    assert!(
        slice_line_fraction(&split_river, 0.70, 0.90).is_some(),
        "second piece of a lake-interrupted river must slice cleanly"
    );

    // Shifted carrier: generated occurrence settles onto the nearest valid point of the shifted
    // river when fine course moved 600 m south outside a 400 m slack, whereas an authored
    // occurrence strictly respects its tolerance.
    let shifted_river = Geometry::LineString {
        coordinates: vec![Position::XY([0., -600.]), Position::XY([20_000., -600.])],
    };
    let gen_subj = Subject::new(
        Id::from_name("gen-fall"),
        "toy-system",
        Geometry::Point {
            coordinates: Position::XY([10_000., 0.]),
        },
        ToyDomain {
            magnitude: 20.,
            tier: 1,
            shaped_at_m: None,
        },
    )
    .with_uncertainty(400.)
    .with_radii(Radii::of_extent(200.).with_localize(800.));

    let auth_subj = Subject::new(
        Id::from_name("authored-fall"),
        "toy-system",
        Geometry::Point {
            coordinates: Position::XY([15_000., 0.]),
        },
        ToyDomain {
            magnitude: 20.,
            tier: 1,
            shaped_at_m: None,
        },
    )
    .with_authority(Authority::Required)
    .with_uncertainty(300.)
    .with_radii(Radii::of_extent(200.).with_localize(800.));

    let parent = SubjectSet::from_subjects(vec![gen_subj]);
    let frame = Bounds(0., -2_000., 20_000., 2_000.);
    let fam = ToyFamily {
        line: shifted_river,
        budget: 0.,
        spacing_m: 5_000.,
        concentration: 0.5,
        favoured_x: None,
        detail_m: 20.,
    };
    let out = resolve(
        &fam,
        &k,
        scale_of(frame, 160., 8),
        Some(&parent),
        vec![auth_subj],
    )
    .unwrap();
    let gen_after = out
        .records
        .iter()
        .find(|r| r.subject.place_id == Id::from_name("gen-fall"))
        .unwrap();
    assert!((gen_after.subject.locus_point()[1] + 600.).abs() < 1.);
    assert!((gen_after.subject.locus_point()[0] - 10_000.).abs() < 500.);

    let auth_after = out
        .records
        .iter()
        .find(|r| r.subject.place_id == Id::from_name("authored-fall"))
        .unwrap();
    assert_eq!(
        auth_after.subject.locus_point(),
        [15_000., 0.],
        "authored requirement must never wander beyond its authored tolerance"
    );
}

#[test]
fn presences_respect_shaped_effect_footprints_and_occupied_bodies() {
    let k = NativeGeos::new(0.01).unwrap();
    let plume = rectangle(Bounds(0., -600., 3_000., 600.));
    let falls = Presence {
        place_id: Id::from_name("great-falls"),
        family: FamilyKey::Cascades,
        kind: "waterfall".into(),
        at: [0., 0.],
        body: Some(rectangle(Bounds(-80., -80., 80., 80.))),
        effects: vec![Effect::new(EffectMedium::Spray, [0., 0.], 3_000., 1.0).with_footprint(plume)],
    };
    let seen = Presences::gather([vec![falls]]);
    let spray = |p: Point| {
        seen.strongest(&k, EffectMedium::Spray, p)
            .unwrap()
            .map(|(_, s)| s)
    };
    let near = spray([500., 0.]).expect("spray is felt downwind");
    let far = spray([2_500., 0.]).expect("spray is felt downwind");
    assert!(near > far && far > 0.);
    assert_eq!(spray([-500., 0.]), None);
    assert_eq!(spray([500., 900.]), None);
    assert_eq!(seen.occupying(&k, [10., 10.]).unwrap().len(), 1);
    assert!(seen.occupying(&k, [500., 0.]).unwrap().is_empty());
}

#[test]
fn organizers_and_shapers_satisfy_core_geometric_contracts() {
    let k = NativeGeos::new(0.01).unwrap();

    // 1. Course organizer detects multi-drop cataract cluster via PrefixProfile.
    let reach = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([4_000., 0.])],
    };
    let mut prof = PrefixProfile::new();
    let segs = organize_along_course(
        Id::from_name("steep-river"),
        &reach,
        &mut prof,
        &Occupied::new(),
        &CourseOrganizeSpec {
            station_step_m: 40.,
            short_window_m: 120.,
            background_window_m: 1_200.,
            min_impulse: 8.,
            min_sustained_rate: 0.03,
            impulse_contrast: 1.8,
            modifier_step_weight: 0.5,
            recovery_gap_m: 450.,
            min_separation_m: 300.,
        },
        &|pt, _| {
            let d1 = if pt[0] > 1_200. { -18. } else { 0. };
            let d2 = if pt[0] > 1_500. { -16. } else { 0. };
            Ok(CourseStationSample {
                value: 300. - 0.004 * pt[0] + d1 + d2,
                modifier: if pt[0] < 1_220. { 0.85 } else { 0.45 },
                width_m: 40.,
            })
        },
    )
    .unwrap();
    assert!(
        segs.iter()
            .any(|s| s.regime == CourseRegime::SteppedCluster),
        "two closely spaced 16-18 m drops must organize into a SteppedCluster, got {segs:?}"
    );

    // 2. Anisotropic fracture network organizer allows close along-strike vents while blocking close cross-strike peers.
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
    assert!(net_out.sites.iter().all(|s| s.point[1].abs() < 1.));

    // 3. Modulated corridor shaper + island-split transverse crest + non-circular transverse scarp.
    let river = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([600., 0.])],
    };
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
    assert!(matches!(crest, Geometry::MultiLineString { .. }));

    let scarp = carve_transverse_scarp(TransverseScarpProfile {
        crest_center: [300., 0.],
        downslope_dir: [1., 0.],
        corridor_width_m: 50.,
        drop_m: 24.,
        base_incision_m: 12.,
        rim_competence: 0.85,
        recession_length_m: 480.,
    });
    let valley = carve_valley_corridor(
        Geometry::LineString {
            coordinates: vec![Position::XY([0., 0.]), Position::XY([1_000., 0.])],
        },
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
    let eff_h = |x: f64| 200. - 0.055 * (x - 300.) + works.displacement([x, 0.]).unwrap();
    assert!(eff_h(270.) - eff_h(330.) > 24.);
    let mut prev_h = eff_h(330.);
    for step in 1..=26 {
        let x = 330. + (step as f64) * 20.;
        let h = eff_h(x);
        assert!(h <= prev_h + 1.5);
        prev_h = h.min(prev_h);
    }
}

#[test]
fn compositional_locus_realizer_and_profile_stretch_decomposer_produce_non_uniform_assemblies() {
    let k = NativeGeos::new(0.01).unwrap();
    let course = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([1_000., 0.])],
    };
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
    assert!(matches!(
        realized.crest_geometry,
        Geometry::MultiLineString { .. }
    ));
    assert!(realized.recession_gorge_axis.is_none());
    assert!(
        realized.earthworks.iter().any(|e| e.displacement_m > 0.)
            && realized.earthworks.iter().any(|e| e.displacement_m < 0.)
    );

    let steps = decompose_course_stretch(
        &StretchDecomposeSpec {
            seed: 77,
            whole_id: Id::from_name("stepped-stretch"),
            course: &course,
            course_len_m: 1_000.,
            start_frac: 0.25,
            end_frac: 0.75,
            total_drop_m: 24.,
            corridor_width_m: 32.,
            part_m: 20.,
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
            && steps.iter().any(|s| (s.point[0] - 580.).abs() <= 14.)
    );
}

#[test]
fn empty_articulation_leaves_subject_unbuilt_so_child_map_articulates_it() {
    struct DeferringFamily {
        ready: bool,
    }
    impl Family for DeferringFamily {
        type Domain = ToyDomain;
        type Ground = ToyGround;
        const KEY: FamilyKey = FamilyKey::Cascades;

        fn distributions(
            &self,
            _scale: ScaleContext,
        ) -> Result<Vec<DistributionSpec<ToyDomain>>, String> {
            Ok(Vec::new())
        }
        fn radii(&self, _: &Subject<ToyDomain>, _: f64) -> Radii {
            Radii::of_extent(400.)
        }
        fn sites(&self, search: &Search<'_, ToyDomain>) -> Result<Vec<Site>, String> {
            Ok(vec![Site {
                point: search.at,
                anchor: CarrierAnchor::Free,
                weight: 1.,
                bearing_rad: 0.,
            }])
        }
        fn localize(
            &self,
            _: Id,
            _: &Subject<ToyDomain>,
            magnitude: f64,
            site: &Site,
        ) -> Result<Occurrence<ToyDomain>, String> {
            Ok(Occurrence {
                kind: "toy".into(),
                at: site.point,
                geometry: Geometry::Point {
                    coordinates: Position::XY(site.point),
                },
                anchor: site.anchor,
                stretch: None,
                radii: Radii::of_extent(400.),
                salience: Salience::Landmark,
                domain: ToyDomain {
                    magnitude,
                    tier: 1,
                    shaped_at_m: None,
                },
            })
        }
        fn articulate(
            &self,
            subject: &mut Subject<ToyDomain>,
        ) -> Result<Articulation<ToyGround>, String> {
            if !self.ready {
                return Ok(Articulation::default());
            }
            Ok(Articulation {
                body: Some(Body::new(
                    rectangle(Bounds(
                        subject.locus_point()[0] - 80.,
                        subject.locus_point()[1] - 80.,
                        subject.locus_point()[0] + 80.,
                        subject.locus_point()[1] + 80.,
                    )),
                    400.,
                )),
                ground: vec![ToyGround {
                    id: subject.place_id,
                    extent_m: 400.,
                }],
            })
        }
        fn settle(&self, _: &mut Subject<ToyDomain>, _: &Site) -> Result<(), String> {
            Ok(())
        }
        fn decompose(&self, _: &Subject<ToyDomain>) -> Result<Vec<Occurrence<ToyDomain>>, String> {
            Ok(Vec::new())
        }
        fn effects(&self, _: &Subject<ToyDomain>) -> Result<Vec<Effect>, String> {
            Ok(Vec::new())
        }
        fn effect_footprint(
            &self,
            _: &Subject<ToyDomain>,
            _: &Effect,
        ) -> Result<Option<Geometry>, String> {
            Ok(None)
        }
        fn accounted_budget(&self, _: &Subject<ToyDomain>) -> f64 {
            0.
        }
    }

    let k = NativeGeos::new(0.01).unwrap();
    let frame = Bounds(0., 0., 4_000., 4_000.);
    let id = Id::from_name("edge-clipped-subject");
    let known = Subject::new(
        id,
        "toy",
        Geometry::Point {
            coordinates: Position::XY([2_000., 2_000.]),
        },
        ToyDomain::default(),
    )
    .with_radii(Radii::of_extent(400.));

    let parent = resolve(
        &DeferringFamily { ready: false },
        &k,
        scale_of(frame, 100., 1),
        None,
        vec![known],
    )
    .unwrap();
    let held = parent.set.get(id).unwrap().unwrap();
    assert!(
        !held.articulated && parent.ground.is_empty(),
        "empty articulation must not mark subject built"
    );

    let child = resolve(
        &DeferringFamily { ready: true },
        &k,
        scale_of(frame, 25., 1),
        Some(&parent.set),
        Vec::new(),
    )
    .unwrap();
    let built = child.set.get(id).unwrap().unwrap();
    assert!(built.articulated && built.roles.body.is_some());
    assert_eq!(child.ground.len(), 1);
}

#[test]
fn off_screen_effects_reach_across_border_and_off_screen_settled_occurrences_never_duplicate() {
    use crate::resolution::RoleSet;
    let k = NativeGeos::new(0.01).unwrap();
    let line = Geometry::LineString {
        coordinates: vec![Position::XY([0., 0.]), Position::XY([500_000., 0.])],
    };
    let fam = ToyFamily {
        line: line.clone(),
        budget: 45.,
        spacing_m: 8_000.,
        concentration: 0.5,
        favoured_x: None,
        detail_m: 30.,
    };
    let parent_frame = Bounds(0., -10_000., 500_000., 10_000.);
    let parent_scale = scale_of(parent_frame, 200., 4);
    let initial_parent = resolve(&fam, &k, parent_scale, None, Vec::new()).unwrap();

    // Pick an occurrence established inside child_frame [100..145 km] on the parent, and relocate
    // its settled parent site off-screen to x = 93 km (simulating a parent search settling outside
    // the child crop).
    let child_frame = Bounds(100_000., -5_000., 145_000., 5_000.);
    let mut parent_subjects = initial_parent.set.all().unwrap();
    let target_idx = parent_subjects
        .iter()
        .position(|s| {
            !s.is_distribution() && s.locus_point()[0] >= 103_000. && s.locus_point()[0] <= 142_000.
        })
        .expect("parent establishes at least one occurrence inside [103..142 km]");
    let settled_id = parent_subjects[target_idx].place_id;
    parent_subjects[target_idx].geometry = Geometry::Point {
        coordinates: Position::XY([93_000., 0.]),
    };
    parent_subjects[target_idx].roles.locus =
        Some(crate::resolution::container::Locus::new([93_000., 0.], 25.));
    parent_subjects[target_idx].roles.body = None;
    parent_subjects[target_idx].roles.effects.clear();
    // Off-screen landmark at x = 97.5 km whose Heat (9 km) and Spray (5.5 km) reach into child_frame.
    let aura_id = Id::from_name("off-screen-volcanic-falls");
    let mut aura_roles = RoleSet::default().with_locus([97_500., 0.], 15.);
    aura_roles.effects = vec![
        Effect::new(EffectMedium::Heat, [97_500., 0.], 9_000., 1.0),
        Effect::new(EffectMedium::Spray, [97_500., 0.], 5_500., 0.85),
    ];
    let mut aura_subj = Subject::new(
        aura_id,
        "toy-system",
        Geometry::Point {
            coordinates: Position::XY([97_500., 0.]),
        },
        ToyDomain {
            magnitude: 25.,
            tier: 1,
            shaped_at_m: None,
        },
    )
    .with_roles(aura_roles)
    .with_radii(Radii::of_extent(300.).with_localize(600.));
    aura_subj.articulated = true;
    parent_subjects.push(aura_subj);

    // Populate 180 distant subjects at [300..490 km] so the SpatialSet spans multiple Morton chunks.
    for i in 0..180 {
        let x = 300_000. + f64::from(i) * 1_000.;
        parent_subjects.push(
            Subject::new(
                Id::from_name(&format!("distant-{i}")),
                "toy-system",
                Geometry::Point {
                    coordinates: Position::XY([x, 0.]),
                },
                ToyDomain {
                    magnitude: 10.,
                    tier: 2,
                    shaped_at_m: None,
                },
            )
            .with_roles(RoleSet::default().with_locus([x, 0.], 30.))
            .with_radii(Radii::of_extent(120.).with_localize(300.)),
        );
    }

    let store = MemoryStore::new();
    let parent_set = SubjectSet::from_subjects(parent_subjects);
    parent_set.write_to(store.as_ref(), "parent.avpk").unwrap();

    store.reset_stats();
    let lazy_parent = SubjectSet::<ToyDomain>::load_from(
        store.clone(),
        "parent.avpk",
        Some(Bounds(99_000., -6_000., 146_000., 6_000.)),
    )
    .unwrap();
    assert_eq!(
        store.range_reads(),
        1,
        "opening parent SubjectSet lazily must read only the pack header (0 chunk reads)"
    );
    assert!(
        lazy_parent.contains_id(settled_id),
        "header id_index must know off-screen settled occurrence with 0 chunk reads"
    );
    assert_eq!(store.range_reads(), 1);

    store.reset_stats();
    let child_res = resolve(
        &fam,
        &k,
        scale_of(child_frame, 40., 4),
        Some(&lazy_parent),
        Vec::new(),
    )
    .unwrap();
    assert!(
        store.range_reads() <= 2,
        "child resolve must fault only intersecting chunks, read {} ranges",
        store.range_reads()
    );
    assert!(
        !child_res
            .records
            .iter()
            .any(|r| r.subject.place_id == settled_id),
        "occurrence that already settled off-screen on parent must never duplicate inside child crop"
    );

    let seen = Presences::gather([child_res.set.presences(FamilyKey::Cascades).unwrap()]);
    assert!(
        seen.strongest(&k, EffectMedium::Heat, [101_500., 0.])
            .unwrap()
            .is_some(),
        "off-screen volcano Heat aura must reach across child border into Presences"
    );
    assert!(
        seen.strongest(&k, EffectMedium::Spray, [101_500., 0.])
            .unwrap()
            .is_some(),
        "off-screen waterfall Spray aura must reach across child border into Presences"
    );
}
