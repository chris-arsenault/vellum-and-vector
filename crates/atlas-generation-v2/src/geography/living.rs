use super::*;
use crate::{
    crafts::{Craft, Magic},
    ecology::{self, Biota, Detail, Domain, Support, SupportKind, Wildlife},
    geology::LocalScale,
    hydrology::Earthwork,
};

fn supports(k: &dyn SpatialKernel, g: &Geology, up: &Upstream<'_>) -> Result<Vec<Support>, String> {
    let magic = Magic::read(up)?;
    let water = magic.effective_water(k, up.get()?)?;
    let ice = magic.effective_ice(k, up.get()?)?;
    let mut out: Vec<_> = water
        .reaches
        .iter()
        .map(|r| Support {
            level_m: Some(0.5 * (r.stages_m[0] + r.stages_m[1])),
            downstream: r.downstream,
            ..Support::new(
                r.id,
                SupportKind::River,
                r.geometry.clone(),
                r.width_m,
                if r.perennial { 1. } else { 0.45 },
            )
        })
        .collect();
    out.extend(water.lakes.iter().map(|l| Support {
        level_m: Some(l.stage_m),
        saline: l.saline,
        ..Support::new(l.id, SupportKind::Lake, l.geometry.clone(), 0., 1.)
    }));
    for f in water.landforms.iter().chain(&ice.records) {
        let kind = match f.kind.as_str() {
            "floodplain" | "delta" | "lake-flat" => SupportKind::Floodplain,
            "alluvial-plain" | "alluvial-fan" | "outwash-plain" => SupportKind::Alluvium,
            "spring" => SupportKind::Spring,
            "moraine" | "till" | "till-plain" | "drumlin-field" => SupportKind::GlacialTill,
            "ice-cap" | "glacier" | "snowfield" => SupportKind::Ice,
            _ => continue,
        };
        out.push(Support::new(
            f.id,
            kind,
            f.geometry.clone(),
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
                Earthwork::Alluvium => SupportKind::Alluvium,
                Earthwork::ShoreAccretion => SupportKind::ShoreDeposit,
                _ => continue,
            };
            out.push(Support::new(
                op.cause,
                kind,
                op.support.clone(),
                op.radius_m * 2.,
                1.,
            ));
        }
    }
    for s in magic.landscapes() {
        let kind = match s.craft() {
            Craft::Fire => SupportKind::Fire,
            Craft::Aurora => SupportKind::Aurora,
            Craft::Pressure => SupportKind::Pressure,
            Craft::Greenwood => SupportKind::Greenwood,
            Craft::Salt => SupportKind::Salt,
            Craft::Veil => SupportKind::Veil,
            Craft::Hallowed => SupportKind::Hallowed,
        };
        out.push(Support::new(
            s.id,
            kind,
            s.geometry.clone(),
            s.reach_m * 2.,
            s.strength,
        ));
    }
    out.extend(magic.meetings().map(|s| {
        Support::new(
            s.id,
            SupportKind::Confluence,
            s.geometry.clone(),
            0.,
            s.strength,
        )
    }));
    Ok(out)
}
/// The air as the crafts left it: warmer over Fire's ground, wetter under fog. Ecology
/// and civilization read the same air.
pub(super) fn weather<'a>(
    up: &Upstream<'a>,
    magic: &'a Magic<'a>,
) -> Result<impl Fn(crate::spatial::Point) -> Result<ecology::Atmosphere, String> + 'a, String> {
    let temperature = up.get::<Thermal>()?;
    let rain = up.get::<Moisture>()?;
    Ok(move |point| {
        let t = temperature
            .sample(point)
            .ok_or("Missing thermal support for the air")?;
        let r = rain
            .sample(point)
            .ok_or("Missing precipitation for the air")?;
        let (warming, wetting) = magic.air(point);
        Ok(ecology::Atmosphere {
            mean_c: t.mean_c + warming,
            seasonal_range_c: t.seasonal_range_c,
            annual_mm: r.annual_mm + wetting,
            demand_mm: r.demand_mm,
            seasonal_contrast: r.seasonal_contrast,
            fog: r.fog,
        })
    })
}
fn detail(stage: &Stage<'_>) -> Detail {
    match stage.settings.local {
        Some(LocalScale::City) => Detail::City,
        Some(LocalScale::Street { .. }) => Detail::Street,
        Some(LocalScale::Ground { .. }) => Detail::Ground,
        None if stage.parent.is_some() || stage.settings.instructions.adopted_region => {
            Detail::Region
        }
        None => Detail::World,
    }
}
/// What water and ice laid on the ground, where soils read it.
fn deposits<'a>(up: &Upstream<'a>) -> Result<Vec<&'a crate::hydrology::Reshaping>, String> {
    let mut deposits = vec![];
    if up.owner() == Soils::ID {
        if let Some(w) = up.optional::<WaterNetwork>()? {
            deposits.extend(w.reshaping.as_deref());
        }
        if let Some(ice) = up.optional::<crate::hydrology::IceGeography>()? {
            deposits.extend(ice.reshaping.as_deref());
        }
    }
    Ok(deposits)
}
pub(super) fn ecology(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let owner = up.owner();
    let terrain = g.terrain_before(k, Some(owner))?;
    let mut supports = supports(k, g, up)?;
    if owner == Cover::ID && stage.settings.local.is_some() {
        if let Some(farms) = stage.parent.and_then(WorkingLand::get) {
            for tract in &farms.tracts {
                if matches!(tract.use_kind, crate::civilization::LandUse::ManagedWood) {
                    continue;
                }
                supports.push(Support::new(
                    tract.id,
                    SupportKind::Exclusion,
                    tract.geometry.clone(),
                    0.,
                    1.,
                ));
            }
        }
    }
    let magic = Magic::read(up)?;
    let weather = weather(up, &magic)?;
    let d = Domain::new(k, &terrain, detail(stage), lineage, &supports, &weather)?
        .with_deposits(deposits(up)?);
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
            up,
            seed,
            &stage.controls::<Biomes>()?,
            p.and_then(Biomes::get),
        )?),
        Biota::ID => Outcome::Biota(Biota::generate(
            &d,
            up,
            seed,
            &stage.controls::<Biota>()?,
            p.and_then(Biota::get),
        )?),
        Cover::ID => Outcome::Cover(Cover::generate(
            &d,
            up,
            seed,
            &stage.controls::<Cover>()?,
            p.and_then(Cover::get),
        )?),
        Wildlife::ID => Outcome::Fauna(Wildlife::generate(
            &d,
            up,
            seed,
            &stage.controls::<Wildlife>()?,
            stage.parent.and_then(Wildlife::get),
        )?),
        Resources::ID => Outcome::Resources(Resources::generate(
            &d,
            up,
            seed,
            &stage.controls::<Resources>()?,
            p.and_then(Resources::get),
        )?),
        _ => return Err(format!("Unknown ecology owner {owner}")),
    })
}
