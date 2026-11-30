// Arconis: docs/architecture/subsystems.arconis#item=pp_found — founds the first people, only on an empty map.
use super::{
    building::Building,
    contract::{
        initial_layer, layer_strategy, Condition, Contract, Definition, Dispatch, EffectTime,
        MapType, Product, Rule, Scope, Strategy, Timing,
    },
    facts::*,
    questions::Questions,
    work::{habitable, working, Work},
};
use crate::{
    execution::{Command, CommandContext, CommandKind, ExecutionResult},
    field::Field,
    human::{
        catalogue::{self, LayerId, LayerMode},
        operations::{self, Lay, Wear},
        HumanField,
    },
};
use std::{cell::RefCell, rc::Rc};

pub type SharedWork = Rc<RefCell<Work>>;
pub struct WorkInput<S> {
    pub work: SharedWork,
    pub strategy: S,
}
pub type Demography = Strategy<(), LayerId>;
pub type Capital = Strategy<Investment, LayerId>;

pub(super) const FOUNDING: Dispatch<()> = Dispatch {
    id: "human.land.found",
    rules: &[
        Rule::new(MapType::WORLD, Some(())).during(Timing::Elapsed),
        Rule::new(MapType::WORLD, None).during(Timing::Present),
        Rule::new(MapType::REFINED, None),
    ],
};

pub const DEMOGRAPHY: Contract<(), LayerId> = Contract {
    id: "human.land.grow",
    effect: "Births and deaths during a historical interval",
    reads: &[
        Product::Layer(LayerId::Population),
        Product::NetFoodImports,
        Product::Question("livable"),
    ],
    writes: &[Product::Layer(LayerId::Population)],
    catalog_id: "human.land.grow",
    strategies: &[layer_strategy(
        "demography",
        (),
        EffectTime::Elapsed,
        LayerId::Population,
        Condition::None,
    )],
    definitions: &[
        Definition::algorithm("demography", Timing::Elapsed, &[Scope::WORLD]),
        Definition::provider("viability", Scope::REGIONAL),
        Definition::noop(
            "noop",
            &[Scope::STREET.because(
                "Births and deaths belong to World history; a Street map takes its people as inherited.",
            )],
        ),
    ],
};

#[derive(Clone, Copy)]
pub enum Investment {
    /// Over the years of a World history pass.
    Historical(Building),
    /// In one pass over a finer map.
    Spatial(Building),
}
pub const BUILT_GROUND: Contract<Investment, LayerId> = Contract {
    id: "human.land.harden",
    effect: "Allocate built land and investment where households and businesses use them",
    reads: &[
        Product::Layer(LayerId::Population),
        Product::Layer(LayerId::BuiltUp),
        Product::Layer(LayerId::Farmland),
        Product::Layer(LayerId::Pasture),
        Product::Question("building"),
        Product::Question("wealth"),
        Product::Question("room"),
        Product::Question("support"),
        Product::DistrictPrograms,
    ],
    writes: &[
        Product::Layer(LayerId::BuiltUp),
        Product::Layer(LayerId::Standing),
        Product::Layer(LayerId::Farmland),
        Product::Layer(LayerId::Pasture),
    ],
    catalog_id: "human.land.harden",
    strategies: &[
        layer_strategy(
            "investment",
            Investment::Historical(Building::DEFAULT),
            EffectTime::Elapsed,
            LayerId::BuiltUp,
            Condition::None,
        ),
        layer_strategy(
            "built-ground",
            Investment::Spatial(Building::DEFAULT),
            EffectTime::SpatialIteration,
            LayerId::BuiltUp,
            Condition::None,
        ),
    ],
    definitions: &[
        Definition::algorithm("investment", Timing::Elapsed, &[Scope::WORLD]),
        Definition::algorithm("built-ground", Timing::Present, Scope::REGIONAL),
        Definition::provider("built-stock", &[Scope::STREET]),
    ],
};
pub const MAINTENANCE: Contract<Investment, LayerId> = Contract {
    id: "settlement.built-maintenance",
    effect: "Keep occupied structures in repair and expose neglected stock",
    reads: &[
        Product::Layer(LayerId::Standing),
        Product::Layer(LayerId::BuiltUp),
        Product::Question("wealth"),
    ],
    writes: &[
        Product::Layer(LayerId::Standing),
        Product::Layer(LayerId::BuiltUp),
    ],
    catalog_id: "town.maintenance",
    strategies: &[
        layer_strategy(
            "historical-upkeep",
            Investment::Historical(Building::DEFAULT),
            EffectTime::Elapsed,
            LayerId::Standing,
            Condition::None,
        ),
        layer_strategy(
            "current-condition",
            Investment::Spatial(Building::DEFAULT),
            EffectTime::SpatialIteration,
            LayerId::Standing,
            Condition::None,
        ),
    ],
    definitions: &[
        Definition::algorithm("historical-upkeep", Timing::Elapsed, &[Scope::WORLD]),
        Definition::algorithm("current-condition", Timing::Present, Scope::REGIONAL),
        Definition::provider("condition-readout", &[Scope::STREET]),
    ],
};
pub struct Operations {
    pub found: Command<Field, Facts>,
    pub(crate) grow: Command<Field, WorkInput<Demography>>,
    pub(crate) harden: Command<Field, WorkInput<Capital>>,
    pub(crate) maintenance: Command<Field, WorkInput<Capital>>,
}
pub fn mix(mode: LayerMode) -> catalogue::CompiledLayerMix {
    let mut values = [0.0; 7];
    values[mode as usize] = 1.0;
    catalogue::compile(values)
}
impl Operations {
    pub fn new(questions: Rc<Questions>, owner: Rc<operations::Operations<Field>>) -> Self {
        let found_q = questions.clone();
        let found_o = owner.clone();
        let grow_q = questions.clone();
        let grow_o = owner.clone();
        let maintain_q = questions.clone();
        let maintain_o = owner.clone();
        Self {
            found: Command::with_inputs(
                FOUNDING.id,
                CommandKind::Initialize,
                vec![],
                move |context, _| found(context, &found_q, &found_o),
            ),
            grow: Command::with_inputs(
                DEMOGRAPHY.id,
                CommandKind::Elapsed,
                vec![],
                move |context, input: &WorkInput<Demography>| {
                    grow(
                        context,
                        &input.work.borrow(),
                        input.strategy,
                        &grow_q,
                        &grow_o,
                    )
                },
            ),
            harden: Command::with_inputs(
                BUILT_GROUND.id,
                CommandKind::Work,
                vec![],
                move |context, input: &WorkInput<Capital>| {
                    let work = input.work.borrow();
                    match input.strategy.algorithm {
                        Investment::Historical(building) => {
                            harden(context, &work, &questions, &owner, building)
                        }
                        Investment::Spatial(building) => {
                            let built = initial_layer(context.state(), &input.strategy)?;
                            super::building::develop(
                                context, &work, &questions, &owner, &built, building,
                            )
                        }
                    }
                },
            ),
            maintenance: Command::with_inputs(
                MAINTENANCE.id,
                CommandKind::Work,
                vec![],
                move |context, input: &WorkInput<Capital>| {
                    let work = input.work.borrow();
                    let field = context.state();
                    let strategy = input.strategy;
                    let stock = initial_layer(field, &strategy)?;
                    match strategy.algorithm {
                        Investment::Spatial(_) => {
                            redistribute_standing(
                                context,
                                &work,
                                &maintain_q,
                                &maintain_o,
                                &stock,
                            )?;
                            let harm = context.query(&maintain_q.harm)?.values();
                            let field = context.state();
                            let ruins = field.people.view(HumanField::RuinedBuiltUp);
                            let mut exposure = working(field);
                            for cell in 0..field.mesh.len() {
                                if habitable(field, cell)? {
                                    let (care, risk) =
                                        upkeep_conditions(field, cell, harm.get(cell)?)?;
                                    exposure.set(
                                        cell,
                                        (1.0 + risk)
                                            / (1.0
                                                + field.people.people(cell)?.sqrt()
                                                + field.goods_turnover(cell)?
                                                + care),
                                    )?;
                                }
                            }
                            let plan = super::gather::placement(
                                field,
                                &work,
                                &ruins,
                                &exposure,
                                |cell| Ok((1.0 - ruins.get(cell)?).max(0.0)),
                            )?;
                            context.run(&maintain_o.place_ruins, &plan)
                        }
                        Investment::Historical(_) => {
                            if !work.facts.builds {
                                return Ok(());
                            }
                            let builders = context.query(&maintain_q.building)?.values();
                            let harm = context.query(&maintain_q.harm)?.values();
                            let wealth = context.query(&maintain_q.wealth)?.values();
                            let field = context.state();
                            let built = field.people.view(HumanField::Layer(LayerId::BuiltUp));
                            let mut neglect = working(field);
                            for cell in 0..field.mesh.len() {
                                let (institutions, exposure) =
                                    upkeep_conditions(field, cell, harm.get(cell)?)?;
                                let care = field.people.people(cell)?
                                    * builders.get(cell)?
                                    * (wealth.get(cell)? + institutions);
                                let upkeep = built.get(cell)? * PEOPLE_PER_BUILT_KM2
                                    + stock.get(cell)? / catalogue::FULL_STANDING_PER_BUILT_KM2
                                        * PEOPLE_PER_BUILT_KM2;
                                if upkeep > 0.0 {
                                    neglect.set(
                                        cell,
                                        work.facts.years / BUILDING_YEARS
                                            * (1.0 + exposure - care / upkeep).max(0.0),
                                    )?;
                                }
                            }
                            context.run(
                                &maintain_o.wear,
                                &Wear {
                                    mix: mix(LayerMode::Neglect),
                                    intensity: neglect.read_only(),
                                },
                            )
                        }
                    }
                },
            ),
        }
    }
}
fn found(
    context: &mut CommandContext<'_, Field>,
    q: &Questions,
    owner: &operations::Operations<Field>,
) -> ExecutionResult<()> {
    for cell in 0..context.state().mesh.len() {
        if context.state().people.people(cell)? > 0.0 {
            return Ok(());
        }
    }
    let wild = context.query(&q.wild)?.values();
    let livable = context.query(&q.livable)?.values();
    let field = context.state();
    let mut amount = working(field);
    for cell in 0..field.mesh.len() {
        if habitable(field, cell)? {
            amount.set(cell, FOUNDERS * wild.get(cell)? * livable.get(cell)?)?;
        }
    }
    context.run(
        &owner.lay,
        &Lay {
            kind: LayerId::Population,
            amount: amount.read_only(),
        },
    )
}
fn grow(
    context: &mut CommandContext<'_, Field>,
    work: &Work,
    strategy: Demography,
    q: &Questions,
    owner: &operations::Operations<Field>,
) -> ExecutionResult<()> {
    if !work.facts.grows {
        return Ok(());
    }
    let support = context.query(&q.support)?.values();
    let harm = context.query(&q.harm)?.values();
    let livable = context.query(&q.livable)?.values();
    let field = context.state();
    let residents = initial_layer(field, &strategy)?;
    trace_refused(field, &livable)?;
    let mut born = working(field);
    let mut starved = working(field);
    let filling = (-GROWTH_RATE * work.facts.years).exp();
    let lasting = (-work.facts.years / HUNGER_YEARS).exp();
    for cell in 0..field.mesh.len() {
        let living = residents.get(cell)?;
        // Ground people cannot live on holds nobody, however well it is fed.
        let room = (support.get(cell)? + work.imports.get(cell)?) * livable.get(cell)?;
        if living <= 0.0 {
            continue;
        }
        if living < room {
            born.set(
                cell,
                room / (1.0 + (room / living - 1.0) * filling) - living,
            )?;
        } else if living > room {
            starved.set(
                cell,
                -(1.0 - (living - room) * (1.0 - lasting) / living).ln() * harm.get(cell)?,
            )?;
        }
    }
    context.run(
        &owner.lay,
        &Lay {
            kind: LayerId::Population,
            amount: born.read_only(),
        },
    )?;
    context.run(
        &owner.wear,
        &Wear {
            mix: mix(LayerMode::Starve),
            intensity: starved.read_only(),
        },
    )
}
/// The dry ground that refuses people and the people still on it, written to the server log
/// when `ATLAS_TRACE_PEOPLE` is set.
fn trace_refused(field: &Field, livable: &crate::storage::ReadBand<f64>) -> std::io::Result<()> {
    if std::env::var_os("ATLAS_TRACE_PEOPLE").is_none() {
        return Ok(());
    }
    let (mut cells, mut people) = (0, 0.0);
    for cell in 0..field.mesh.len() {
        // Ground a medium refuses outright: no one should remain on it.
        if habitable(field, cell)? && livable.get(cell)? <= 0.0 {
            cells += 1;
            people += field.people.people(cell)? * super::work::km2(field, cell);
        }
    }
    eprintln!(
        "{}",
        serde_json::json!({"event": "people.refused", "details": {
            "dryCellsRefused": cells, "peopleOnThem": people.round()}})
    );
    Ok(())
}
/// The works and wealth a built share of ground gathers toward, times what the `wealth`
/// question answers there: one for built ground alone, more where trade or anything else
/// enriches it.
fn standing_target(built: f64, wealth: f64) -> f64 {
    built.max(0.0) * catalogue::FULL_STANDING_PER_BUILT_KM2 * wealth.max(0.0)
}
fn upkeep_conditions(field: &Field, cell: usize, harm: f64) -> std::io::Result<(f64, f64)> {
    use crate::field::{poi::values::Benefit, shared::Scalar};
    let (institutions, threat) = match field.place_offers() {
        Some(offers) => (
            offers.benefit(Benefit::Rule, cell)? + offers.benefit(Benefit::Materials, cell)?,
            offers.threatened(cell)?,
        ),
        None => (0.0, 0.0),
    };
    let woods = field.shared().scalar(Scalar::TreeCover).get(cell)?.max(0.0);
    let grazing = field
        .shared()
        .scalar(Scalar::Herbivores)
        .get(cell)?
        .max(0.0);
    let exposure = super::hazards::exposure(field, cell)? + threat + woods * (1.0 + grazing);
    Ok((institutions, exposure * harm.max(0.0)))
}

/// Standing works gather on built ground in step with the crowd and trade that keep them.
fn redistribute_standing(
    context: &mut CommandContext<'_, Field>,
    work: &Work,
    questions: &Questions,
    owner: &operations::Operations<Field>,
    stock: &crate::storage::ReadBand<f64>,
) -> ExecutionResult<()> {
    let harm = context.query(&questions.harm)?.values();
    let builders = context.query(&questions.building)?.values();
    let field = context.state();
    let built = field.people.view(HumanField::Layer(LayerId::BuiltUp));
    let mut value = working(field);
    for cell in 0..field.mesh.len() {
        if !habitable(field, cell)? {
            continue;
        }
        let market = field.goods_turnover(cell)?;
        let people = field.people.people(cell)?;
        let (institutions, risk) = upkeep_conditions(field, cell, harm.get(cell)?)?;
        let condition = (builders.get(cell)? + institutions) / (1.0 + risk);
        let heads = people * (1.0 + market.ln_1p());
        value.set(cell, built.get(cell)? * heads.sqrt() * condition)?;
    }
    super::gather::distribute(context, work, owner, LayerId::Standing, stock, &value)
}
/// Take vacant ground first. Where urban demand wins over working land, the
/// same amount leaves its previous use through the human owner's conversion.
pub(super) fn occupy_land(
    context: &mut CommandContext<'_, Field>,
    owner: &operations::Operations<Field>,
    requested: &crate::storage::Band<f64>,
) -> ExecutionResult<()> {
    let field = context.state();
    let farms = field.people.view(HumanField::Layer(LayerId::Farmland));
    let grazing = field.people.view(HumanField::Layer(LayerId::Pasture));
    let mut farm = working(field);
    let mut pasture = working(field);
    for cell in 0..field.mesh.len() {
        let a = farms.get(cell)?;
        let b = grazing.get(cell)?;
        if a + b > 0. {
            let converted = (requested.get(cell)? - field.people.free_area(cell)?).clamp(0., a + b);
            farm.set(cell, converted * a / (a + b))?;
            pasture.set(cell, converted * b / (a + b))?;
        }
    }
    context.run(
        &owner.lay,
        &Lay {
            kind: LayerId::BuiltUp,
            amount: requested.read_only(),
        },
    )?;
    for (from, amount) in [(LayerId::Farmland, farm), (LayerId::Pasture, pasture)] {
        context.run(
            &owner.convert,
            &operations::Convert {
                from,
                to: LayerId::BuiltUp,
                amount: amount.read_only(),
            },
        )?;
    }
    Ok(())
}

/// World history builds as finer maps do, at the grain of its cells. The journeys before it
/// found how tightly each cell's households live from their neighbours and purse. Over the
/// years of the pass builders add a share of the ground those people still lack, on open
/// ground first and on fields as far as they give way. Ground people leave is not released
/// here: neglect wears it to ruin.
fn harden(
    context: &mut CommandContext<'_, Field>,
    work: &Work,
    q: &Questions,
    owner: &operations::Operations<Field>,
    building: Building,
) -> ExecutionResult<()> {
    if !work.facts.builds {
        return Ok(());
    }
    let builders = context.query(&q.building)?.values();
    let wealth = context.query(&q.wealth)?.values();
    let room = context.query(&q.room)?.values();
    let fed = context.query(&q.support)?.values();
    let field = context.state();
    let built = field.people.view(HumanField::Layer(LayerId::BuiltUp));
    let works = field.people.view(HumanField::Layer(LayerId::Standing));
    let mut raised = working(field);
    let settings = building.over_years(work.facts.years);
    for cell in 0..field.mesh.len() {
        if !habitable(field, cell)? {
            continue;
        }
        let change = super::building::change(
            &super::building::Ground {
                people: field.people.people(cell)?,
                built: built.get(cell)?,
                held: super::building::held(work, &room, cell)?,
                open: field.people.free_area(cell)?,
                // A cell this wide has a shelf for the few parts in a hundred its people
                // build on, whatever its mean slope.
                buildable: 1.,
                fed: fed.get(cell)?,
                builders: builders.get(cell)?,
            },
            &settings,
        );
        raised.set(cell, change.added)?;
    }
    occupy_land(context, owner, &raised)?;
    let gathering = 1.0 - (-work.facts.years / WORKS_YEARS).exp();
    for cell in 0..context.state().mesh.len() {
        raised.set(
            cell,
            (standing_target(built.get(cell)?, wealth.get(cell)?) - works.get(cell)?).max(0.0)
                * gathering,
        )?;
    }
    context.run(
        &owner.lay,
        &Lay {
            kind: LayerId::Standing,
            amount: raised.read_only(),
        },
    )
}
