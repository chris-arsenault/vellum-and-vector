"""Plan ordered process batches over opaque, lazily loaded native products."""

from typing import Annotated, Final, Literal
from uuid import UUID

import atlas_native
from pydantic import Field

from atlas.contracts import Contract
from atlas.generation.controls import MODELS, Craft, MagicSources
from atlas.generation.manifest import Origin
from atlas.generation.processes import PROCESSES, Local, Owner, Process
from atlas.generation.schedule import Schedule
from atlas.gis.database import Record

LATER: Final = tuple(p for p in PROCESSES if p.stage != "Geology")
WEATHER: Final = {Owner.WIND, Owner.OCEAN_CIRCULATION, Owner.TEMPERATURE, Owner.MOISTURE}


class Setting(Contract):
    roll: Annotated[int, Field(ge=0, lt=2**32)] = 0
    controls: Record | None = None


class Child(Contract):
    processes: dict[Owner, Setting]


def inherit(parent: Child) -> Child:
    """Source abundance and craft reach cross boundaries. Local requests and pins do not."""
    child: dict[Owner, Setting] = {}
    for owner, setting in parent.processes.items():
        if setting.controls is None:
            continue
        if owner == Owner.MAGIC_SOURCES:
            sources = MagicSources.model_validate(setting.controls)
            child[owner] = Setting(
                controls=sources.model_copy(update={"requests": [], "pins": []}).model_dump(
                    mode="json"
                )
            )
        elif MODELS.get(owner) is Craft:
            craft = Craft.model_validate(setting.controls)
            child[owner] = Setting(
                controls=Craft(strength=craft.strength, extent=craft.extent).model_dump(mode="json")
            )
    return Child(processes=child)


class Edit(Contract):
    owner: Owner
    controls: Record

    def canonical(self) -> Setting:
        if self.owner not in MODELS:
            raise ValueError("Select a process after geology")
        return Setting(
            controls=MODELS[self.owner].model_validate(self.controls).model_dump(mode="json")
        )


class Inputs(Child):
    seed: int
    area: UUID
    local: Local | None
    district: bool
    through: int = Field(ge=0)
    adopted_region: bool
    parent: dict[Owner, str] | None
    instructions: dict[Owner, str]


class Keep(Contract):
    kind: Literal["inherit"] = "inherit"
    owner: Owner


class Withdraw(Contract):
    kind: Literal["withdraw"] = "withdraw"
    owner: Owner


class Run(Contract):
    kind: Literal["run"] = "run"
    owner: Owner
    origin: Origin
    reads: list[Owner]
    controls: Record
    worked_ground: bool
    load_geology: bool


type Operation = Annotated[Keep | Withdraw | Run, Field(discriminator="kind")]


class Plan(Contract):
    operations: list[Operation]


def realize(data: Inputs, process: Process, strategy: str, seed: int) -> Run:
    owner = process.owner
    parent = data.parent or {}
    sources = [owner]
    if owner == Owner.SURFACE_COVER and data.local:
        sources.append(Owner.PRODUCTIVE_LAND)
    controls = data.processes.get(owner, Setting()).controls
    model = MODELS[owner].model_validate(controls if controls is not None else {})
    origin = Origin(
        owner=owner,
        producer=owner,
        strategy=strategy,
        seed=seed,
        instructions=data.instructions[owner],
        inputs=[parent[key] for key in sources if key in parent],
        change="Whole",
        base=None,
        cause=None,
    )
    return Run(
        owner=owner,
        origin=origin,
        reads=list(process.reads),
        controls=model.model_dump(mode="json"),
        worked_ground=process.on_worked_ground,
        load_geology=owner in WEATHER,
    )


def select(data: Inputs) -> Plan:
    schedule = Schedule.build(
        data.local,
        None if data.parent is None else set(data.parent),
        adopted_region=data.adopted_region,
    )
    active = {owner for group in schedule.groups[: data.through] for owner in group.owners}
    streams = [(str(p.owner), data.processes.get(p.owner, Setting()).roll) for p in LATER]
    seeds = atlas_native.process_seeds(data.seed, data.area.bytes, streams)
    operations: list[Operation] = []
    for process, seed in zip(LATER, seeds, strict=True):
        owner = process.owner
        strategy = process.strategies.choose(
            data.local, regional=schedule.regional, district=data.district
        )
        if strategy is None:
            if data.parent is not None and owner in data.parent:
                operations.append(Keep(owner=owner))
        elif owner not in active:
            operations.append(Withdraw(owner=owner))
        else:
            operations.append(realize(data, process, strategy, seed))
    return Plan(operations=operations)
