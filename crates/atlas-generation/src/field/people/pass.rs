//! One pass of the people's steps. The pass opens a working set the steps share: the going
//! between cells, the land each cell reaches and what the steps before left. Trade,
//! provisioning, births and deaths, movement, building and upkeep each run on it, and the
//! pass closes.
use super::{facts::Facts, feed, gather, goods, land, questions::Questions, work::Work};
use crate::{
    execution::{Command, CommandKind, Query},
    field::Field,
    human::operations,
    storage::ReadBand,
};
use std::{cell::RefCell, io, rc::Rc};

pub type Shared = Rc<RefCell<Work>>;

/// What opens a pass: how the people of the era live, what the parent map's market and
/// captured settlements give a refined map, and what a City's own steps last left.
#[derive(Clone)]
pub struct Opening {
    pub facts: Facts,
    pub parent: crate::field::refinement::people::Parent,
    pub city: Option<Rc<super::growth::Guidance>>,
}

/// The working set of the pass that is open.
pub(super) fn shared(field: &Field) -> io::Result<Shared> {
    field
        .people_pass
        .clone()
        .ok_or_else(|| io::Error::other("A step of the people's pass ran before the pass opened"))
}

pub struct Operations {
    pub open: Command<Field, Opening>,
    pub close: Command<Field>,
    pub trade: Command<Field, goods::TradeStrategy>,
    pub feed: Command<Field, feed::Provision>,
    pub grow: Command<Field, land::Demography>,
    pub gather: Command<Field, gather::Placement>,
    pub harden: Command<Field, land::Capital>,
    pub maintenance: Command<Field, land::Capital>,
}

impl Operations {
    pub fn new(
        questions: Rc<Questions>,
        owner: Rc<operations::Operations<Field>>,
        rivers: Query<Field, ReadBand<u32>>,
    ) -> Self {
        let land = land::Operations::new(questions.clone(), owner.clone());
        let opening = questions.clone();
        Self {
            open: Command::with_inputs(
                "human.land.open",
                CommandKind::Event,
                vec![],
                move |scope, input: &Opening| {
                    let mut opened =
                        Work::open(scope, input.facts, &opening, &rivers, input.city.as_deref())?;
                    opened.city = input.city.clone();
                    opened.outside_market = input.parent.market;
                    opened.connections = input.parent.connections.clone();
                    opened.markets = input.parent.markets.clone();
                    opened.land.retain();
                    opened.imports.retain();
                    opened.held.retain();
                    opened.going.passed.retain();
                    scope.state_mut().people_pass = Some(Rc::new(RefCell::new(opened)));
                    Ok(())
                },
            ),
            close: Command::with_inputs(
                "human.land.close",
                CommandKind::Event,
                vec![],
                |scope, _| {
                    scope.state_mut().people_pass = None;
                    Ok(())
                },
            ),
            trade: goods::operation(owner.clone()),
            feed: feed::operation(questions.clone(), owner.clone()),
            gather: gather::operation(questions, owner),
            grow: land.grow,
            harden: land.harden,
            maintenance: land.maintenance,
        }
    }
}
