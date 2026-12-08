use super::*;
use crate::geography::{Owned, Upstream};
use atlas_gis::geometry::NativeGeos;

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
        lineage: Lineage::of_world(11),
        detail: Detail::World,
        wrap: None,
        protected: vec![],
        coast_distance: None,
        bed_height: None,
        fine_height: None,
        sample: Box::new(move |p| Ok(site(p))),
    }
}
fn ground(p: Point, height: f64, rain: f64, temperature_c: f64) -> Site {
    Site {
        height: if p[1] < SHORE { -50. } else { height },
        coast: p[1] - SHORE,
        inland_sea: false,
        permeability: 0.35,
        crater: false,
        climate: HydroClimate {
            temperature_c,
            seasonal_range_c: 12.,
            rainfall_mm_year: rain,
            ..Default::default()
        },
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
        let a_ends = line_endpoints(&a.geometry);
        for b in &water.reaches[i + 1..] {
            let b_ends = line_endpoints(&b.geometry);
            let interior_hits = k
                .crossings(&a.geometry, &b.geometry)
                .unwrap()
                .into_iter()
                .filter(|hit| {
                    let pt = xy(*hit);
                    !a_ends
                        .iter()
                        .chain(&b_ends)
                        .any(|&e| (pt[0] - e[0]).hypot(pt[1] - e[1]) < 5.)
                })
                .count();
            assert_eq!(
                interior_hits, 0,
                "rivers {:?} and {:?} cross each other",
                a.id, b.id
            );
        }
    }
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
