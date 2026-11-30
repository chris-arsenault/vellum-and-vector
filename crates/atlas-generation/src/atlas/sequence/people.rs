use super::{peopled, physical, stage, Context, Epoch, Registry, Sequence, Values};
use crate::field::people::facts::passes_for;
use crate::{
    atlas::context::HumanEra,
    sequence::{Epoch as LoopEpoch, SequenceNode},
};
use std::io;

/// The eras that are lived after the last physical epoch, then the people the map holds.
// Arconis: docs/architecture/subsystems.arconis#item=eras — composes the human eras loop, settling people era by era.
fn people(steps: &Registry, epochs: &[Epoch], eras: &[HumanEra]) -> io::Result<Sequence> {
    let earlier = epochs.len().saturating_sub(1);
    let present = eras
        .iter()
        .filter(|era| {
            era.bound_epoch(epochs)
                .is_none_or(|bound| !epochs[..earlier].iter().any(|epoch| epoch.id == bound.id))
        })
        .collect::<Vec<_>>();
    let mut sequence = era_loop(steps, &present, |_| None)?;
    sequence.extend(steps.stage(stage::PEOPLE_PUBLISH, "", &Values::new()));
    Ok(sequence)
}
/// One loop of human eras. An era meets what its ground went through, then lives its
/// passes: longer eras live more of them, switched by a variable each era carries.
pub(super) fn era_loop(
    steps: &Registry,
    eras: &[&HumanEra],
    parent: impl Fn(&HumanEra) -> Option<String>,
) -> io::Result<Sequence> {
    let mut sequence = Vec::new();
    if !eras.is_empty() {
        for era in eras {
            era.validate().map_err(io::Error::other)?;
        }
        let none = Values::new();
        let mut body = steps.stage(stage::HISTORY_MEET, "", &none);
        let pass_count = eras.iter().map(|era| passes_for(era.years)).max().unwrap();
        for pass in 0..pass_count {
            for mut node in steps.stage(stage::SOCIETY, &format!("pass-{pass}"), &none) {
                if let SequenceNode::Process { operation, .. } = &mut node {
                    operation.when = Some(crate::recipe::Condition {
                        variable: format!("peoplePass{pass}"),
                        equals: true.into(),
                    });
                }
                body.push(node);
            }
        }
        sequence.push(SequenceNode::Epochs {
            id: "human-eras".into(),
            reset_facts: Vec::new(),
            body,
            epochs: eras
                .iter()
                .map(|era| LoopEpoch {
                    id: era.id.clone(),
                    duration: era.years,
                    parent_epoch: parent(era),
                    variables: Values::from_iter(
                        [
                            ("mobility".into(), era.mobility.into()),
                            ("politicalCapacity".into(), era.political_capacity.into()),
                        ]
                        .into_iter()
                        .chain(
                            (0..passes_for(era.years))
                                .map(|pass| (format!("peoplePass{pass}"), true.into())),
                        ),
                    ),
                })
                .collect(),
        });
    }
    Ok(sequence)
}
// Arconis: docs/architecture/subsystems.arconis#item=prep — prepares the map from settings, recipe and inputs.
pub fn configured(
    steps: &Registry,
    context: &Context<'_>,
    epochs: &[Epoch],
    eras: &[HumanEra],
) -> io::Result<Sequence> {
    let mut body = physical(steps, context, epochs, eras)?;
    if peopled(context) {
        body.extend(people(steps, epochs, eras)?);
    }
    body.extend(steps.stage(stage::NAMES, "", &Values::new()));
    Ok(body)
}
