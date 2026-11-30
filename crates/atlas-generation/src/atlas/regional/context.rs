//! Carry what the parent knows of this ground into a refined map, once: the evidence its
//! records give of seats and works, and its rock columns.
use super::work::{command, Inputs, Operation};
use crate::{execution::CommandKind, field::refinement::columns::ParentContacts};
use std::rc::Rc;

pub(super) fn prepare(input: Rc<Inputs>) -> Operation {
    command("context", CommandKind::Initialize, move |state, _| {
        state.read_regional_evidence(&input.causes)?;
        let parent = &input.captured;
        state.prepare_regional_columns(ParentContacts {
            grid: &parent.grid,
            count: parent.grid.measures.len(),
            bedrock: &parent.bedrock,
            share: &parent.share,
            depth: &parent.depth,
        })
    })
}
