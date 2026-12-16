//! Unit tests for off-lattice `WorkingLand` on small constructed inputs.
use super::*;
use crate::{
    civilization::{
        ancestries::Ancestry,
        chronicle::PlaceStatus,
        peoples::{
            Building, Cultures, Folk, FolkRank, Governance, Kinship, LandExtent, Pattern, Rite,
            Ways,
        },
        settlements::{Order, RuralZone, Settlement, SettlementRole, Settlements},
    },
    continents::{LandOrigin, Landmass},
    crafts::Magic,
    ecology::{
        Atmosphere, Biota, Character, Conditions, Dangerous, Dispersal, Form, Grouping, Kingdom,
        NaturalRegion, NaturalRegions, Peril, Relief, Role, Season, Species, Tolerance, Warmth,
        Wetness, Wildlife,
    },
    hydrology::WaterNetwork,
    languages::{self, Voice},
};
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;
use std::sync::Arc;

fn make_species(id: &str, kingdom: Kingdom, role: Role, form: Form, size_m: f64) -> Species {
    Species {
        id: Id::from_name(id),
        lineage: Id::from_name(id),
        band: None,
        kingdom,
        role,
        form,
        leaf: None,
        dispersal: Dispersal::Land,
        grouping: Grouping::Herd,
        season: Season::Resident,
        size_m,
        traits: vec![],
        tolerance: Tolerance {
            winter_min_c: -20.,
            summer_max_c: 40.,
            water: [0.1, 2.0],
            salinity_max: 0.5,
            wet: false,
        },
        families: vec![],
        arenas: vec![0],
        abundance: 0.8,
        counted: None,
        origin: [300_000., 300_000.],
        voice: None,
        pinned: false,
        favoured: false,
    }
}

fn rect_region(name: &str, b: Bounds, relief: Relief, slope: f64, wet: Wetness) -> NaturalRegion {
    let area_km2 = (b.2 - b.0) * (b.3 - b.1) / 1e6;
    NaturalRegion {
        id: Id::from_name(name),
        within: None,
        geometry: rectangle(b),
        area_km2,
        character: Character {
            relief,
            landform: None,
            crust: None,
            warmth: Warmth::Temperate,
            wetness: wet,
        },
        share: 1.0,
        conditions: Conditions {
            air: Atmosphere {
                mean_c: 13.,
                seasonal_range_c: 16.,
                annual_mm: 950.,
                ..Default::default()
            },
            height_m: if relief == Relief::Upland { 550. } else { 120. },
            low_m: 80.,
            high_m: 600.,
            slope,
            valley: [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)],
            coast_km: 0.,
            floodplain: 0.05,
            ..Default::default()
        },
    }
}

struct ProvisionFixture {
    frame: Bounds,
    outline: Geometry,
    continents: Continents,
    natural: NaturalRegions,
    wildlife: Wildlife,
    biota: Biota,
    water: WaterNetwork,
    cultures: Cultures,
    settlements: Settlements,
    town_id: Id,
}

impl ProvisionFixture {
    fn build() -> Self {
        let frame = Bounds(0., 0., 1_200_000., 600_000.);
        let outline = rectangle(frame);
        let land_b = Bounds(50_000., 50_000., 1_150_000., 550_000.);
        let r0_b = Bounds(50_000., 50_000., 550_000., 550_000.);
        let r1_b = Bounds(550_000., 50_000., 900_000., 550_000.);
        let r2_b = Bounds(900_000., 50_000., 1_150_000., 550_000.);

        let continents = Continents {
            land: vec![Arc::new(Landmass {
                id: Id::from_name("main"),
                origin: LandOrigin::default(),
                geometry: rectangle(land_b),
                pinned: false,
                reaches: Vec::new(),
            })],
            ..Default::default()
        };
        let natural = NaturalRegions {
            regions: vec![
                // Fertile open plain
                rect_region("plain", r0_b, Relief::Plain, 0.01, Wetness::Humid),
                // Wooded sloped upland for ManagedWood niche
                rect_region("wood-hills", r1_b, Relief::Upland, 0.14, Wetness::Humid),
                // Dangerous dragon country (must hold zero tracts)
                rect_region("danger", r2_b, Relief::Upland, 0.08, Wetness::SemiArid),
            ],
            least_km2: 5_000.,
            links: vec![],
            bodies: vec![],
        };
        let wildlife = Wildlife {
            dangerous: vec![Dangerous {
                id: Id::from_name("wyrm-ground"),
                species: Id::from_name("dragon"),
                peril: Peril::Kills,
                how: 0.9,
                geometry: rectangle(r2_b),
            }],
            ..Default::default()
        };
        let biota = Biota {
            species: vec![
                make_species("wheat", Kingdom::Plant, Role::Producer, Form::Grass, 0.8),
                make_species("lentil", Kingdom::Plant, Role::Producer, Form::Herb, 0.4),
                make_species("apple", Kingdom::Plant, Role::Producer, Form::Canopy, 6.0),
                make_species("ox", Kingdom::Animal, Role::Grazer, Form::Walker, 2.2),
                make_species("fowl", Kingdom::Animal, Role::Grazer, Form::Walker, 0.4),
            ],
            ..Default::default()
        };

        let fam = Id::from_name("fam-1");
        let folk_id = Id::from_name("folk-1");
        let ways = Ways {
            livings: [0.55, 0.30, 0.05, 0.08, 0.02],
            pattern: Pattern::Nucleated,
            urbanism: 0.22,
            governance: Governance::Kingship,
            kinship: Kinship::Household,
            building: Building::Timber,
            rite: Rite::Burial,
            crafts: vec![],
            terraces: false,
            irrigation: false,
            seafaring: 0.2,
        };
        let cultures = Cultures {
            folk: vec![Folk {
                id: folk_id,
                parent: None,
                rank: FolkRank::People,
                family: fam,
                ancestry: Ancestry::Human,
                origin: [300_000., 300_000.],
                voice: Voice::simple(crate::languages::BaseVoice::Fjords, 1),
                ways,
                focus: None,
                name: None,
                branch: None,
                folk_kind: None,
                openness: 0.5,
                blended_from: vec![],
                cause: None,
                cause_id: Some(folk_id),
            }],
            languages: vec![languages::Family {
                id: fam,
                homeland: [300_000., 300_000.],
                voice: Voice::simple(crate::languages::BaseVoice::Fjords, 1),
                homeground: languages::Homeground {
                    temperature_c: 13.,
                    rainfall_mm: 950.,
                    height_m: 120.,
                    river: false,
                },
                expansion: None,
                kept: 1.0,
            }],
            frame: Some(frame),
            wrap: None,
            lands: vec![LandExtent {
                culture: folk_id,
                geometry: rectangle(Bounds(50_000., 50_000., 900_000., 550_000.)),
                area_km2: 425_000.,
            }],
            ..Default::default()
        };

        let town_id = Id::from_name("town-plain");
        let hill_town_id = Id::from_name("town-hills");
        let ruin_id = Id::from_name("old-ruin");
        let mut s_plain = Settlement::new(
            town_id,
            [300_000., 300_000.],
            rectangle(Bounds(295_000., 295_000., 305_000., 305_000.)),
        );
        s_plain.order = Order::City;
        s_plain.census = Some(35_000);
        s_plain.development = 0.72;
        s_plain.role = SettlementRole::Market;

        let mut s_hills = Settlement::new(
            hill_town_id,
            [720_000., 300_000.],
            rectangle(Bounds(715_000., 295_000., 725_000., 305_000.)),
        );
        s_hills.order = Order::Town;
        s_hills.census = Some(8_000);
        s_hills.development = 0.55;

        let mut s_ruin = Settlement::new(
            ruin_id,
            [450_000., 450_000.],
            rectangle(Bounds(448_000., 448_000., 452_000., 452_000.)),
        );
        s_ruin.status = PlaceStatus::Ruined;
        s_ruin.census = None;

        let settlements = Settlements {
            centers: vec![s_plain, s_hills, s_ruin],
            zones: vec![
                RuralZone {
                    bounds: r0_b,
                    center: [300_000., 300_000.],
                    area_km2: 250_000.,
                    rural_km2: 28.,
                    market: Some(0),
                    region: Some(0),
                    geometry: rectangle(r0_b),
                },
                RuralZone {
                    bounds: r1_b,
                    center: [725_000., 300_000.],
                    area_km2: 175_000.,
                    rural_km2: 14.,
                    market: Some(1),
                    region: Some(1),
                    geometry: rectangle(r1_b),
                },
            ],
            frame: Some(frame),
            wrap: None,
            ..Default::default()
        };

        Self {
            frame,
            outline,
            continents,
            natural,
            wildlife,
            biota,
            water: WaterNetwork::default(),
            cultures,
            settlements,
            town_id,
        }
    }

    fn run(
        &self,
        k: &dyn SpatialKernel,
        detail: Detail,
        controls: &LandUseControls,
        parent: Option<&WorkingLand>,
    ) -> WorkingLand {
        let magic = Magic::from_products(vec![]);
        let inputs = WorkingLandInputs {
            kernel: k,
            frame: self.frame,
            wrap: None,
            outline: &self.outline,
            detail,
            lineage: Lineage::of_world(42),
            terrain: None,
            continents: &self.continents,
            natural: &self.natural,
            biomes: None,
            cover: None,
            wildlife: Some(&self.wildlife),
            biota: Some(&self.biota),
            water: &self.water,
            magic: &magic,
            cultures: &self.cultures,
            settlements: &self.settlements,
        };
        WorkingLand::generate(&inputs, 42, controls, parent).unwrap()
    }
}

#[test]
fn domesticates_populate_from_languages_tracts_are_single_polygons_and_managed_wood_emerges() {
    let k = NativeGeos::new(1.).unwrap();
    let f = ProvisionFixture::build();
    let w = f.run(&k, Detail::World, &LandUseControls::default(), None);

    // Domesticates are populated from Cultures::languages (fixing dead FolkRank::Family bug).
    assert!(
        w.domesticates.len() >= 4,
        "expected domesticated grain/pulse/fruit/herd/draught/fowl (got {})",
        w.domesticates.len()
    );
    assert!(
        w.tracts.iter().any(|t| !t.crops.is_empty()),
        "cultivated/pastoral tracts should reference domesticated crops"
    );
    assert_single_polygon_tracts(&w);

    // Off-lattice use_at works inside tracts and returns None on dangerous/unpeopled ground.
    assert!(w.use_at([300_000., 300_000.]).is_some());
    assert_eq!(w.use_at([1_020_000., 300_000.]), None);

    // ManagedWood emerges on wooded sloped hills near the hill town.
    assert!(
        w.tracts.iter().any(|t| t.use_kind == LandUse::ManagedWood),
        "ManagedWood should appear on wooded slopes near markets ({:?})",
        w.tracts.iter().map(|t| t.use_kind).collect::<Vec<_>>()
    );

    // Ruined settlement receives no Provision entry.
    assert_eq!(w.provisions.len(), 2);
}

fn assert_single_polygon_tracts(w: &WorkingLand) {
    assert!(!w.tracts.is_empty());
    for t in &w.tracts {
        assert!(
            matches!(t.geometry, Geometry::Polygon { .. }),
            "tract {:?} must be a single Polygon",
            t.id
        );
    }
}

#[test]
fn working_land_controls_move_monotonically_and_region_adds_von_thunen_rings() {
    let k = NativeGeos::new(1.).unwrap();
    let f = ProvisionFixture::build();

    let area_of = |w: &WorkingLand| -> f64 {
        w.tracts
            .iter()
            .map(|t| k.area(&t.geometry).unwrap() / 1e6)
            .sum()
    };
    let low_ext = f.run(
        &k,
        Detail::World,
        &LandUseControls {
            extent: 0.1,
            ..Default::default()
        },
        None,
    );
    let high_ext = f.run(
        &k,
        Detail::World,
        &LandUseControls {
            extent: 0.95,
            ..Default::default()
        },
        None,
    );
    assert!(area_of(&high_ext) > area_of(&low_ext));

    let low_int = f.run(
        &k,
        Detail::World,
        &LandUseControls {
            intensity: 0.15,
            ..Default::default()
        },
        None,
    );
    let high_int = f.run(
        &k,
        Detail::World,
        &LandUseControls {
            intensity: 0.95,
            ..Default::default()
        },
        None,
    );
    assert!(
        high_int.provision(f.town_id).unwrap().surplus
            > low_int.provision(f.town_id).unwrap().surplus
    );

    let low_clear = f.run(
        &k,
        Detail::World,
        &LandUseControls {
            clearing: 0.0,
            ..Default::default()
        },
        None,
    );
    let high_clear = f.run(
        &k,
        Detail::World,
        &LandUseControls {
            clearing: 0.95,
            ..Default::default()
        },
        None,
    );
    assert!(high_clear.clearings.len() > low_clear.clearings.len());

    // Region refinement inherits domesticates and splits inner/outer von Thünen rings.
    let reg = f.run(
        &k,
        Detail::Region,
        &LandUseControls::default(),
        Some(&high_ext),
    );
    assert_eq!(reg.domesticates.len(), high_ext.domesticates.len());
    let town_tracts = reg
        .tracts
        .iter()
        .filter(|t| t.settlement == f.town_id)
        .count();
    assert!(
        town_tracts >= 2,
        "region should form inner and outer von Thunen tracts around town (got {town_tracts})"
    );
}
