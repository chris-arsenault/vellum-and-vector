//! Runs the processes that work on the drainage station lattice of the ground as
//! everything before them left it: the language families and the magical crafts.
use super::*;
use crate::{
    crafts::{self, Ground},
    hydrology::{Domain, Mesh},
};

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
    let m = Mesh::sample(&d, seed)?;
    let ground = Ground { d: &d, m: &m, seed };
    Ok(Outcome::Families(LanguageFamilies::spread(
        &ground,
        up.get()?,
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
    let d = Domain::new(k, &terrain, stage.settings, lineage, &climate)?;
    let m = Mesh::sample(&d, seed)?;
    let ground = Ground { d: &d, m: &m, seed };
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
