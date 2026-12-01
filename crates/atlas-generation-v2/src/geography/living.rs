use super::*;
use crate::{
    ecology::{self, Detail, Domain, Support, SupportKind},
    geology::LocalScale,
    hydrology::Earthwork,
    manifestations::{Domain as MagicDomain, Inputs, Manifestations},
};
use atlas_map::Geometry;

pub(super) fn manifestations(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    seed: u64,
) -> Result<Outcome, String> {
    let terrain = g.terrain_before(k, Some(Manifestations::ID))?;
    let inputs = Inputs {
        terrain: &terrain,
        sources: MagicSources::require(g)?,
        water: WaterNetwork::require(g)?,
        ice: IceGeography::require(g)?,
        thermal: Thermal::require(g)?,
        moisture: Moisture::require(g)?,
        wind: Wind::require(g)?,
        ocean: Ocean::require(g)?,
    };
    Ok(Outcome::Manifestations(Manifestations::generate(
        k,
        &inputs,
        seed,
        &stage.controls::<Manifestations>()?,
        stage.parent.and_then(Manifestations::get),
    )?))
}

fn support(
    id: atlas_map::Id,
    kind: SupportKind,
    geometry: &Geometry,
    width_m: f64,
    strength: f64,
) -> Support {
    Support {
        id,
        kind,
        geometry: geometry.clone(),
        width_m,
        strength,
    }
}
fn supports(k: &dyn SpatialKernel, g: &Geology) -> Result<Vec<Support>, String> {
    let magic = Manifestations::require(g)?;
    let water = magic.effective_water(k, WaterNetwork::require(g)?)?;
    let ice = magic.effective_ice(k, IceGeography::require(g)?)?;
    let mut out: Vec<_> = water
        .reaches
        .iter()
        .map(|r| {
            support(
                r.id,
                SupportKind::River,
                &r.geometry,
                r.width_m,
                if r.perennial { 1. } else { 0.45 },
            )
        })
        .collect();
    out.extend(
        water
            .lakes
            .iter()
            .map(|l| support(l.id, SupportKind::Lake, &l.geometry, 0., 1.)),
    );
    for f in water.landforms.iter().chain(&ice.records) {
        let kind = match f.kind.as_str() {
            "floodplain" | "delta" => SupportKind::Floodplain,
            "spring" => SupportKind::Spring,
            "moraine" | "till" => SupportKind::GlacialTill,
            "ice-cap" | "glacier" | "snowfield" => SupportKind::Ice,
            _ => continue,
        };
        out.push(support(
            f.id,
            kind,
            &f.geometry,
            f.attributes
                .get("widthM")
                .and_then(Value::as_f64)
                .unwrap_or(0.),
            1.,
        ));
    }
    for (_, ops) in g.terrain_operations() {
        for op in ops {
            let kind = match op.kind {
                Earthwork::Till => SupportKind::GlacialTill,
                Earthwork::Alluvium => SupportKind::Alluvium,
                Earthwork::ShoreAccretion => SupportKind::ShoreDeposit,
                _ => continue,
            };
            out.push(support(op.cause, kind, &op.support, op.radius_m * 2., 1.));
        }
    }
    for s in &magic.supports {
        let kind = match s.domain {
            MagicDomain::Fire => SupportKind::Fire,
            MagicDomain::Aurora => SupportKind::Aurora,
            MagicDomain::Pressure => SupportKind::Pressure,
            MagicDomain::Greenwood => SupportKind::Greenwood,
            MagicDomain::Salt => SupportKind::Salt,
            MagicDomain::Veil => SupportKind::Veil,
            MagicDomain::Hallowed => SupportKind::Hallowed,
        };
        out.push(support(s.id, kind, &s.geometry, s.reach_m * 2., s.strength));
    }
    out.extend(
        magic
            .meetings
            .iter()
            .map(|s| support(s.id, SupportKind::Confluence, &s.geometry, 0., s.strength)),
    );
    Ok(out)
}
pub(super) fn ecology(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    owner: &str,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let terrain = g.terrain_before(k, Some(owner))?;
    let mut supports = supports(k, g)?;
    if owner == Cover::ID && stage.settings.local.is_some() {
        if let Some(farms) = stage.parent.and_then(WorkingLand::get) {
            for tract in &farms.tracts {
                if matches!(tract.use_kind, crate::civilization::LandUse::ManagedWood) {
                    continue;
                }
                supports.push(support(
                    tract.id,
                    SupportKind::Exclusion,
                    &tract.geometry,
                    0.,
                    1.,
                ));
            }
        }
    }
    let temperature = Thermal::require(g)?;
    let rain = Moisture::require(g)?;
    let weather = |point| {
        let t = temperature
            .sample(point)
            .ok_or("Missing thermal support for ecology")?;
        let r = rain
            .sample(point)
            .ok_or("Missing precipitation for ecology")?;
        Ok(ecology::Atmosphere {
            mean_c: t.mean_c,
            annual_mm: r.annual_mm,
            aridity: r.aridity,
        })
    };
    let detail = match stage.settings.local {
        Some(LocalScale::City) => Detail::City,
        Some(LocalScale::Street { .. }) => Detail::Street,
        Some(LocalScale::Ground { .. }) => Detail::Ground,
        None if stage.parent.is_some() || stage.settings.instructions.adopted_region => {
            Detail::Region
        }
        None => Detail::World,
    };
    let d = Domain::new(k, &terrain, detail, lineage, &supports, &weather)?;
    let p = stage.parent;
    Ok(match owner {
        Soils::ID => Outcome::Soils(Soils::generate(
            &d,
            seed,
            &stage.controls::<Soils>()?,
            p.and_then(Soils::get),
        )?),
        Biomes::ID => Outcome::Biomes(Biomes::generate(
            &d,
            Soils::require(g)?,
            seed,
            &stage.controls::<Biomes>()?,
            p.and_then(Biomes::get),
        )?),
        Cover::ID => Outcome::Cover(Cover::generate(
            &d,
            Soils::require(g)?,
            Biomes::require(g)?,
            seed,
            &stage.controls::<Cover>()?,
            p.and_then(Cover::get),
        )?),
        Resources::ID => Outcome::Resources(Resources::generate(
            &d,
            Soils::require(g)?,
            Biomes::require(g)?,
            Cover::require(g)?,
            seed,
            &stage.controls::<Resources>()?,
            p.and_then(Resources::get),
        )?),
        _ => return Err(format!("Unknown ecology owner {owner}")),
    })
}
