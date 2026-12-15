//! Explicit kernel inputs for the Rust-only constructed maps. End-to-end planning
//! runs through Python in tools.stages and tools.drafts.
use atlas_generation_v2::{
    chance::Chance,
    geology::{Inputs, Kernel, Operation, Plan, Source},
    processes::{ProcessId, PROCESSES},
    stage::{Change, Origin},
};

pub fn fixture(inputs: Inputs) -> Result<Plan, String> {
    let mut plan = Plan {
        inherit: vec![],
        operations: vec![],
    };
    for (index, owner) in ProcessId::GEOLOGY.into_iter().enumerate() {
        let spec = PROCESSES.iter().find(|p| p.entry.key == owner).unwrap();
        let source = if inputs.local.is_some() {
            if spec.strategies.city.is_none() {
                plan.inherit.push(owner);
                continue;
            }
            Source::Local
        } else if inputs.parent.is_some() {
            Source::Regional
        } else if index == 0 && inputs.adopted_revision.is_some() {
            Source::Adopted
        } else {
            Source::World
        };
        let seed = Chance::named(inputs.seed, owner.owner())
            .nth(inputs.rolls[index] as i32)
            .seed() as u32;
        let instructions = inputs.instructions[&owner];
        if plan.operations.is_empty()
            && inputs
                .base
                .get(&owner)
                .is_some_and(|o| o.seed == u64::from(seed) && o.instructions == instructions)
        {
            continue;
        }
        let strategy = match source {
            Source::Local => spec.strategies.city,
            Source::Regional => spec.strategies.region,
            _ => spec.strategies.world,
        }
        .unwrap();
        use atlas_generation_v2::resolution::FamilyKey;
        let local = source == Source::Local;
        let span = atlas_generation_v2::spatial::span(if local {
            inputs.frame
        } else {
            inputs.world_frame
        });
        let kernel = match owner {
            ProcessId::LandmassTopology => Kernel::Coast,
            ProcessId::GeologicalProvinces => Kernel::Provinces,
            ProcessId::LandformDefinitions => Kernel::Forms {
                reference_prominence: if local { 4. } else { 2200. },
                families: vec![
                    FamilyKey::Orogens,
                    FamilyKey::Escarpments,
                    FamilyKey::Volcanics,
                    FamilyKey::Impacts,
                ],
            },
            _ => Kernel::Relief {
                wavelength: span * 0.55,
                belt_width: (!local).then_some((0.045 * span).min(135000.)),
            },
        };
        plan.operations.push(Operation {
            kernel,
            owner,
            source,
            reads: spec.reads.to_vec(),
            origin: Origin {
                owner: owner.owner().into(),
                producer: owner.owner().into(),
                seed: seed.into(),
                strategy: strategy.into(),
                instructions,
                inputs: vec![],
                base: None,
                cause: None,
                change: Change::Whole,
                notices: Default::default(),
            },
        });
    }
    Ok(plan)
}
