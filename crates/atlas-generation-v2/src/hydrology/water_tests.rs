use super::*;
use crate::geography::{Owned, Upstream};
use atlas_spatial::geometry::NativeGeos;

const SPACING: f64 = 10_000.;
/// The sea along the southern edge, this many metres deep into the map.
const SHORE: f64 = 20_000.;

/// A 600 × 400 km world sampled every 10 km: land north of the southern shore.
fn domain<'a>(k: &'a NativeGeos, site: impl Fn(Point) -> Site + 'a) -> Domain<'a> {
    let bounds = Bounds(0., 0., 600_000., 400_000.);
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: SPACING,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, SPACING, 1, false, false),
        lineage: Lineage::of_world(11),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(move |p| Ok(site(p))),
    }
}
fn ground(p: Point, height: f64, rain: f64, temperature_c: f64) -> Site {
    Site {
        height: if p[1] < SHORE { -50. } else { height },
        coast: p[1] - SHORE,
        inland_sea: false,
        permeability: 0.35,
        hardness: 0.5,
        crater: false,
        climate: HydroClimate {
            temperature_c,
            seasonal_range_c: 12.,
            rainfall_mm_year: rain,
            ..Default::default()
        },
        ..Site::default()
    }
}
fn run(d: &Domain<'_>) -> WaterNetwork {
    run_after(d, &IceGeography::default())
}
fn run_after(d: &Domain<'_>, ice: &IceGeography) -> WaterNetwork {
    let up = Upstream::of(WaterNetwork::ID).with(ice);
    WaterNetwork::generate(d, &up, 3, &WaterControls::default(), None).unwrap()
}
/// A plain rising gently north from the sea with an 80 m hollow, 40 km across its
/// steepest part, in the middle of its upper half.
fn hollow(p: Point) -> f64 {
    let r2 = (p[0] - 300_000.).powi(2) + (p[1] - 260_000.).powi(2);
    p[1] * 0.0008 + 60. - 80. * (-r2 / (2. * 40_000f64.powi(2))).exp()
}
fn lake_area(k: &NativeGeos, w: &WaterNetwork) -> f64 {
    w.lakes
        .iter()
        .map(|l| atlas_map::spatial::SpatialKernel::area(k, &l.geometry).unwrap())
        .sum()
}

/// The same hollow holds what its water allows: in a wet climate a lake full to its rim
/// that spills on; in a semi-dry one a smaller closed, saline lake; in a desert no lake
/// at all, only a salt pan where its rivers die.
#[test]
fn a_hollow_fills_by_its_water_balance() {
    let k = NativeGeos::new(0.01).unwrap();
    let wet = run(&domain(&k, |p| ground(p, hollow(p), 1400., 8.)));
    let dry = run(&domain(&k, |p| ground(p, hollow(p), 380., 20.)));
    let desert = run(&domain(&k, |p| ground(p, hollow(p), 90., 26.)));
    assert!(wet.lakes.iter().any(|l| l.spill.is_some() && !l.saline));
    assert!(dry.lakes.iter().all(|l| l.spill.is_none() && l.saline));
    assert!(!dry.lakes.is_empty());
    assert!(
        lake_area(&k, &dry) < 0.8 * lake_area(&k, &wet),
        "closed lake {:.0} km² against open {:.0} km²",
        lake_area(&k, &dry) / 1e6,
        lake_area(&k, &wet) / 1e6
    );
    assert!(desert.lakes.is_empty());
    assert!(desert.landforms.iter().any(|f| f.kind == "salt-pan"));
}

/// A hollow too dry for a lake today held one in the wetter pluvial: its dry bed and old
/// shoreline remain. Without that past, they do not.
#[test]
fn a_dry_hollow_keeps_the_bed_and_shore_of_its_pluvial_lake() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| ground(p, hollow(p), 300., 22.));
    let ice = IceGeography::default();
    let past = crate::past::WorldPast::draw(
        3,
        &crate::past::PastControls {
            pluvial: 1.,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let with = |past: Option<&crate::past::WorldPast>| {
        let up = Upstream::of(WaterNetwork::ID).with(&ice);
        let up = match past {
            Some(p) => up.with(p),
            None => up,
        };
        WaterNetwork::generate(&d, &up, 3, &WaterControls::default(), None).unwrap()
    };
    let kinds =
        |w: &WaterNetwork, kind: &str| w.landforms.iter().filter(|f| f.kind == kind).count();
    let remembered = with(Some(&past));
    assert!(
        kinds(&remembered, "pluvial-lake-bed") > 0,
        "no dry pluvial bed"
    );
    assert!(kinds(&remembered, "old-shoreline") > 0, "no old shoreline");
    let forgotten = with(None);
    assert_eq!(kinds(&forgotten, "pluvial-lake-bed"), 0);
}

/// Where the great cold lowered the sea, rivers cut on across the bared shelf: drowned
/// valleys run from their mouths down the sea floor. Where the old warm sea stood higher,
/// the low land along the coast keeps its raised shore. A world without that past keeps
/// neither.
#[test]
fn the_seas_past_levels_leave_drowned_valleys_and_raised_shores() {
    let k = NativeGeos::new(0.01).unwrap();
    // A shelf falling 1 m in 100 to 200 m deep, and a plain rising gently from the shore.
    let shelf = |p: Point| {
        let mut s = ground(p, 2. + (p[1] - SHORE) * 0.0004, 1000., 12.);
        if p[1] < SHORE {
            s.height = -(SHORE - p[1]) * 0.01;
        }
        s
    };
    let d = domain(&k, shelf);
    let ice = IceGeography::default();
    let past = crate::past::WorldPast::typical();
    let low = past
        .episode(crate::past::EpisodeKind::GlacialMaximum)
        .unwrap()
        .sea_level_m;
    let with = |past: Option<&crate::past::WorldPast>| {
        let up = Upstream::of(WaterNetwork::ID).with(&ice);
        let up = match past {
            Some(p) => up.with(p),
            None => up,
        };
        WaterNetwork::generate(&d, &up, 3, &WaterControls::default(), None).unwrap()
    };
    let remembered = with(Some(&past));
    let valleys: Vec<_> = remembered
        .landforms
        .iter()
        .filter(|f| f.kind == "drowned-valley")
        .collect();
    assert!(!valleys.is_empty(), "no drowned valleys");
    for v in &valleys {
        let path = crate::spatial::trace_paths(&v.geometry).concat();
        let (start, end) = (xy(path[0]), xy(*path.last().unwrap()));
        let (top, bottom) = (
            (d.sample)(start).unwrap().height,
            (d.sample)(end).unwrap().height,
        );
        assert!(
            bottom < top - 50.,
            "valley falls only {top:.0} to {bottom:.0} m"
        );
        assert!(
            bottom > low - 20.,
            "valley runs past the low shore to {bottom:.0} m"
        );
    }
    assert!(
        remembered
            .landforms
            .iter()
            .any(|f| f.kind == "raised-shore"),
        "no raised shore"
    );
    let forgotten = with(None);
    assert!(!forgotten
        .landforms
        .iter()
        .any(|f| f.kind == "drowned-valley" || f.kind == "raised-shore"));
}

/// A valley's trunk is one river from near its head to the sea, and its side streams
/// end where they join it, instead of the trunk breaking at every confluence.
#[test]
fn a_trunk_river_runs_whole_from_source_to_sea() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| {
        ground(
            p,
            p[1] * 0.002 + (p[0] - 300_000.).abs() * 0.004,
            1200.,
            10.,
        )
    });
    let water = run(&d);
    let trunk = water
        .reaches
        .iter()
        .filter(|r| r.downstream.is_none())
        .max_by(|a, b| a.contributing_area_m2.total_cmp(&b.contributing_area_m2))
        .expect("the valley drains to the sea");
    let length = atlas_map::spatial::SpatialKernel::length(&k, &trunk.geometry).unwrap();
    let tributaries = water
        .reaches
        .iter()
        .filter(|r| r.downstream == Some(trunk.id))
        .count();
    assert!(length > 250_000., "trunk runs {:.0} km", length / 1e3);
    assert!(tributaries >= 3, "{tributaries} tributaries join the trunk");
    // The trunk winds rather than ruling a line between stations, and every tributary
    // still ends on it.
    let ends = |g: &Geometry| {
        let line = crate::spatial::trace_paths(g).remove(0);
        [xy(line[0]), xy(*line.last().unwrap())]
    };
    let [a, b] = ends(&trunk.geometry);
    let sinuosity = length / (b[0] - a[0]).hypot(b[1] - a[1]);
    assert!(sinuosity > 1.1, "trunk sinuosity {sinuosity:.3}");
    for r in water
        .reaches
        .iter()
        .filter(|r| r.downstream == Some(trunk.id))
    {
        let [_, end] = ends(&r.geometry);
        let gap =
            atlas_map::spatial::SpatialKernel::distance(&k, &trunk.geometry, &point(end)).unwrap();
        assert!(gap < 1., "a tributary ends {gap:.0} m from the trunk");
        // A tributary carries its own water, not the trunk's at the junction.
        assert!(
            r.contributing_area_m2 < 0.6 * trunk.contributing_area_m2 && r.width_m < trunk.width_m,
            "a tributary drains {:.0} km² and is {:.0} m wide; the trunk {:.0} km² and {:.0} m",
            r.contributing_area_m2 / 1e6,
            r.width_m,
            trunk.contributing_area_m2 / 1e6,
            trunk.width_m
        );
    }
}

fn valley(p: Point) -> f64 {
    p[1] * 0.002 + (p[0] - 300_000.).abs() * 0.004
}
/// Streams per kilometre of river drawn.
fn stream_density(k: &NativeGeos, w: &WaterNetwork) -> f64 {
    let streams = w.landforms.iter().filter(|f| f.kind == "stream").count() as f64;
    let rivers: f64 = w
        .reaches
        .iter()
        .map(|r| atlas_map::spatial::SpatialKernel::length(k, &r.geometry).unwrap())
        .sum();
    streams / (rivers / 1e3).max(1.)
}

/// Wet country is laced with branching streams; the same ground in a dry climate has
/// fewer rivers and fewer streams along them.
#[test]
fn wet_ground_grows_denser_stream_trees_than_dry() {
    let k = NativeGeos::new(0.01).unwrap();
    let wet = run(&domain(&k, |p| ground(p, valley(p), 1500., 10.)));
    let dry = run(&domain(&k, |p| ground(p, valley(p), 420., 10.)));
    assert!(wet.landforms.iter().any(|f| f.kind == "stream"));
    assert!(
        wet.reaches.len() > dry.reaches.len(),
        "{} vs {} rivers",
        wet.reaches.len(),
        dry.reaches.len()
    );
    let [w, d] = [stream_density(&k, &wet), stream_density(&k, &dry)];
    assert!(w > 1.5 * d, "{w:.3} vs {d:.3} streams per km");
}

/// A modest river from a wet upland loses water through its bed crossing dry, permeable
/// lowland, reaching the sea much shrunk or not at all.
#[test]
fn rivers_shrink_crossing_dry_permeable_ground() {
    let k = NativeGeos::new(0.01).unwrap();
    // A wet upland 160 km across at the valley's head; desert everywhere else.
    let upland = |p: Point| p[1] > 330_000. && (p[0] - 300_000.).abs() < 80_000.;
    let d = domain(&k, |p| {
        let mut s = ground(p, valley(p), if upland(p) { 1800. } else { 60. }, 18.);
        s.permeability = if upland(p) { 0.3 } else { 0.95 };
        s
    });
    let water = run(&d);
    // What the upland alone yields at the drainage's own runoff rule.
    let site = ground([300_000., 300_000.], 0., 1800., 18.);
    let evap = (site.climate.temperature_c + 8.).max(0.) * 11.;
    let yield_m = (1800. - evap) / 1000. * (1. - 0.66 * 0.3);
    let upland_q = 160_000. * 70_000. * yield_m / SECONDS_YEAR;
    let to_sea: f64 = water
        .reaches
        .iter()
        .filter(|r| r.downstream.is_none() && matches!(r.outlet.kind, OutletKind::Ocean))
        .map(|r| r.runoff_m3_s)
        .sum();
    assert!(
        to_sea < 0.5 * upland_q,
        "{to_sea:.0} m³/s reach the sea of {upland_q:.0} m³/s the uplands yield"
    );
}

/// Mean metres the ground moved over stations whose centres satisfy `within`.
fn moved_where(r: &Reshaping, within: impl Fn(Point) -> bool) -> f64 {
    let g = r.grid;
    let [sx, sy] = g.step();
    let picked: Vec<f64> = (0..r.moved.len())
        .filter(|&i| {
            within([
                g.bounds.0 + ((i % g.cols) as f64 + 0.5) * sx,
                g.bounds.1 + ((i / g.cols) as f64 + 0.5) * sy,
            ])
        })
        .map(|i| f64::from(r.moved[i]))
        .collect();
    picked.iter().sum::<f64>() / picked.len().max(1) as f64
}
/// Mountains rising steeply from the north edge onto a gentle plain that runs to the
/// southern sea.
fn front(p: Point) -> f64 {
    let plain = p[1] * 0.0004;
    plain + ((p[1] - 250_000.) * 0.02).max(0.) + (p[0] / 31_000.).sin().abs() * 40.
}

/// Running water wears the mountains down far more than the plain, lays fans where its
/// streams leave the mountains and alluvium across the plain, and leaves the uplands
/// dissected into valleys.
#[test]
fn water_wears_mountains_and_lays_fans_and_plains() {
    let k = NativeGeos::new(0.01).unwrap();
    let water = run(&domain(&k, |p| ground(p, front(p), 1400., 12.)));
    let r = water
        .reshaping
        .as_deref()
        .expect("water reshapes the ground");
    let mountains = moved_where(r, |p| p[1] > 300_000.);
    let plain = moved_where(r, |p| p[1] > 60_000. && p[1] < 200_000.);
    assert!(
        mountains < plain - 20.,
        "mountains moved {mountains:.0} m, plain {plain:.0} m"
    );
    assert!(r.texture.contains(&Texture::Dissection));
    assert!(r.deposit.contains(&Some(Deposit::Fan)), "{:?}", deposits(r));
    assert!(
        r.deposit.contains(&Some(Deposit::Alluvium)),
        "{:?}",
        deposits(r)
    );
    // The landforms are named on the map where the deposits lie.
    let kinds: Vec<&str> = water.landforms.iter().map(|f| f.kind.as_str()).collect();
    assert!(
        kinds.contains(&"alluvial-fan") && kinds.contains(&"alluvial-plain"),
        "{kinds:?}"
    );
    // What the rivers carried to the sea built land at their mouths.
    assert!(kinds.contains(&"emergent-shore"), "{kinds:?}");
}
fn deposits(r: &Reshaping) -> std::collections::BTreeMap<String, usize> {
    let mut count = std::collections::BTreeMap::new();
    for d in &r.deposit {
        *count.entry(format!("{d:?}")).or_insert(0) += 1;
    }
    count
}

/// The same mountains are worn further in a wet climate than a dry one, and weak rock
/// further than hard.
#[test]
fn wet_climates_and_weak_rock_wear_further() {
    let k = NativeGeos::new(0.01).unwrap();
    let worn = |rain: f64, permeability: f64| {
        let water = run(&domain(&k, |p| {
            let mut s = ground(p, front(p), rain, 12.);
            s.permeability = permeability;
            s
        }));
        moved_where(water.reshaping.as_deref().unwrap(), |p| p[1] > 300_000.)
    };
    let [wet, dry] = [worn(1800., 0.5), worn(500., 0.5)];
    assert!(
        wet < dry - 10.,
        "wet mountains moved {wet:.0} m, dry {dry:.0} m"
    );
    let [weak, hard] = [worn(1400., 0.7), worn(1400., 0.16)];
    assert!(
        weak < hard - 10.,
        "weak rock moved {weak:.0} m, hard {hard:.0} m"
    );
}

/// A closed basin fed from wet mountains fills with its rivers' sediment, laid flat as
/// lake bed; wet soluble rock is pitted into karst.
#[test]
fn closed_basins_fill_flat_and_soluble_rock_turns_karst() {
    let k = NativeGeos::new(0.01).unwrap();
    let basin = |p: Point| {
        let r2 = (p[0] - 300_000.).powi(2) + (p[1] - 200_000.).powi(2);
        900. - 700. * (-r2 / (2. * 90_000f64.powi(2))).exp()
    };
    let dry = run(&domain(&k, |p| ground(p, basin(p), 380., 20.)));
    let r = dry.reshaping.as_deref().unwrap();
    assert!(
        r.deposit.contains(&Some(Deposit::LakeBed)),
        "{:?}",
        deposits(r)
    );
    let wet_limestone = run(&domain(&k, |p| {
        let mut s = ground(p, front(p), 1600., 14.);
        s.permeability = 0.82;
        s
    }));
    assert!(wet_limestone
        .reshaping
        .as_deref()
        .unwrap()
        .texture
        .contains(&Texture::Karst));
}

/// Ground relict ice once covered is scoured into hollows, and a wet climate fills them:
/// a smooth plain holds no lakes of its own, the same plain after relict ice is dotted
/// with them.
#[test]
fn relict_ice_scours_hollows_that_fill_as_lakes() {
    let k = NativeGeos::new(0.01).unwrap();
    // Cool and wet upland shield, too warm for ice today but within relict glaciation's
    // reach, high enough to remain dry land after glacial scouring and depression.
    let d = domain(&k, |p| ground(p, 400. + p[1] * 0.0008, 1200., 6.));
    let ice = IceGeography::generate(
        &d,
        3,
        &IceControls::default(),
        &crate::past::WorldPast::typical(),
        None,
    )
    .unwrap();
    assert!(ice.records.iter().any(|f| f.kind == "relict-icefield"));
    let reshaped = ice
        .reshaping
        .as_deref()
        .expect("relict ice reshapes the ground");
    assert!(reshaped.texture.contains(&Texture::Scour));
    let bare = run(&d);
    let scoured = run_after(&d, &ice);
    assert!(
        scoured.lakes.len() >= bare.lakes.len() + 3,
        "{} lakes after relict ice, {} without",
        scoured.lakes.len(),
        bare.lakes.len()
    );
}

/// Ground depressed below sea level by ice or marked `drowned-ground` must never carry
/// submarine rivers, lakes, or floodplains; all published river stages stay nonnegative.
#[test]
fn post_ice_drowned_seafloor_carries_no_rivers_or_lakes() {
    let k = NativeGeos::new(0.01).unwrap();
    let d = domain(&k, |p| ground(p, 40. + (p[1] - SHORE) * 0.0005, 1100., 10.));
    let sunken_box = rectangle(Bounds(180_000., 120_000., 420_000., 280_000.));
    let ice = IceGeography {
        records: vec![HydroFeature::new(
            Id::from_name("drowned-bay"),
            "geology",
            "drowned-ground",
            sunken_box.clone(),
            Id::NIL,
        )],
        amendments: vec![Amendment {
            cause: Id::from_name("ice-depression"),
            kind: Earthwork::ChannelBed,
            axis: sunken_box.clone(),
            support: sunken_box.clone(),
            radius_m: 100_000.,
            displacement_m: -220.,
        }],
        ..Default::default()
    };
    let water = run_after(&d, &ice);
    for r in &water.reaches {
        assert!(
            r.stages_m[0] >= 0. && r.stages_m[1] >= 0.,
            "negative stage on reach {:?}",
            r.stages_m
        );
    }
    for l in &water.lakes {
        assert!(
            l.stage_m > 0.,
            "submarine lake emitted at stage {:.1} m",
            l.stage_m
        );
        assert!(
            !k.relation(&sunken_box, &l.geometry, Predicate::Covers)
                .unwrap(),
            "lake inside drowned-ground polygon"
        );
    }
}

/// Wrapping worlds must never drain off their north/south polar edges as External outlets,
/// and no two published river reaches may properly cross each other.
#[test]
fn wrapping_world_has_no_polar_external_drains_and_zero_river_crossings() {
    let k = NativeGeos::new(0.01).unwrap();
    let mut d = domain(&k, |p| {
        // A broad north-sloping coastal plain rising toward the polar top edge (y=400 km)
        // with south ocean below y=SHORE (40 km).
        let h = 15. + (p[1] - SHORE) * 0.0012 + ((p[0] - 300_000.) / 200_000.).powi(2) * 80.;
        ground(p, h, 1200., 12.)
    });
    d.wrap = Some(600_000.);
    let water = run(&d);
    assert!(!water.reaches.is_empty(), "expected rivers on wet plain");
    assert!(
        water
            .reaches
            .iter()
            .all(|r| r.outlet.kind != OutletKind::External),
        "wrapping World must not emit External polar drains"
    );
    for (i, a) in water.reaches.iter().enumerate() {
        assert!(
            !geom_has_self_intersection(&a.geometry),
            "river {:?} self-intersects",
            a.id
        );
        let a_paths: Vec<Vec<Point>> = crate::spatial::trace_paths(&a.geometry)
            .into_iter()
            .map(|p| p.into_iter().map(xy).collect())
            .collect();
        for b in &water.reaches[i + 1..] {
            let b_paths: Vec<Vec<Point>> = crate::spatial::trace_paths(&b.geometry)
                .into_iter()
                .map(|p| p.into_iter().map(xy).collect())
                .collect();
            let crosses = a_paths
                .iter()
                .any(|pa| b_paths.iter().any(|pb| paths_cross_internally(pa, pb)));
            assert!(
                !crosses,
                "rivers {:?} and {:?} cross each other internally",
                a.id, b.id
            );
        }
    }
    // Verify the crossing and self-intersection predicates catch real X-crossings and loops.
    let horiz = trace(&[[0., 50.], [100., 50.]]);
    let vert = trace(&[[50., 0.], [50., 100.]]);
    let placed = vec![(Id::from_name("h"), k.bounds(&horiz).unwrap(), horiz)];
    assert!(crosses_any(&k, Id::from_name("v"), &vert, &placed).unwrap());
    let t_junction = trace(&[[50., 0.], [50., 50.]]);
    assert!(!crosses_any(&k, Id::from_name("t"), &t_junction, &placed).unwrap());
    assert!(has_self_intersection(&[
        [0., 0.],
        [100., 0.],
        [100., 50.],
        [50., -10.]
    ]));
    assert!(!has_self_intersection(&[[0., 0.], [50., 10.], [100., 0.]]));
    // Drowned valleys carve seafloor amendments rather than publishing as river features.
    let past = crate::past::WorldPast::typical();
    let ice = IceGeography::default();
    let up = Upstream::of(WaterNetwork::ID).with(&ice).with(&past);
    let with_past = WaterNetwork::generate(&d, &up, 3, &WaterControls::default(), None).unwrap();
    let has_drowned = with_past
        .landforms
        .iter()
        .any(|f| f.kind == "drowned-valley");
    if has_drowned {
        assert!(
            with_past
                .amendments
                .iter()
                .any(|a| a.kind == Earthwork::ChannelBed && a.displacement_m < 0.),
            "drowned valleys must carve seafloor bathymetry"
        );
    }
}

/// A small crater on the floor of a wide continental depression must not exempt the entire
/// regional basin from closed-basin capping or tag an inland sea as a crater lake, while an
/// isolated crater bowl at the same world spacing still keeps its crater lake.
#[test]
fn a_small_crater_inside_a_broad_basin_does_not_exempt_an_inland_sea() {
    let k = NativeGeos::new(0.01).unwrap();
    let center = [300_000., 220_000.];
    let mut wide_basin = domain(&k, move |p| {
        let r = (p[0] - center[0]).hypot(p[1] - center[1]);
        let basin_drop = 85. * (-(r / 130_000.).powi(2)).exp();
        let in_crater = r < 15_000.;
        let crater_drop = if in_crater { 30. } else { 0. };
        let mut s = ground(
            p,
            180. + p[1] * 0.0002 - basin_drop - crater_drop,
            260.,
            16.,
        );
        s.crater = in_crater;
        s
    });
    wide_basin.spacing = 20_000.;
    let capped = run(&wide_basin);
    let max_basin_km2 = lake_area(&k, &capped) / 1e6;
    assert!(
        max_basin_km2 < 2_500.,
        "a single crater station must not drown the surrounding basin ({max_basin_km2:.0} km²)"
    );
    assert!(
        capped.lakes.iter().all(|l| !l.crater),
        "a multi-station regional basin lake must not be tagged as a crater lake"
    );

    let mut isolated_crater = domain(&k, move |p| {
        let r = (p[0] - center[0]).hypot(p[1] - center[1]);
        let in_crater = r < 16_000.;
        let crater_drop = if in_crater { 45. } else { 0. };
        let mut s = ground(p, 160. + p[1] * 0.0004 - crater_drop, 750., 12.);
        s.crater = in_crater;
        s
    });
    isolated_crater.spacing = 20_000.;
    let crater_water = run(&isolated_crater);
    assert!(
        crater_water.lakes.iter().any(|l| l.crater),
        "an isolated single-station crater bowl must still retain its crater lake"
    );
}

#[test]
fn adaptive_valley_routing_threads_sub_cell_thalweg_sharpens_reshaping_and_conserves_discharge() {
    let k = NativeGeos::new(0.01).unwrap();
    // South-draining valley centred on a winding sub-10 km gorge x_gorge(y) = 300 km + 3.8 km * sin(y / 9 km)
    // with 260 m canyon walls outside +/- 1.8 km — narrower than the 10 km coarse station lattice.
    let gorge_x = |y: f64| 300_000. + 3_800. * (y / 9_000.).sin();
    let build = |adaptive: u8| {
        let mut d = domain(&k, move |p| {
            let macro_v = 180. * (1. - (-(((p[0] - 300_000.) / 38_000.).powi(2))).exp());
            let dx_gorge = (p[0] - gorge_x(p[1])).abs();
            let sub_gorge = if (60_000.0..=320_000.0).contains(&p[1]) {
                260. * (1. - (-((dx_gorge / 1_900.).powi(2))).exp())
            } else {
                0.
            };
            ground(p, 40. + p[1] * 0.0025 + macro_v + sub_gorge, 1_350., 12.)
        });
        d.adaptive = adaptive;
        run(&d)
    };
    let coarse = build(1);
    let fine = build(8);

    let total_marine_q = |w: &WaterNetwork| -> f64 {
        w.reaches
            .iter()
            .filter(|r| r.downstream.is_none() && r.outlet.kind == OutletKind::Ocean)
            .map(|r| r.runoff_m3_s)
            .sum()
    };
    let q1 = total_marine_q(&coarse);
    let q8 = total_marine_q(&fine);
    assert!(
        q1 > 50. && (q1 - q8).abs() < 1e-6,
        "outlet discharge conserved: {q1} vs {q8}"
    );
    assert!(
        !fine.detail_triggers.is_empty(),
        "adaptive water emits detail triggers"
    );

    // Measure mean offset from the sub-cell gorge floor along the main trunk between y=80 km and 280 km.
    let trunk_error = |w: &WaterNetwork| -> (f64, usize) {
        let trunk = w
            .reaches
            .iter()
            .max_by(|a, b| a.runoff_m3_s.total_cmp(&b.runoff_m3_s))
            .expect("main trunk");
        let pts: Vec<Point> = crate::spatial::trace_paths(&trunk.geometry)
            .into_iter()
            .flatten()
            .map(xy)
            .filter(|p| (80_000.0..=260_000.0).contains(&p[1]) && (p[0] - 300_000.).abs() < 20_000.)
            .collect();
        let err = pts
            .iter()
            .map(|p| (p[0] - gorge_x(p[1])).abs())
            .sum::<f64>()
            / pts.len().max(1) as f64;
        (err, pts.len())
    };
    let (err1, n1) = trunk_error(&coarse);
    let (err8, n8) = trunk_error(&fine);
    assert!(
        n8 > n1 && err8 < err1 * 0.65,
        "8x adaptive trunk ({n8} pts, mean gorge offset {err8:.0} m) must track sub-cell gorge closer than 1x ({n1} pts, {err1:.0} m)"
    );
    assert!(
        !fine.reshaping.as_ref().unwrap().patches.is_empty(),
        "8x adaptive reshaping attaches localized fine valley patches"
    );
}

#[test]
fn regional_and_local_hydrology_hug_valleys_preserve_parent_reshaping_and_generate_city_creeks() {
    let k = NativeGeos::new(0.01).unwrap();
    // 1. Parent river enters straight along x = 50 km, while the child's finer terrain
    //    carves a curved valley bottom shifted east by up to 4 km in the middle.
    let child_bounds = Bounds(20_000., 20_000., 80_000., 80_000.);
    let valley_x =
        |y: f64| 50_000. + 3_200. * ((y - 20_000.) / 60_000. * std::f64::consts::PI).sin();
    let elev = move |p: Point| {
        let dx = (p[0] - valley_x(p[1])).abs();
        let trough = 180. * (1. - (-((dx / 4_500.).powi(2))).exp());
        120. + (p[1] - 20_000.) * 0.002 + trough
    };
    let mut parent_reshaping =
        Reshaping::empty(Bounds(0., 0., 100_000., 100_000.), 10, 10, None, 7);
    for i in 0..parent_reshaping.moved.len() {
        parent_reshaping.moved[i] = -65.0;
        parent_reshaping.laid[i] = 12.0;
        parent_reshaping.deposit[i] = Some(Deposit::Alluvium);
    }
    let trunk_id = Id::from_name("parent-trunk");
    let parent = WaterNetwork {
        reaches: vec![Reach {
            id: trunk_id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id: Id::from_name("south-sea"),
                kind: OutletKind::Ocean,
                position: [50_000., 0.],
            },
            geometry: trace(&[[50_000., 80_000.], [50_000., 20_000.]]),
            contributing_area_m2: 12_000_000_000.,
            runoff_m3_s: 420.,
            perennial: true,
            width_m: 85.,
            depth_m: 4.5,
            stages_m: [240., 120.],
            slope: 0.002,
            metric: false,
        }],
        reshaping: Some(std::sync::Arc::new(parent_reshaping)),
        ..WaterNetwork::default()
    };
    let regional_domain = Domain {
        kernel: &k,
        bounds: child_bounds,
        outline: rectangle(child_bounds),
        spacing: 4_000.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(child_bounds, 4_000., 1, false, true),
        lineage: Lineage::of_world(42),
        detail: Detail::Region,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(move |p| {
            let mut s = ground(p, elev(p), 1_400., 12.);
            s.coast = 100_000.;
            Ok(s)
        }),
    };
    let ice = IceGeography::default();
    let up = Upstream::of(WaterNetwork::ID).with(&ice);
    let regional = WaterNetwork::generate(
        &regional_domain,
        &up,
        11,
        &WaterControls::default(),
        Some(&parent),
    )
    .unwrap();
    let refined_trunk = regional
        .reaches
        .iter()
        .find(|r| r.id == trunk_id)
        .expect("inherited parent trunk preserved");
    let mid_pts: Vec<Point> = crate::spatial::trace_paths(&refined_trunk.geometry)
        .into_iter()
        .flatten()
        .map(xy)
        .filter(|p| (35_000.0..=65_000.0).contains(&p[1]))
        .collect();
    assert!(!mid_pts.is_empty());
    let refined_h: f64 = mid_pts.iter().map(|&p| elev(p)).sum::<f64>() / mid_pts.len() as f64;
    let straight_h: f64 =
        mid_pts.iter().map(|&p| elev([50_000., p[1]])).sum::<f64>() / mid_pts.len() as f64;
    assert!(
        refined_h + 10. < straight_h,
        "inherited reach must snap into the lower valley floor ({refined_h:.1} m vs straight {straight_h:.1} m)"
    );
    let reg_reshape = regional.reshaping.as_ref().expect("regional reshaping");
    assert!(
        reg_reshape.moved_at([30_000., 50_000.]) > -20.0,
        "regional reshaping must not double-apply parent's -65 m valley carving already captured in .parent-surface (got {:.1} m)",
        reg_reshape.moved_at([30_000., 50_000.])
    );
    assert_eq!(
        reg_reshape.deposit_at([30_000., 50_000.]).map(|(d, _)| d),
        Some(Deposit::Alluvium)
    );

    // 2. City-scale (Detail::Metric, 10x10 km wet valley) generates local creeks/brooks,
    //    carries forward parent deposits, and does NOT double-apply parent's -65 m height delta.
    let city_bounds = Bounds(25_000., 45_000., 35_000., 55_000.);
    let city_domain = Domain {
        kernel: &k,
        bounds: city_bounds,
        outline: rectangle(city_bounds),
        spacing: 400.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(city_bounds, 400., 1, true, true),
        lineage: Lineage::of_world(42),
        detail: Detail::Metric,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(|p| {
            let dx = (p[0] - 30_000.).abs();
            let h = 400. + (p[1] - 45_000.) * 0.03 + dx * 0.06;
            let mut s = ground(p, h, 2_200., 10.);
            s.coast = 100_000.;
            Ok(s)
        }),
    };
    let city = WaterNetwork::generate(
        &city_domain,
        &up,
        19,
        &WaterControls::default(),
        Some(&regional),
    )
    .unwrap();
    assert!(
        city.reaches.iter().any(|r| r.metric),
        "wet City-scale valley must generate local metric creeks/streams"
    );
    let city_reshape = city.reshaping.as_ref().expect("city reshaping");
    assert_eq!(
        city_reshape.deposit_at([30_000., 50_000.]).map(|(d, _)| d),
        Some(Deposit::Alluvium),
        "City reshaping must preserve parent Alluvium deposits for Soils"
    );
    assert!(
        city_reshape.moved_at([26_000., 50_000.]) > -20.0,
        "City reshaping must not double-apply parent's -65 m height delta (got {:.1} m)",
        city_reshape.moved_at([26_000., 50_000.])
    );
}

#[test]
fn climate_aridity_and_geomorphic_resistance_control_channel_formation() {
    let k = NativeGeos::new(0.01).unwrap();
    // 1. Climate water balance: hot arid ground yields far less runoff and fewer perennial
    //    rivers than cool humid ground on the exact same slope.
    let slope = |p: Point| {
        let valley = 18. * ((p[0] / 90_000.) * std::f64::consts::TAU).sin();
        30. + p[1] * 0.002 + valley
    };
    let wet = run(&domain(&k, |p| ground(p, slope(p), 1_400., 10.)));
    let hot_arid = run(&domain(&k, |p| ground(p, slope(p), 220., 30.)));
    let wet_perennial = wet.reaches.iter().filter(|r| r.perennial).count();
    let arid_perennial = hot_arid.reaches.iter().filter(|r| r.perennial).count();
    assert!(
        wet_perennial > arid_perennial,
        "cool wet slope ({wet_perennial} perennial) must produce more perennial rivers than hot arid slope ({arid_perennial})"
    );

    // 2. Geomorphic channelization resistance: a hard, porous convex volcanic dome suppresses
    //    surface river initiation compared to soft, impermeable concave terrain under identical
    //    rainfall, while a summit crater lake still cuts a persistent outflow river.
    let dome_h = |p: Point| {
        let dx = p[0] - 250_000.;
        let dy = p[1] - 280_000.;
        let r2 = dx * dx + dy * dy;
        40. + p[1] * 0.0005 + 1_100. * (-r2 / (2. * 95_000f64.powi(2))).exp()
    };
    let soft_valley = |p: Point| {
        let dx = (p[0] - 250_000.).abs();
        40. + p[1] * 0.0018 + 300. * (dx / 250_000.).powi(2)
    };
    let hard_dome = run(&domain(&k, |p| {
        let mut s = ground(p, dome_h(p), 1_200., 15.);
        s.hardness = 0.92;
        s.permeability = 0.65;
        s.crater = (p[0] - 250_000.).hypot(p[1] - 280_000.) < 110_000.;
        s
    }));
    let soft_basin = run(&domain(&k, |p| {
        let mut s = ground(p, soft_valley(p), 1_200., 15.);
        s.hardness = 0.2;
        s.permeability = 0.15;
        s
    }));
    let hard_len: f64 = hard_dome.reaches.iter().map(|r| r.runoff_m3_s).sum();
    let soft_len: f64 = soft_basin.reaches.iter().map(|r| r.runoff_m3_s).sum();
    assert!(
        hard_dome.reaches.len() < soft_basin.reaches.len() && hard_len < soft_len * 0.6,
        "hard porous convex dome ({} reaches, {:.1} m³/s) must form fewer channels than soft concave valley ({} reaches, {:.1} m³/s)",
        hard_dome.reaches.len(),
        hard_len,
        soft_basin.reaches.len(),
        soft_len
    );
}

#[test]
fn features_publish_scale_aware_river_and_lake_hierarchy_and_metric_creeks() {
    let k = NativeGeos::new(0.01).unwrap();
    let wet = run(&domain(&k, |p| ground(p, hollow(p), 1_400., 8.)));
    let published = wet.features();
    let rivers: Vec<_> = published
        .iter()
        .filter(|f| f.layer == "rivers" && f.kind == "river")
        .collect();
    assert!(!rivers.is_empty(), "continental network publishes rivers");
    for r in &rivers {
        assert!(r.attributes["widthM"].as_f64().is_some_and(|w| w > 0.0));
        assert!(matches!(
            r.attributes["regime"].as_str(),
            Some("perennial" | "seasonal" | "dry")
        ));
        assert!(matches!(
            r.attributes["hierarchy"].as_str(),
            Some("trunk" | "major" | "minor" | "stream")
        ));
    }
    let lakes: Vec<_> = published
        .iter()
        .filter(|f| f.layer == "lakes" && f.kind == "lake")
        .collect();
    assert!(!lakes.is_empty(), "wet hollow publishes a lake");
    for l in &lakes {
        assert!(l.attributes["areaM2"].as_f64().is_some_and(|a| a > 0.0));
        assert!(matches!(
            l.attributes["hierarchy"].as_str(),
            Some("major" | "minor" | "pond")
        ));
    }

    // Metric (City-scale) creeks publish as kind="river" with hierarchy="stream" so gazetteer keeps them.
    let city_bounds = Bounds(25_000., 45_000., 35_000., 55_000.);
    let city_domain = Domain {
        kernel: &k,
        bounds: city_bounds,
        outline: rectangle(city_bounds),
        spacing: 400.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(city_bounds, 400., 1, true, true),
        lineage: Lineage::of_world(42),
        detail: Detail::Metric,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(|p| {
            let dx = (p[0] - 30_000.).abs();
            let h = 400. + (p[1] - 45_000.) * 0.03 + dx * 0.06;
            let mut s = ground(p, h, 2_200., 10.);
            s.coast = 100_000.;
            Ok(s)
        }),
    };
    let city = run(&city_domain);
    let city_rivers: Vec<_> = city
        .features()
        .into_iter()
        .filter(|f| f.layer == "rivers" && f.kind == "river")
        .collect();
    assert!(
        !city_rivers.is_empty(),
        "metric creeks must publish as kind='river' so gazetteer does not drop them"
    );
    assert!(
        city_rivers
            .iter()
            .any(|f| f.attributes["hierarchy"].as_str() == Some("stream")),
        "small city-scale creeks should be classified as hierarchy='stream'"
    );
}

#[test]
fn parallel_inherited_rivers_never_cross_or_zigzag_on_refinement() {
    let k = NativeGeos::new(0.01).unwrap();
    let child_bounds = Bounds(0., 0., 100_000., 100_000.);
    // Put a single deep valley halfway between two closely-spaced inherited rivers (smaller
    // river listed FIRST in parent.reaches) to prove refinement never lets them cross or
    // explode into jagged staircases.
    let small_id = Id::from_name("small-parallel");
    let trunk_id = Id::from_name("big-parallel");
    let mk_reach = |id: Id, x: f64, q: f64, w: f64| Reach {
        id,
        pinned: false,
        downstream: None,
        outlet: Outlet {
            id: Id::from_name("south-sea"),
            kind: OutletKind::Ocean,
            position: [x, 0.],
        },
        geometry: trace(&[[x, 100_000.], [x + 1_200., 50_000.], [x, 0.]]),
        contributing_area_m2: q * 2e7,
        runoff_m3_s: q,
        perennial: true,
        width_m: w,
        depth_m: 3.0,
        stages_m: [300., 100.],
        slope: 0.002,
        metric: false,
    };
    let parent = WaterNetwork {
        reaches: vec![
            mk_reach(small_id, 46_000., 120., 28.),
            mk_reach(trunk_id, 52_000., 680., 68.),
        ],
        ..WaterNetwork::default()
    };
    let d = Domain {
        kernel: &k,
        bounds: child_bounds,
        outline: rectangle(child_bounds),
        spacing: 5_000.,
        adaptive: 4,
        scale: crate::scale::ScaleContext::from_lengths(child_bounds, 5_000., 4, false, true),
        lineage: Lineage::of_world(42),
        detail: Detail::Region,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(|p| {
            let valley = 120. * (1. - (-(((p[0] - 49_000.) / 6_000.).powi(2))).exp());
            let mut s = ground(p, 100. + p[1] * 0.002 + valley, 1_300., 12.);
            s.coast = 80_000.;
            Ok(s)
        }),
    };
    let ice = IceGeography::default();
    let up = Upstream::of(WaterNetwork::ID).with(&ice);
    let out = WaterNetwork::generate(&d, &up, 7, &WaterControls::default(), Some(&parent)).unwrap();
    let r_small = out.reaches.iter().find(|r| r.id == small_id).unwrap();
    let r_trunk = out.reaches.iter().find(|r| r.id == trunk_id).unwrap();
    let pa: Vec<Point> = crate::spatial::trace_paths(&r_small.geometry)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    let pb: Vec<Point> = crate::spatial::trace_paths(&r_trunk.geometry)
        .into_iter()
        .flatten()
        .map(xy)
        .collect();
    assert!(!has_self_intersection(&pa) && !has_self_intersection(&pb));
    assert!(
        !paths_cross_internally(&pa, &pb),
        "refined parallel inherited rivers must never cross each other"
    );
    let len_small = k.length(&r_small.geometry).unwrap();
    let len_trunk = k.length(&r_trunk.geometry).unwrap();
    assert!(
        len_small < 125_000. && len_trunk < 125_000.,
        "refined inherited rivers must stay smooth without zigzag length blowup ({len_small:.0} m, {len_trunk:.0} m)"
    );
}

/// A 60 km child map over a valley that bows up to 3.2 km east of the straight river its parent
/// drew along x = 50 km.
fn bowed_valley(k: &NativeGeos) -> Domain<'_> {
    let bounds = Bounds(20_000., 20_000., 80_000., 80_000.);
    let valley_x =
        |y: f64| 50_000. + 3_200. * ((y - 20_000.) / 60_000. * std::f64::consts::PI).sin();
    Domain {
        kernel: k,
        bounds,
        outline: rectangle(bounds),
        spacing: 4_000.,
        adaptive: 1,
        scale: crate::scale::ScaleContext::from_lengths(bounds, 4_000., 1, false, true),
        lineage: Lineage::of_world(42),
        detail: Detail::Region,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        presences: Default::default(),
        sample: Box::new(move |p| {
            let dx = (p[0] - valley_x(p[1])).abs();
            let trough = 180. * (1. - (-((dx / 4_500.).powi(2))).exp());
            let height = 120. + (p[1] - 20_000.) * 0.002 + trough;
            let mut s = ground(p, height, 1_400., 12.);
            s.coast = 100_000.;
            Ok(s)
        }),
    }
}
fn parent_river(id: Id) -> WaterNetwork {
    WaterNetwork {
        reaches: vec![Reach {
            id,
            pinned: false,
            downstream: None,
            outlet: Outlet {
                id: Id::from_name("south-sea"),
                kind: OutletKind::Ocean,
                position: [50_000., 0.],
            },
            geometry: trace(&[[50_000., 80_000.], [50_000., 20_000.]]),
            contributing_area_m2: 12_000_000_000.,
            runoff_m3_s: 420.,
            perennial: true,
            width_m: 85.,
            depth_m: 4.5,
            stages_m: [240., 120.],
            slope: 0.002,
            metric: false,
        }],
        ..WaterNetwork::default()
    }
}
fn refined_under(d: &Domain<'_>, parent: &WaterNetwork) -> WaterNetwork {
    let ice = IceGeography::default();
    let up = Upstream::of(WaterNetwork::ID).with(&ice);
    WaterNetwork::generate(d, &up, 11, &WaterControls::default(), Some(parent)).unwrap()
}

#[test]
fn a_childs_trunk_carries_its_parents_flow_and_gains_tributaries_of_its_own() {
    let k = NativeGeos::new(0.01).unwrap();
    let river = Id::from_name("parent-trunk");
    let parent = parent_river(river);
    let child = refined_under(&bowed_valley(&k), &parent);
    let trunk = child.reaches.iter().find(|r| r.id == river).unwrap();
    assert_eq!(trunk.runoff_m3_s, parent.reaches[0].runoff_m3_s);
    let joining: Vec<_> = child
        .reaches
        .iter()
        .filter(|r| r.downstream == Some(river))
        .collect();
    assert!(!joining.is_empty(), "the valley sides drain into the trunk");
    assert!(joining
        .iter()
        .all(|r| r.runoff_m3_s > 0. && r.runoff_m3_s < trunk.runoff_m3_s));
    // The grandchild knows only its own parent, and reads the same river from it.
    let grandchild = refined_under(&bowed_valley(&k), &child);
    let again = grandchild.reaches.iter().find(|r| r.id == river).unwrap();
    assert_eq!(again.runoff_m3_s, trunk.runoff_m3_s);
    for r in &joining {
        assert!(grandchild.reaches.iter().any(|g| g.id == r.id));
    }
}
