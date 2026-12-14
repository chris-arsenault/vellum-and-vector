//! Runs the processes that work on the ground as everything before them left it: the
//! language families and the magical crafts, both on the ground read at points via
//! `forming` (zero drainage station lattice).
use super::*;
use crate::{
    crafts::{self, Ground},
    hydrology::Domain,
    languages::LanguageInputs,
};
use atlas_map::Geometry;

pub(super) fn languages(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    // A refined map speaks its parent's languages, so its places keep their names.
    if let Some(parent) = stage.parent.and_then(LanguageFamilies::get) {
        return Ok(Outcome::Families(parent.clone()));
    }
    let terrain = g.terrain_before(k, Some(up.owner()))?;
    let climate = physical::station_climate(up)?;
    let d = Domain::new(k, &terrain, stage.settings, lineage, &climate)?;
    let land_geoms: Vec<Geometry> = terrain
        .continents
        .land
        .iter()
        .map(|m| m.geometry.clone())
        .collect();
    let land_union = if land_geoms.is_empty() {
        None
    } else {
        k.union_all(&land_geoms)?
            .map(|u| k.overlay(&u, &d.outline, atlas_map::spatial::Overlay::Intersection))
            .transpose()?
            .flatten()
            .and_then(atlas_map::regions::polygon)
    };
    let detail = terrain.detail();
    let inputs = LanguageInputs {
        kernel: k,
        frame: terrain.frame,
        wrap: terrain.coordinates().width(),
        outline: &d.outline,
        land: land_union.as_ref(),
        detail: Some(&detail),
        lineage,
        seed,
        sample: &|p| (d.sample)(p),
        water: up.get()?,
    };
    Ok(Outcome::Families(LanguageFamilies::spread(
        &inputs,
        &stage.controls::<LanguageFamilies>()?,
    )?))
}

pub(super) fn craft(
    k: &dyn SpatialKernel,
    stage: &Stage<'_>,
    g: &Geology,
    up: &Upstream<'_>,
    seed: u64,
    lineage: Lineage,
) -> Result<Outcome, String> {
    let id = up.owner();
    let terrain = g.terrain_before(k, Some(id))?;
    let climate = physical::station_climate(up)?;
    let mut presence_sets = vec![terrain
        .forms
        .volcanics
        .presences(crate::resolution::FamilyKey::Volcanics)?];
    for (_, prod) in crate::crafts::Magic::read(up)?.crafts() {
        presence_sets.push(
            prod.loci
                .presences(crate::resolution::FamilyKey::MagicLoci)?,
        );
        presence_sets.push(
            prod.meeting_subjects
                .presences(crate::resolution::FamilyKey::CraftMeetings)?,
        );
    }
    let mut d = Domain::new(k, &terrain, stage.settings, lineage, &climate)?;
    d.presences = std::rc::Rc::new(crate::resolution::Presences::gather(presence_sets));
    let ground = Ground::of_terrain(&d, &terrain, seed)?;
    macro_rules! run {
        ($variant:ident, $ty:ty) => {{
            let c = stage.controls::<$ty>()?;
            c.validate()?;
            let parent = stage.parent.and_then(<$ty>::get).map(|p| &p.0);
            Outcome::$variant(<$ty>::from(crafts::realize(
                &ground, &terrain, up, &c, parent,
            )?))
        }};
    }
    Ok(match id {
        FireCraft::ID => run!(Fire, FireCraft),
        AuroraCraft::ID => run!(Aurora, AuroraCraft),
        PressureCraft::ID => run!(Pressure, PressureCraft),
        SaltCraft::ID => run!(Salt, SaltCraft),
        GreenwoodCraft::ID => run!(Greenwood, GreenwoodCraft),
        VeilCraft::ID => run!(Veil, VeilCraft),
        BarrowCraft::ID => run!(Barrows, BarrowCraft),
        HallowedCraft::ID => run!(Hallowed, HallowedCraft),
        _ => return Err(format!("{id} is not a magical craft")),
    })
}
