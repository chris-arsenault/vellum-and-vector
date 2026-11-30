use super::{
    contract::{stage, Absent, Condition, Contract, EffectTime, Place, Scope, Source, Strategy},
    land::mix,
    travel::length,
    work::working,
};
use crate::{
    execution::{Command, CommandKind},
    field::{shared::Scalar as S, Field},
    human::{
        catalogue::{self, LayerMode},
        operations::{self, Wear},
    },
    rock::ground::GroundField,
    scale::{LengthUnit, MapScale},
    storage::{Band, ReadBand},
};
use std::{io, rc::Rc};

#[derive(Clone, Copy)]
pub enum HazardStart {
    WatchedGround,
}
impl Source for HazardStart {
    type Value = [ReadBand<f64>; 3];
}

pub type HazardEvent = Strategy<(), HazardStart>;

/// Bury, expose and damage settled ground during world history.
pub const MEET_GROUND: Contract<(), HazardStart> = Contract {
    id: "human.land.meet",
    strategies: &[Strategy {
        name: "hazard-event",
        runs: &[Scope::WORLD],
        time: EffectTime::Event,
        places: &[Place::at(stage::HISTORY_MEET, 0)],
        initial: Condition::From {
            source: HazardStart::WatchedGround,
            absent: Absent::Empty,
        },
        boundary: Condition::None,
        algorithm: (),
    }],
};

// Arconis: docs/architecture/subsystems.arconis#item=pp_meet — records land that drowned, buried, scoured or struck people.
pub struct Seen {
    laid: Band<f64>,
    stripped: Band<f64>,
    struck: Band<f64>,
}
impl Seen {
    pub(crate) fn checkpoint(
        &mut self,
        archive: &mut crate::checkpoint::Archive<'_>,
    ) -> io::Result<()> {
        archive.band("laid", &mut self.laid)?;
        archive.band("stripped", &mut self.stripped)?;
        archive.band("struck", &mut self.struck)
    }
    pub(crate) fn new(field: &Field) -> Self {
        let kept = || field.coverage.borrow_mut().allocate(0.0);
        Self {
            laid: kept(),
            stripped: kept(),
            struck: kept(),
        }
    }
    fn look(&mut self, field: &Field) -> io::Result<()> {
        for cell in 0..field.mesh.len() {
            let [laid, stripped, struck] = metres(field, cell)?;
            self.laid.set(cell, laid)?;
            self.stripped.set(cell, stripped)?;
            self.struck.set(cell, struck)?;
        }
        Ok(())
    }
}
fn metres(field: &Field, cell: usize) -> io::Result<[f64; 3]> {
    let read = |name| field.shared.scalar(name).get(cell);
    Ok([
        MapScale::metres(
            field
                .ground()
                .view(GroundField::CumulativeDeposition)
                .get(cell)?
                + read(S::CumulativeGlacialDeposition)?
                + read(S::VolcanicConstructionHistory)?
                + read(S::ImpactEjectaThickness)?,
            LengthUnit::Native,
        ),
        MapScale::metres(
            read(S::CumulativeGlacialErosion)? + read(S::CumulativeCoastalErosion)?,
            LengthUnit::Native,
        ),
        MapScale::metres(read(S::ImpactExcavation)?, LengthUnit::Native),
    ])
}
fn look(field: &mut Field) -> io::Result<()> {
    let mut seen = field
        .human_land_seen
        .take()
        .unwrap_or_else(|| Seen::new(field));
    seen.look(field)?;
    field.human_land_seen = Some(seen);
    Ok(())
}
/// What an epoch or era did to settled ground: burial, exposure, scour and strikes since the
/// ground was last seen. The step keeps the reference it compares against and takes it
/// again when it is done.
pub fn meet(owner: Rc<operations::Operations<Field>>) -> Command<Field, HazardEvent> {
    {
        {
            Command::with_inputs(
                MEET_GROUND.id,
                CommandKind::Event,
                vec![],
                move |context, strategy: &HazardEvent| {
                    let field = context.state();
                    let watched = strategy.initial.bind(|HazardStart::WatchedGround| {
                        Ok(field.human_land_seen.as_ref().map(|seen| {
                            [
                                seen.laid.read_only(),
                                seen.stripped.read_only(),
                                seen.struck.read_only(),
                            ]
                        }))
                    })?;
                    let mut covered = working(field);
                    let mut bared = working(field);
                    let mut wrecked = working(field);
                    let mut scoured = working(field);
                    let thick = length(field, 0.00025)?;
                    let since =
                        |now: f64, before: f64| 1.0 - (-(now - before).max(0.0) / 3.0).exp();
                    for cell in 0..field.mesh.len() {
                        let under = field.water().column.kind.get(cell)? != 0;
                        scoured.set(
                            cell,
                            field.shared.scalar(S::IceThickness).get(cell)? / thick,
                        )?;
                        covered.set(cell, f64::from(under))?;
                        if let Some([before_laid, before_stripped, before_struck]) = &watched {
                            let [laid, stripped, struck] = metres(field, cell)?;
                            if !under {
                                covered.set(cell, since(laid, before_laid.get(cell)?))?;
                            }
                            bared.set(cell, since(stripped, before_stripped.get(cell)?))?;
                            wrecked.set(cell, (struck - before_struck.get(cell)?).max(0.0))?;
                        }
                    }
                    let mut striking = [0.0; 7];
                    striking[LayerMode::Shake as usize] = 0.5;
                    striking[LayerMode::Burn as usize] = 0.5;
                    context.run(
                        &owner.wear,
                        &Wear {
                            mix: catalogue::compile(striking),
                            intensity: wrecked.read_only(),
                        },
                    )?;
                    context.run(
                        &owner.wear,
                        &Wear {
                            mix: mix(LayerMode::Scour),
                            intensity: scoured.read_only(),
                        },
                    )?;
                    context.run(&owner.bury, &covered.read_only())?;
                    context.run(&owner.reexpose, &bared.read_only())?;
                    // The first time the ground is met it has no earlier look, so nothing
                    // of its older history is read as new.
                    Ok(look(context.state_mut())?)
                },
            )
        }
    }
}
