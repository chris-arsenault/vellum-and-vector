//! The World sequence: stages and the loops of history. Which steps sit in a stage, and in
//! what order, is each step's own declaration; a process group joins the sequence when it
//! registers.
mod people;
use super::{
    context::{Epoch, HumanEra},
    dispatch::Registry,
    features::Context,
};
use crate::{
    parameters::Values,
    processes::strategies::stage,
    recipe::Sequence,
    sequence::{Epoch as LoopEpoch, SequenceNode},
};
pub use people::configured;
use std::io;

/// People take part in a map when any feature that needs them is selected.
pub(super) fn peopled(context: &Context<'_>) -> bool {
    ["human.cultures", "human.politics", "built.layout"]
        .iter()
        .any(|id| context.enabled(id))
}

// Arconis: docs/architecture/subsystems.arconis#item=init — composes the opening of a World map's workspace.
// Arconis: docs/architecture/subsystems.arconis#item=lane_epoch — composes the epoch body that repeats for every epoch.
fn physical(
    steps: &Registry,
    context: &Context<'_>,
    epochs: &[Epoch],
    eras: &[HumanEra],
) -> io::Result<Sequence> {
    let none = Values::new();
    let mut body = steps.stage(stage::WORLD_OPEN, "", &none);
    let mut epoch_body = steps.stage(stage::EPOCH_OPEN, "", &none);
    if peopled(context) {
        epoch_body.extend(steps.stage(stage::HISTORY_MEET, "", &none));
        epoch_body.extend(steps.stage(stage::SOCIETY, "", &none));
        let early = eras
            .iter()
            .filter(|era| {
                era.bound_epoch(epochs)
                    .is_some_and(|bound| epochs.last().is_some_and(|last| last.id != bound.id))
            })
            .collect::<Vec<_>>();
        epoch_body.extend(people::era_loop(steps, &early, |era| {
            era.bound_epoch(epochs).map(|e| e.id.clone())
        })?);
    }
    body.push(SequenceNode::Epochs {
        id: "physical-history".into(),
        reset_facts: Vec::new(),
        epochs: epochs
            .iter()
            .map(|epoch| LoopEpoch {
                id: epoch.id.clone(),
                duration: epoch.duration.unwrap_or(1000.0),
                parent_epoch: Some(epoch.id.clone()),
                variables: Values::from_iter([
                    ("temperature".into(), epoch.temperature.into()),
                    ("seaLevel".into(), epoch.sea_level.into()),
                    ("activity".into(), epoch.tectonics.into()),
                ]),
            })
            .collect(),
        body: epoch_body,
    });
    body.extend(steps.stage(stage::PUBLISH, "", &none));
    Ok(body)
}
