//! The orchestrator's own steps on any map, and the publication of its finished state.
use super::{unit, Listing, Owners};
use crate::{
    atlas::dispatch::{Entry, Executable, Specification},
    execution::{Command, CommandKind},
    field::projection::channels::Channel,
    processes::strategies::stage,
};
use std::collections::BTreeSet;

pub fn steps<'o>(listing: &Listing<'_>) -> Vec<Entry<Owners<'o>>> {
    let mut initialize = Specification::orchestration(
        "atlas.initialize",
        "",
        "atlas:workspace field:SedimentSupply field:FractureConductance",
        true,
    )
    .at(stage::WORLD_OPEN, 1)
    .at(stage::CHILD_OPEN, 0);
    initialize
        .contract
        .produces
        .extend(listing.carried.iter().cloned());
    vec![
        Entry::new(
            Specification::orchestration("atlas.prepare", "", "", false).at(stage::WORLD_OPEN, 0),
            |owners: &Owners<'_>| Ok(unit(&owners.world.prepare)),
        ),
        Entry::new(initialize, |owners: &Owners<'_>| {
            let physical = owners.physical.clone();
            Ok(Executable::setup(move |runtime, _| {
                physical.initialize(runtime);
                Ok(())
            }))
        }),
        Entry::new(
            Specification::orchestration("atlas.absent-physical", "atlas:workspace", "", true)
                .at(stage::WORLD_OPEN, 2),
            |owners: &Owners<'_>| Ok(unit(&owners.world.absent)),
        ),
        Entry::new(
            Specification::orchestration("atlas.begin-epoch", "atlas:workspace", "", true)
                .at(stage::EPOCH_OPEN, 0),
            |owners: &Owners<'_>| Ok(unit(&owners.world.epoch)),
        ),
        Entry::new(
            // A map with no land is refused before it runs: the check needs ground that a
            // registered process formed or the map inherited.
            Specification::orchestration(
                "atlas.validate",
                "atlas:workspace field:Elevation",
                "atlas:validated",
                true,
            )
            .at(stage::PUBLISH, -1),
            |owners: &Owners<'_>| {
                // The check is the physical owner's question; asking it is the whole step.
                let check = owners.physical.validation.projected(owners.field);
                Ok(unit(&Command::with_inputs(
                    "atlas.validate",
                    CommandKind::Event,
                    vec![check.dependency()],
                    |_, _| Ok(()),
                )))
            },
        ),
        Entry::new(
            projection(listing.physical, listing.derived).at(stage::PUBLISH, 0),
            |owners: &Owners<'_>| Ok(unit(&owners.world.project)),
        ),
        Entry::new(
            Specification::publication(
                "atlas.features",
                "atlas:validated",
                "geographicFeatures",
                false,
            )
            .at(stage::PUBLISH, 1),
            |owners: &Owners<'_>| Ok(unit(&owners.world.features)),
        ),
        Entry::new(
            Specification::publication("atlas.names", "", "atlasNames", false).at(stage::NAMES, 0),
            |owners: &Owners<'_>| Ok(unit(&owners.world.names)),
        ),
    ]
}
fn projection(physical: &[Channel], derived: &BTreeSet<String>) -> Specification {
    let has = |name| physical.iter().any(|channel| channel.name == name);
    let mut outputs = Vec::new();
    if has("Elevation") {
        outputs.push("Elevation");
    }
    if ["BedrockElevation", "RockResistance", "SedimentThickness"]
        .into_iter()
        .all(has)
    {
        outputs.push("geology");
    }
    if has("FractureConductance") {
        outputs.push("FractureConductance");
    }
    if has("FlowAccumulation") || derived.contains("FlowAccumulation") {
        outputs.push("FlowAccumulation");
    }
    Specification::publication(
        "atlas.project",
        "atlas:workspace",
        &outputs.join(" "),
        false,
    )
}
