use super::*;
use crate::{
    civilization::{
        country::{Country, CountryInputs},
        CivilInputs, Detail, Domain, Opportunity, OpportunityKind, Waterway,
    },
    crafts::{Craft, Magic},
    ecology::ResourceKind,
    geology::LocalScale,
    hydrology::OutletKind,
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
    sites.extend(up.get::<Soils>()?.fertile.iter().map(|p| Opportunity {
        id: p.id,
        geometry: p.geometry.clone(),
        kind: OpportunityKind::Fertile,
        strength: p.value,
    }));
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
pub(super) fn civilization(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let owner = up.owner();
    let terrain = g.terrain_before(k, Some(owner))?;
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    let rivers = waterways(&water);
    let sites = opportunities(up, &magic)?;
    up.declares(Cover::ID)?;
    let vegetation = g.effective_cover(k, Some(owner))?;
    let inputs = CivilInputs {
        rivers: &rivers,
        opportunities: &sites,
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
    let ice = match up.optional::<crate::hydrology::IceGeography>()? {
        Some(i) => Some(magic.effective_ice(k, i)?),
        None => None,
    };
    let air = super::living::weather(up, &magic)?;
    let country = Country::survey(
        k,
        lineage,
        d.outline().clone(),
        &CountryInputs {
            soils: up.get()?,
            biomes: up.get()?,
            cover: &vegetation,
            water: &water,
            ice: ice.as_ref(),
            resources: up.get()?,
            magic: &magic,
            climate: &air,
        },
    )?;
    Ok(match owner {
        Cultures::ID => Outcome::Cultures(Cultures::generate(
            &country,
            lineage,
            up,
            seed,
            &stage.controls::<Cultures>()?,
            stage.parent.and_then(Cultures::get),
        )?),
        Settlements::ID => Outcome::Settlements(Settlements::generate(
            &d,
            &country,
            up.get::<Cultures>()?,
            seed,
            &stage.controls::<Settlements>()?,
            stage.parent.and_then(Settlements::get),
        )?),
        WorkingLand::ID => Outcome::WorkingLand(WorkingLand::generate(
            &country,
            up,
            seed,
            &stage.controls::<WorkingLand>()?,
            stage.parent.and_then(WorkingLand::get),
        )?),
        Economy::ID => Outcome::Economy(Economy::generate(
            &country,
            up,
            seed,
            &stage.controls::<Economy>()?,
            stage.parent.and_then(Economy::get),
        )?),
        Realms::ID => Outcome::Realms(Realms::generate(
            &country,
            up,
            seed,
            &stage.controls::<Realms>()?,
            stage.parent.and_then(Realms::get),
        )?),
        RegionalWays::ID => Outcome::Ways(RegionalWays::generate(
            &d,
            &country,
            up,
            &stage.controls::<RegionalWays>()?,
            stage.parent.and_then(RegionalWays::get),
        )?),
        RegionalPlaces::ID => {
            let controls = stage.controls::<RegionalPlaces>()?;
            let mut places = RegionalPlaces::generate(
                &d,
                &country,
                up,
                seed,
                &controls,
                stage.parent.and_then(RegionalPlaces::get),
            )?;
            places.realize_works(&d, &water, up.get()?, up.get()?, &controls)?;
            Outcome::Places(places)
        }
        _ => return Err(format!("Unknown civilization owner {owner}")),
    })
}
