use super::*;
use crate::{
    civilization::{CivilInputs, Detail, Domain, Ground, Opportunity, OpportunityKind, Waterway},
    ecology::ResourceKind,
    geology::LocalScale,
    hydrology::OutletKind,
    manifestations::Domain as MagicDomain,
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
    g: &Geology,
    magic: &Manifestations,
) -> Result<Vec<Opportunity>, String> {
    let mut sites = vec![];
    for site in &Resources::require(g)?.sites {
        let kind = match site.kind {
            ResourceKind::MineralVein | ResourceKind::Placer | ResourceKind::Evaporite => {
                OpportunityKind::Mineral
            }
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
    sites.extend(Soils::require(g)?.patches.iter().map(|p| Opportunity {
        id: p.id,
        geometry: p.geometry.clone(),
        kind: OpportunityKind::Fertile,
        strength: p.value.fertility,
    }));
    for s in &magic.supports {
        let kind = match s.domain {
            MagicDomain::Fire => OpportunityKind::Fire,
            MagicDomain::Pressure => OpportunityKind::Pressure,
            MagicDomain::Aurora => OpportunityKind::Aurora,
            MagicDomain::Greenwood => OpportunityKind::Greenwood,
            MagicDomain::Salt => OpportunityKind::Salt,
            MagicDomain::Veil => OpportunityKind::Veil,
            MagicDomain::Hallowed => OpportunityKind::Hallowed,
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
pub(super) fn civilization(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    owner: &str,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Manifestations::require(g)?;
    let water = magic.effective_water(k, WaterNetwork::require(g)?)?;
    let rivers = waterways(&water);
    let sites = opportunities(g, magic)?;
    let soils = Soils::require(g)?.query(k)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let cover = vegetation.query(k)?;
    let hazards = Resources::require(g)?.query(k)?;
    let ground = |p| {
        Ok(Ground {
            fertility: soils.at(p)?.map_or(0., |s| s.fertility),
            woodland: cover.at(p)?.map_or(0., |s| s.woodland),
            hazard: hazards.at(p)?,
        })
    };
    let inputs = CivilInputs {
        rivers: &rivers,
        opportunities: &sites,
        sample: &ground,
    };
    let detail = match stage.settings.local {
        Some(LocalScale::City) => Detail::City,
        Some(_) => Detail::Street,
        None if stage.parent.is_some() || stage.settings.instructions.adopted_region => {
            Detail::Region
        }
        None => Detail::World,
    };
    let d = Domain::new(k, &terrain, detail, lineage, &inputs)?;
    macro_rules! run {
        ($variant:ident, $ty:ty $(, $input:ty)*) => {
            Outcome::$variant(<$ty>::generate(&d, $(<$input>::require(g)?,)* seed,
                &stage.controls::<$ty>()?, stage.parent.and_then(<$ty>::get))?)
        };
    }
    Ok(match owner {
        Settlements::ID => run!(Settlements, Settlements),
        WorkingLand::ID => {
            let controls = stage.controls::<WorkingLand>()?;
            let mut farms = WorkingLand::generate(
                &d,
                Settlements::require(g)?,
                seed,
                &controls,
                stage.parent.and_then(WorkingLand::get),
            )?;
            farms.realize_clearing(k, &vegetation, &controls)?;
            Outcome::WorkingLand(farms)
        }
        Economy::ID => run!(Economy, Economy, Settlements, WorkingLand),
        Cultures::ID => run!(Cultures, Cultures, Settlements, Economy),
        Realms::ID => run!(Realms, Realms, Settlements, Economy, Cultures),
        RegionalWays::ID => run!(Ways, RegionalWays, Settlements, Economy, Realms),
        RegionalPlaces::ID => {
            let controls = stage.controls::<RegionalPlaces>()?;
            let towns = Settlements::require(g)?;
            let ways = RegionalWays::require(g)?;
            let mut places = RegionalPlaces::generate(
                &d,
                towns,
                Economy::require(g)?,
                Cultures::require(g)?,
                Realms::require(g)?,
                ways,
                seed,
                &controls,
                stage.parent.and_then(RegionalPlaces::get),
            )?;
            places.realize_works(&d, &water, towns, ways, &controls)?;
            Outcome::Places(places)
        }
        _ => return Err(format!("Unknown civilization owner {owner}")),
    })
}
