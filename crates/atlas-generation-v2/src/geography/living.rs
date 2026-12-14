use super::*;
use crate::{
    crafts::{Craft, Magic},
    ecology::{self, Biota, Detail, Domain, Support, SupportKind, Wildlife},
    geology::LocalScale,
    hydrology::Earthwork,
};

pub(super) fn supports(
    k: &dyn SpatialKernel,
    g: &Geology,
    up: &Upstream<'_>,
) -> Result<Vec<Support>, String> {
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
    k: &'a dyn atlas_map::spatial::SpatialKernel,
    up: &Upstream<'a>,
    magic: &'a Magic<'a>,
) -> Result<impl Fn(crate::spatial::Point) -> Result<ecology::Atmosphere, String> + 'a, String> {
    let temperature = up.get::<Thermal>()?;
    let rain = up.get::<Moisture>()?;
    let changed = magic.air(k)?;
    Ok(move |point| {
        let t = temperature
            .sample(point)
            .ok_or("Missing thermal support for the air")?;
        let r = rain
            .sample(point)
            .ok_or("Missing precipitation for the air")?;
        let (warming, wetting) = changed.at(point)?;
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
pub(super) struct EcologyCache {
    key: atlas_map::Id,
    terrain: Arc<crate::elevation::Terrain>,
    supports: Vec<Support>,
    presences: std::rc::Rc<crate::resolution::Presences>,
}

fn ecology_cache_key(g: &Geology, owner: ProcessId) -> atlas_map::Id {
    let mut bytes = vec![];
    for (prod_owner, rev) in &g.products {
        let prod_owner = super::process_of(prod_owner);
        let is_ecology = matches!(
            prod_owner,
            NaturalRegions::ID
                | Soils::ID
                | Biomes::ID
                | Biota::ID
                | Cover::ID
                | Wildlife::ID
                | Resources::ID
        );
        if !is_ecology && prod_owner < owner {
            bytes.extend(rev.id.to_bytes());
        }
    }
    atlas_map::Id::v5(atlas_map::Id::from_name("ecology cache"), &bytes)
}

pub(super) fn ecology(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    run: &mut CandidateInputs,
) -> Result<Outcome, String> {
    let owner = up.owner();
    let lineage = run.lineage;
    let key = ecology_cache_key(g, owner);
    if run.ecology.as_ref().is_none_or(|c| c.key != key) {
        let terrain = g.terrain_before(k, Some(owner))?;
        let supports = supports(k, g, up)?;
        let mut presence_sets = vec![terrain
            .forms
            .volcanics
            .presences(crate::resolution::FamilyKey::Volcanics)?];
        if let Some(water) = up.optional::<WaterNetwork>()? {
            let magic = Magic::read(up)?;
            let effective = magic.effective_water(k, water)?;
            presence_sets.push(
                effective
                    .cascades
                    .presences(crate::resolution::FamilyKey::Cascades)?,
            );
            for (_, prod) in magic.crafts() {
                presence_sets.push(
                    prod.loci
                        .presences(crate::resolution::FamilyKey::MagicLoci)?,
                );
                presence_sets.push(
                    prod.meeting_subjects
                        .presences(crate::resolution::FamilyKey::CraftMeetings)?,
                );
            }
        }
        let presences = std::rc::Rc::new(crate::resolution::Presences::gather(presence_sets));
        run.ecology = Some(EcologyCache {
            key,
            terrain,
            supports,
            presences,
        });
    }
    let cached = run.ecology.as_ref().unwrap();
    let mut local_supports;
    let supports: &[Support] = if owner == Cover::ID && stage.settings.local.is_some() {
        local_supports = cached.supports.clone();
        if let Some(farms) = stage.parent.and_then(WorkingLand::get) {
            for tract in &farms.tracts {
                if matches!(tract.use_kind, crate::civilization::LandUse::ManagedWood) {
                    continue;
                }
                local_supports.push(Support::new(
                    tract.id,
                    SupportKind::Exclusion,
                    tract.geometry.clone(),
                    0.,
                    1.,
                ));
            }
        }
        if let Some(towns) = stage.parent.and_then(Settlements::get) {
            for town in &towns.centers {
                local_supports.push(Support::new(
                    town.id,
                    SupportKind::Exclusion,
                    town.envelope.clone(),
                    0.,
                    1.,
                ));
            }
        }
        &local_supports
    } else {
        &cached.supports
    };
    let magic = Magic::read(up)?;
    let weather = weather(k, up, &magic)?;
    let d = Domain::new(
        k,
        &cached.terrain,
        detail(stage),
        lineage,
        supports,
        &weather,
    )?
    .with_deposits(deposits(up)?)
    .with_presences(cached.presences.clone());
    let p = stage.parent;
    Ok(match owner {
        ecology::NaturalRegions::ID => Outcome::Regions(ecology::NaturalRegions::generate(
            &d,
            up,
            p.and_then(ecology::NaturalRegions::get),
        )?),
        Soils::ID => Outcome::Soils(Soils::generate(
            &d,
            &|p| up.get::<crate::climate::Wind>().map(|w| w.near(p).vector),
            ecology::Bodies {
                natural: up.optional::<ecology::NaturalRegions>()?,
            },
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
            p.and_then(Biota::get)
                .zip(p.and_then(ecology::NaturalRegions::get)),
        )?),
        Cover::ID => Outcome::Cover(Cover::generate(
            &d,
            up,
            seed,
            &stage.controls::<Cover>()?,
            p.and_then(Cover::get),
            &|p| up.get::<crate::climate::Wind>().map(|w| w.near(p).vector),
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
