use super::*;
use crate::{
    civilization::{
        chronicle::ChronicleInputs,
        CivilInputs, CultureInputs, Detail, Domain, EconomyInputs, Opportunity, OpportunityKind,
        PlacesInputs, RealmsInputs, SettlementInputs, Waterway, WaysInputs, WorkingLandInputs,
    },
    crafts::{Craft, Magic},
    ecology::{NaturalRegions, ResourceKind, Wildlife},
    geology::LocalScale,
    hydrology::OutletKind,
    languages::LanguageFamilies,
};

fn waterways(water: &WaterNetwork) -> Vec<Waterway> {
    let reaches = water.reaches.iter().map(|r| Waterway {
        id: r.id,
        geometry: r.geometry.clone(),
        discharge: r.runoff_m3_s,
        outlet: (r.downstream.is_none()
            && matches!(r.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea))
        .then_some(r.outlet.position),
    });
    reaches
        .chain(water.lakes.iter().map(|l| Waterway {
            id: l.id,
            geometry: l.geometry.clone(),
            outlet: None,
            discharge: 0.,
        }))
        .collect()
}
pub(super) fn opportunities(
    up: &Upstream<'_>,
    magic: &Magic<'_>,
) -> Result<Vec<Opportunity>, String> {
    let mut sites = vec![];
    for site in &up.get::<Resources>()?.sites {
        let kind = match site.kind {
            ResourceKind::MineralVein
            | ResourceKind::Placer
            | ResourceKind::Evaporite
            | ResourceKind::Quarry
            | ResourceKind::Clay
            | ResourceKind::Gravel => OpportunityKind::Mineral,
            ResourceKind::Timber => OpportunityKind::Timber,
            ResourceKind::Fish => OpportunityKind::Fish,
            ResourceKind::Game => OpportunityKind::Game,
            ResourceKind::Peat => OpportunityKind::Peat,
            ResourceKind::Spring => OpportunityKind::Spring,
            kind if kind.hazard() => OpportunityKind::Hazard,
            _ => continue,
        };
        sites.push(Opportunity {
            id: site.id,
            geometry: site.geometry.clone(),
            kind,
            strength: if site.kind.hazard() {
                site.severity
            } else {
                site.grade * site.access
            },
        });
    }
    for s in magic.landscapes() {
        let kind = match s.craft() {
            Craft::Fire => OpportunityKind::Fire,
            Craft::Pressure => OpportunityKind::Pressure,
            Craft::Aurora => OpportunityKind::Aurora,
            Craft::Greenwood => OpportunityKind::Greenwood,
            Craft::Salt => OpportunityKind::Salt,
            Craft::Veil => OpportunityKind::Veil,
            Craft::Hallowed => OpportunityKind::Hallowed,
        };
        sites.push(Opportunity {
            id: s.id,
            geometry: s.geometry.clone(),
            kind,
            strength: s.strength.clamp(0., 1.),
        });
    }
    Ok(sites)
}
/// The map's individuals: the instances of every domain that stand out from their kind
/// around them at the map's scale, with its parent's that it holds.
pub(super) fn notables(
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
) -> Result<Outcome, String> {
    up.declares("landform-definitions")?;
    let mut instances = g.forms()?.summits();
    if let Some(s) = up.optional::<Settlements>()? {
        instances.extend(s.instances());
        if let Some(p) = up.optional::<RegionalPlaces>()? {
            instances.extend(p.instances(s));
        }
    }
    if let Some(w) = up.optional::<crate::ecology::Wildlife>()? {
        instances.extend(w.instances());
    }
    let region = stage.parent.is_some() || stage.settings.instructions.adopted_region;
    let scale = crate::prominence::reach_at(!region && stage.settings.local.is_none(), region);
    Ok(Outcome::Notables(Notables::generate(
        &instances,
        scale,
        &stage.controls::<Notables>()?,
        stage.parent.and_then(Notables::get),
    )?))
}
/// Shared immutable world chronicle, run strictly off the station lattice (never builds
/// `Country::survey` or reads `StationGrid`). A refined Region inherits its parent's
/// chronicle verbatim.
pub(super) fn chronicle(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<WorldChronicle>()?;
    if let Some(parent) = stage.parent.and_then(WorldChronicle::get) {
        return Ok(Outcome::Chronicle(parent.clone()));
    }
    let owner = up.owner();
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    let sampler = terrain.evaluator(k)?;
    let fidelity = terrain.sampling_metres.unwrap_or(100.);
    let height = |p: crate::spatial::Point| sampler.height(p, fidelity);
    let inputs = ChronicleInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        continents: &terrain.continents,
        natural: up.get::<NaturalRegions>()?,
        water: &water,
        resources: up.get::<Resources>()?,
        wildlife: up.get::<Wildlife>()?,
        magic: &magic,
        families: up.optional::<LanguageFamilies>()?,
        height: &height,
    };
    Ok(Outcome::Chronicle(WorldChronicle::generate(
        &inputs, lineage, seed, &controls, None,
    )?))
}
/// Cultures, living languages, and faiths formed directly on `forming` and
/// `WorldChronicle`, completely off `StationGrid` and `Country::survey`.
pub(super) fn cultures(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<Cultures>()?;
    let owner = up.owner();
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    up.declares(Cover::ID)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let mesh_m = terrain.sampling_metres.unwrap_or(20_000.);
    let inputs = CultureInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        continents: &terrain.continents,
        natural: up.get::<NaturalRegions>()?,
        biomes: up.optional::<Biomes>()?,
        cover: Some(&vegetation),
        wildlife: up.optional::<Wildlife>()?,
        water: &water,
        magic: &magic,
        families: up.optional::<LanguageFamilies>()?,
        chronicle: up.optional::<WorldChronicle>()?,
        mesh_m,
        lineage,
        seed,
    };
    Ok(Outcome::Cultures(Cultures::generate_formed(
        &inputs,
        &controls,
        stage.parent.and_then(Cultures::get),
    )?))
}
/// Settlements realized off `StationGrid` and `Country::survey` from `WorldChronicle`,
/// `Cultures`, `GroundReader`, and `forming::halo`.
pub(super) fn settlements(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<Settlements>()?;
    let owner = up.owner();
    let detail = civil_detail(stage);
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    up.declares(Cover::ID)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let outline = terrain
        .footprint
        .as_ref()
        .map(atlas_map::regions::as_geometry)
        .unwrap_or_else(|| atlas_map::regions::rectangle(terrain.frame));
    let sampler = terrain.evaluator(k)?;
    let fidelity = terrain.sampling_metres.unwrap_or(100.);
    let height = |p: crate::spatial::Point| sampler.height(p, fidelity);
    let inputs = SettlementInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        outline: &outline,
        detail,
        lineage,
        mesh_m: fidelity,
        continents: &terrain.continents,
        natural: up.get::<NaturalRegions>()?,
        biomes: up.optional::<Biomes>()?,
        cover: Some(&vegetation),
        wildlife: up.optional::<Wildlife>()?,
        water: &water,
        resources: up.get::<Resources>()?,
        magic: &magic,
        cultures: up.get::<Cultures>()?,
        families: up.optional::<LanguageFamilies>()?,
        chronicle: up.optional::<WorldChronicle>()?,
        height: &height,
    };
    Ok(Outcome::Settlements(Settlements::generate(
        &inputs,
        seed,
        &controls,
        stage.parent.and_then(Settlements::get),
    )?))
}
/// Working land realized off `StationGrid` and `Country::survey` via `forming` and
/// `GroundReader`.
pub(super) fn working_land(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<WorkingLand>()?;
    let owner = up.owner();
    let detail = civil_detail(stage);
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    up.declares(Cover::ID)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let outline = terrain
        .footprint
        .as_ref()
        .map(atlas_map::regions::as_geometry)
        .unwrap_or_else(|| atlas_map::regions::rectangle(terrain.frame));
    let inputs = WorkingLandInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        outline: &outline,
        detail,
        lineage,
        mesh_m: terrain.sampling_metres.unwrap_or(100.),
        continents: &terrain.continents,
        natural: up.get::<NaturalRegions>()?,
        biomes: up.optional::<Biomes>()?,
        cover: Some(&vegetation),
        wildlife: up.optional::<Wildlife>()?,
        biota: up.optional::<Biota>()?,
        water: &water,
        magic: &magic,
        cultures: up.get::<Cultures>()?,
        settlements: up.get::<Settlements>()?,
    };
    Ok(Outcome::WorkingLand(WorkingLand::generate(
        &inputs,
        seed,
        &controls,
        stage.parent.and_then(WorkingLand::get),
    )?))
}
/// Economy realized off `StationGrid` and `Country::survey` over the sparse multimodal
/// `TradeGraph` and declarative goods catalogue.
pub(super) fn economy(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    _lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<Economy>()?;
    let owner = up.owner();
    let detail = civil_detail(stage);
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    up.declares(Cover::ID)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let inputs = EconomyInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        detail,
        natural: up.get::<NaturalRegions>()?,
        biomes: up.optional::<Biomes>()?,
        cover: Some(&vegetation),
        wildlife: up.optional::<Wildlife>()?,
        biota: up.optional::<Biota>()?,
        water: &water,
        resources: up.get::<Resources>()?,
        magic: &magic,
        cultures: up.get::<Cultures>()?,
        chronicle: up.optional::<WorldChronicle>()?,
        settlements: up.get::<Settlements>()?,
        working_land: up.get::<WorkingLand>()?,
    };
    Ok(Outcome::Economy(Economy::generate(
        &inputs,
        seed,
        &controls,
        stage.parent.and_then(Economy::get),
    )?))
}
/// Political territories, claims, enclaves, leagues, and area-based diplomacy realized
/// off `Country::survey` and `StationGrid` via `forming` and `WorldChronicle`.
pub(super) fn realms(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    _lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<Realms>()?;
    let owner = up.owner();
    let detail = civil_detail(stage);
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    up.declares(Cover::ID)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let outline = terrain
        .footprint
        .as_ref()
        .map(atlas_map::regions::as_geometry)
        .unwrap_or_else(|| atlas_map::regions::rectangle(terrain.frame));
    let inputs = RealmsInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        outline: &outline,
        detail,
        mesh_m: terrain.sampling_metres.unwrap_or(100.),
        continents: &terrain.continents,
        natural: up.get::<NaturalRegions>()?,
        biomes: up.optional::<Biomes>()?,
        cover: Some(&vegetation),
        wildlife: up.optional::<Wildlife>()?,
        water: &water,
        magic: &magic,
        cultures: up.get::<Cultures>()?,
        chronicle: up.optional::<WorldChronicle>()?,
        settlements: up.get::<Settlements>()?,
        working_land: up.get::<WorkingLand>()?,
        economy: up.get::<Economy>()?,
    };
    Ok(Outcome::Realms(Realms::generate(
        &inputs,
        seed,
        &controls,
        stage.parent.and_then(Realms::get),
    )?))
}
/// Regional travel and trade routes realized off `Country::survey` and `Network::build`
/// with terrain/noise/causal overland A*, exact riverways, and wind/current sea lanes.
pub(super) fn ways(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    _lineage: Lineage,
) -> Result<Outcome, String> {
    let controls = stage.controls::<RegionalWays>()?;
    let owner = up.owner();
    let detail = civil_detail(stage);
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    let ice = match up.optional::<crate::hydrology::IceGeography>()? {
        Some(i) => Some(magic.effective_ice(k, i)?),
        None => None,
    };
    let outline = terrain
        .footprint
        .as_ref()
        .map(atlas_map::regions::as_geometry)
        .unwrap_or_else(|| atlas_map::regions::rectangle(terrain.frame));
    let inputs = WaysInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        outline: &outline,
        detail,
        mesh_m: terrain.sampling_metres.unwrap_or(100.),
        terrain: &terrain,
        continents: &terrain.continents,
        natural: up.get::<NaturalRegions>()?,
        water: &water,
        ice: ice.as_ref(),
        wind: up.optional::<crate::climate::Wind>()?,
        ocean: up.optional::<crate::climate::Ocean>()?,
        wildlife: up.optional::<Wildlife>()?,
        resources: up.optional::<Resources>()?,
        magic: &magic,
        cultures: up.get::<Cultures>()?,
        chronicle: up.optional::<WorldChronicle>()?,
        settlements: up.get::<Settlements>()?,
        economy: up.get::<Economy>()?,
        realms: up.get::<Realms>()?,
    };
    Ok(Outcome::Ways(RegionalWays::generate(
        &inputs,
        seed,
        &controls,
        stage.parent.and_then(RegionalWays::get),
    )?))
}
fn civil_detail(stage: &Stage<'_>) -> Detail {
    match stage.settings.local {
        Some(LocalScale::City) => Detail::City,
        Some(_) => Detail::Street,
        None if stage.parent.is_some() || stage.settings.instructions.adopted_region => {
            Detail::Region
        }
        None => Detail::World,
    }
}

/// Regional places and major works realized off `Country::survey` and `CivilCache`, using
/// continuous terrain, water, magic, chronicle, ways, and realms directly.
pub(super) fn places(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let detail = civil_detail(stage);
    let terrain = g.terrain_before(k, Some(RegionalPlaces::ID))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get::<WaterNetwork>()?)?;
    let rivers = waterways(&water);
    let sites = opportunities(up, &magic)?;
    let civil = CivilInputs {
        rivers: &rivers,
        opportunities: &sites,
    };
    let d = Domain::new(k, &terrain, detail, lineage, &civil)?;
    let controls = stage.controls::<RegionalPlaces>()?;
    let inputs = PlacesInputs {
        water: &water,
        resources: up.get()?,
        magic: &magic,
        cultures: up.get()?,
        chronicle: up.optional()?,
        settlements: up.get()?,
        economy: up.get()?,
        realms: up.get()?,
        ways: up.get()?,
    };
    let mut places = RegionalPlaces::generate(
        &d,
        &inputs,
        seed,
        &controls,
        stage.parent.and_then(RegionalPlaces::get),
    )?;
    places.realize_works(&d, &water, inputs.settlements, inputs.ways, &controls)?;
    Ok(Outcome::Places(places))
}
