use super::*;
use crate::{
    climate::{Climate, ClimateControls},
    continents::{Continents, Landmass},
    hydrology::{AuroraBinding, HydroFeature, Lake, Outlet, OutletKind},
    magic_foundations::SourceBody,
    scale::{Geography, Quality, Scale},
};
use atlas_gis::geometry::NativeGeos;
use atlas_map::{regions::rectangle, Bounds};
use serde_json::json;
use std::sync::Arc;

struct Example {
    k: NativeGeos,
    terrain: Terrain,
    c: Climate,
    sources: MagicSources,
    water: WaterNetwork,
    ice: IceGeography,
}
const FRAME: Bounds = Bounds(0., 0., 240_000., 120_000.);
fn id(s: &str) -> Id {
    Id::from_name(s)
}
fn example() -> Example {
    let k = NativeGeos::new(0.01).unwrap();
    let land = Landmass {
        id: id("land"),
        geometry: rectangle(Bounds(0., 0., 190_000., 120_000.)),
        origin: Default::default(),
        pinned: false,
    };
    let terrain:Terrain=serde_json::from_value(json!({
        "geography":Geography{cylindrical:false,..Default::default()},"frame":FRAME,"footprint":null,
        "wavelength":50000.,"seed":34,"roughness":0.2,"continents":Continents{land:vec![Arc::new(land)]},
        "structure":{"provinces":[],"belts":[]},"forms":{"forms":[]},"anchors":[],"parent":null
    })).unwrap();
    let mut ctl = ClimateControls::default();
    ctl.moisture.wetness = 0.05;
    let c = Climate::generate(
        &k,
        &terrain,
        Scale {
            quality: Quality::Draft,
            level: 0,
        },
        [1, 2, 3, 4],
        &ctl,
        None,
        &|_, _| Ok(Default::default()),
    )
    .unwrap();
    Example {
        k,
        terrain,
        c,
        sources: Default::default(),
        water: Default::default(),
        ice: Default::default(),
    }
}
impl Example {
    fn source(&mut self, name: &str, p: Point, geometry: Geometry, body: SourceBody) -> Id {
        let origin = id(name);
        self.sources.records.push(Source {
            id: origin,
            evidence: key(origin, "rock", origin),
            origin: p,
            geometry,
            body,
            radius_m: 8_000.,
            pinned: false,
        });
        origin
    }
    fn run_with(
        &self,
        ctl: &ManifestationControls,
        parent: Option<&Manifestations>,
    ) -> Manifestations {
        Manifestations::generate(
            &self.k,
            &Inputs {
                sources: &self.sources,
                ice: &self.ice,
                water: &self.water,
                terrain: &self.terrain,
                thermal: &self.c.thermal,
                wind: &self.c.wind,
                ocean: &self.c.ocean,
                moisture: &self.c.moisture,
            },
            11,
            ctl,
            parent,
        )
        .unwrap()
    }
    fn vein(&mut self, name: &str, x: f64) {
        self.source(
            name,
            [x, 60_000.],
            Geometry::LineString {
                coordinates: vec![Position::xy(x, 30_000.), Position::xy(x, 90_000.)],
            },
            SourceBody::FracturedRock {
                warming_c: 4.,
                relict: false,
            },
        );
    }
    fn charge(&mut self, name: &str, x: f64) {
        let source = self.source(
            name,
            [x, 60_000.],
            point([x, 60_000.]),
            SourceBody::SkyDeposition { supply: 1. },
        );
        let ice = key(source, "ice", source);
        self.ice.records.push(HydroFeature {
            id: ice,
            geometry: rectangle(Bounds(x - 3000., 45_000., x + 16000., 78_000.)),
            cause: ice,
            kind: "ice-cap".into(),
            layer: "ice".into(),
            attributes: Default::default(),
        });
        self.ice.aurora.push(AuroraBinding {
            source,
            ice,
            charge: 1.,
            point: [x, 60_000.],
        });
    }
}

#[test]
fn ice_carriers_create_distinct_thermal_fronts_and_reciprocal_doors() {
    let mut e = example();
    e.vein("western fissure", 45_000.);
    e.vein("eastern fissure", 145_000.);
    let ctl = ManifestationControls::default();
    let warm = e.run_with(&ctl, None);
    assert!(warm.tears.is_empty());
    e.charge("western Aurora", 45_000.);
    e.charge("eastern Aurora", 145_000.);
    let ice = e.run_with(&ctl, None);
    let a = ice
        .tears
        .iter()
        .find(|t| t.partner.is_some())
        .expect("paired eligible overlaps");
    let b = ice.tears.iter().find(|t| Some(t.id) == a.partner).unwrap();
    assert_eq!(b.partner, Some(a.id));
    assert!(e.k.distance(&point(a.point), &point(b.point)).unwrap() > 65_000.);
    let bounds = Bounds(
        a.point[0] - 7000.,
        a.point[1] - 5500.,
        a.point[0] + 7000.,
        a.point[1] + 5500.,
    );
    e.terrain.frame = bounds;
    let regional = e.run_with(&ctl, Some(&ice));
    let inherited = regional.tears.iter().find(|t| t.id == a.id).unwrap();
    assert_eq!(inherited.partner, a.partner);
    assert!(regional.tears.iter().all(|t| Some(t.id) != a.partner));
}
#[test]
fn springs_and_saline_terminal_water_turn_latent_origins_into_medium_specific_support() {
    let mut e = example();
    let p = [50_000., 60_000.];
    let spring = e.source("aquifer", p, point(p), SourceBody::AquiferPotential);
    let q = [120_000., 60_000.];
    let salt = e.source(
        "evaporite basin",
        q,
        point(q),
        SourceBody::ClosedBasinPotential,
    );
    let ctl = ManifestationControls::default();
    let dry = e.run_with(&ctl, None);
    assert!(dry.supports.is_empty());
    e.water.landforms.push(HydroFeature {
        id: id("spring"),
        geometry: point(p),
        cause: id("headwater"),
        kind: "spring".into(),
        layer: "geology".into(),
        attributes: Default::default(),
    });
    e.water.lakes.push(Lake {
        id: id("dead lake"),
        geometry: rectangle(Bounds(116_000., 56_000., 124_000., 64_000.)),
        stage_m: 20.,
        bed_m: 12.,
        outlet: Outlet {
            id: id("closed"),
            kind: OutletKind::ClosedBasin,
            position: q,
        },
        spill: None,
        saline: true,
        crater: false,
    });
    let realized = e.run_with(&ctl, None);
    assert!(realized
        .supports
        .iter()
        .any(|s| s.source == spring && s.domain == Domain::Greenwood));
    assert!(realized
        .supports
        .iter()
        .any(|s| s.source == salt && s.kind == Landscape::SaltPan));
    let effective = realized.effective_sources(&e.sources);
    assert!(effective
        .records
        .iter()
        .any(|s| s.id == salt && matches!(s.body, SourceBody::BrineDeposit { .. })));
    e.water.lakes[0].saline = false;
    assert!(e
        .run_with(&ctl, None)
        .supports
        .iter()
        .all(|s| s.domain != Domain::Salt));
}
#[test]
fn a_maintained_ward_redirects_heat_and_protected_ground_excludes_physical_changes() {
    let mut e = example();
    e.vein("fault", 65_000.);
    let mask = rectangle(Bounds(55_000., 53_000., 78_000., 68_000.));
    let practice = Practice {
        id: id("ward"),
        evidence: id("abbey"),
        kind: PracticeKind::MaintainedBoundary,
        geometry: mask.clone(),
        reach_m: 2000.,
        strength: 0.8,
    };
    let ctl = ManifestationControls {
        practices: vec![practice],
        protected: vec![mask.clone()],
        permit_changes: true,
        ..Default::default()
    };
    let m = e.run_with(&ctl, None);
    let view = m.query(&e.k).unwrap();
    assert!(
        view.at([65_000., 60_000.], Domain::Fire)
            .unwrap()
            .unwrap()
            .strength
            < 0.3
    );
    assert!(
        view.at([65_000., 52_800.], Domain::Fire)
            .unwrap()
            .unwrap()
            .strength
            > 0.85
    );
    assert!(m
        .amendments
        .iter()
        .all(|a| overlay(&e.k, &a.geometry, &mask, Overlay::Intersection)
            .unwrap()
            .is_none()));
    assert!(m.supports.iter().any(|s| s.kind == Landscape::WardRim));
}

#[test]
fn approved_changes_reach_the_actual_river_ice_melt_rock_and_shore_elevation() {
    use crate::{
        hydrology::{Earthworks, Meltwater, Reach},
        structure::{Material, Province, Structure},
    };
    let mut e = example();
    let p = [65_000., 60_000.];
    e.vein("hot dike", p[0]);
    e.charge("ice shelf", p[0]);
    let ice = e.ice.records[0].id;
    e.ice.meltwater.push(Meltwater {
        cause: ice,
        point: p,
        volume_m3_year: 1000.,
    });
    let channel = id("actual channel");
    e.water.reaches.push(Reach {
        id: channel,
        pinned: false,
        downstream: None,
        outlet: Outlet {
            id: id("coast"),
            kind: OutletKind::Ocean,
            position: [188_000., 60_000.],
        },
        geometry: Geometry::LineString {
            coordinates: vec![Position::XY(p), Position::xy(188_000., 60_000.)],
        },
        contributing_area_m2: 9e6,
        runoff_m3_s: 0.8,
        perennial: true,
        width_m: 2.,
        depth_m: 0.6,
        stages_m: [60., 0.],
        slope: 0.001,
        metric: true,
    });
    let coast = [189_000., 80_000.];
    e.source(
        "sea pulse",
        [205_000., 80_000.],
        point([205_000., 80_000.]),
        SourceBody::DeepWater {
            pressure: 1.,
            reflections: vec![coast],
        },
    );
    let ctl = ManifestationControls {
        permit_changes: true,
        ..Default::default()
    };
    let m = e.run_with(&ctl, None);
    let water = m.effective_water(&e.k, &e.water).unwrap();
    assert!(water.landforms.iter().any(|f| f.kind == "warm-water"
        && f.attributes["carrier"] == json!(channel)
        && f.attributes["warmingC"].as_f64().unwrap() > 2.));
    assert!(m.effective_ice(&e.k, &e.ice).unwrap().meltwater[0].volume_m3_year < 800.);
    let structure = Structure {
        provinces: vec![Arc::new(Province {
            id: id("province"),
            pinned: false,
            parent: id("land"),
            geometry: rectangle(FRAME),
            center: p,
            material: Material::Sedimentary,
            bearing: 0.,
            length: 100_000.,
            corridors: Default::default(),
        })],
        belts: vec![],
    };
    let rock = m.rock_surface(&e.k, &structure).unwrap();
    let baked = rock.at(p).unwrap().unwrap();
    assert_eq!(baked.bedrock, Material::Sedimentary);
    assert!(baked
        .surface
        .iter()
        .any(|(_, s)| *s == GroundAlteration::BakedRock));
    assert!(rock
        .at([30_000., 20_000.])
        .unwrap()
        .unwrap()
        .surface
        .is_empty());
    let cuts = Earthworks::new(&e.k, &m.earthworks).unwrap();
    assert!(cuts.displacement([184_000., 80_000.]).unwrap() < -0.35);
    assert!(cuts.displacement([120_000., 100_000.]).unwrap().abs() < 0.001);
    let unsupported = e.run_with(&Default::default(), None);
    assert!(unsupported
        .effective_water(&e.k, &e.water)
        .unwrap()
        .landforms
        .is_empty());
    assert!(unsupported.earthworks.is_empty());
}

#[test]
fn late_burial_on_an_evidenced_grove_creates_a_new_confluence_and_source() {
    let e = example();
    let p = [75_000., 40_000.];
    let ctl = ManifestationControls {
        practices: vec![Practice {
            id: id("old growth"),
            evidence: id("forest census"),
            kind: PracticeKind::AncientGrove,
            geometry: rectangle(Bounds(71_000., 36_000., 80_000., 45_000.)),
            reach_m: 1500.,
            strength: 0.85,
        }],
        ..Default::default()
    };
    let mut result = e.run_with(&ctl, None);
    assert!(result.meetings.is_empty());
    let burial = Practice {
        id: id("barrow"),
        evidence: id("occupied cemetery"),
        kind: PracticeKind::DeathSite,
        geometry: point(p),
        reach_m: 1450.,
        strength: 0.96,
    };
    result
        .apply_practices(&e.k, std::slice::from_ref(&burial), &ctl)
        .unwrap();
    let front = result
        .meetings
        .iter()
        .find(|r| r.reaction == Reaction::DyingTrees)
        .unwrap();
    assert!(result
        .tears
        .iter()
        .any(|t| t.meeting == front.id && t.partner.is_none() && t.alternate.is_some()));
    let bound = result.effective_sources(&e.sources);
    assert!(bound
        .records
        .iter()
        .any(|s| matches!(s.body, SourceBody::Tear { .. })));
    assert!(bound
        .records
        .iter()
        .any(|s| s.id == burial.id && matches!(s.body, SourceBody::BrineDeposit { .. })));
    let count = result.supports.len();
    result
        .apply_practices(&e.k, std::slice::from_ref(&burial), &ctl)
        .unwrap();
    assert_eq!(result.supports.len(), count);
}
