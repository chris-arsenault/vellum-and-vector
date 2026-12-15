"""Choose geology inputs, pin unchanged seeds and invalidate downstream products."""

from typing import Annotated, Final, Literal

import atlas_native
from pydantic import Field

from atlas.contracts import Contract
from atlas.generation.manifest import Origin
from atlas.generation.processes import PROCESSES, Local, Owner, Process
from atlas.generation.requests import Landforms
from atlas.gis.queries import Bounds

GEOLOGY: Final = tuple(p for p in PROCESSES if p.stage == "Geology")
type Rolls = Annotated[list[int], Field(min_length=4, max_length=4)]
type Source = Literal["world", "regional", "local", "adopted"]


class Coast(Contract):
    kind: Literal["coast"] = "coast"


class Provinces(Contract):
    kind: Literal["provinces"] = "provinces"


type Family = Literal["orogens", "escarpments", "volcanics", "impacts"]


class Forms(Contract):
    kind: Literal["forms"] = "forms"
    reference_prominence: float
    families: list[Family]


class Relief(Contract):
    kind: Literal["relief"] = "relief"
    wavelength: float
    belt_width: float | None


type Kernel = Annotated[Coast | Provinces | Forms | Relief, Field(discriminator="kind")]


class Inputs(Contract):
    frame: Bounds
    world_frame: Bounds
    seed: int
    rolls: Rolls
    old_seed: int | None
    old_rolls: Rolls | None
    local: Local | None
    parent: dict[Owner, str] | None
    adopted_region: bool
    adopted_revision: str | None
    instructions: dict[Owner, str]
    base: dict[Owner, Origin]

    def seeds(self) -> dict[Owner, int]:
        streams = [(str(p.owner), roll) for p, roll in zip(GEOLOGY, self.rolls, strict=True)]
        draws = atlas_native.process_seeds(self.seed, b"", streams)
        seeds: dict[Owner, int] = {}
        for i, process in enumerate(GEOLOGY):
            prior = self.base.get(process.owner)
            unchanged = (
                self.old_seed == self.seed and self.old_rolls and self.old_rolls[i] == self.rolls[i]
            )
            seeds[process.owner] = prior.seed if prior and unchanged else draws[i]
        return seeds

    def origin(self, process: Process, strategy: str, seed: int) -> Origin:
        owner = process.owner
        parent = self.parent or {}
        reads = [owner]
        if owner == Owner.LANDMASS_TOPOLOGY:
            reads.extend((Owner.MAGIC_PRESSURE, Owner.MAGIC_AURORA))
        return Origin(
            owner=owner,
            producer=owner,
            strategy=strategy,
            seed=seed,
            instructions=self.instructions[owner],
            inputs=[parent[key] for key in reads if key in parent],
            change="Whole",
            base=None,
            cause=self.adopted_revision if owner == Owner.LANDMASS_TOPOLOGY else None,
        )

    def kernel(self, owner: Owner) -> Kernel:
        if owner == Owner.LANDMASS_TOPOLOGY:
            return Coast()
        if owner == Owner.GEOLOGICAL_PROVINCES:
            return Provinces()
        if owner == Owner.LANDFORM_DEFINITIONS:
            return Forms(
                reference_prominence=4.0 if self.local else Landforms().prominence,
                families=["orogens", "escarpments", "volcanics", "impacts"],
            )
        if owner != Owner.ELEVATION:
            raise ValueError(f"Unknown geology owner {owner}")
        # A region preserves the wavelength of the world it samples.
        west, south, east, north = self.frame if self.local else self.world_frame
        span = min(east - west, north - south)
        return Relief(
            wavelength=span * 0.55, belt_width=None if self.local else min(span * 0.045, 135000.0)
        )


class Operation(Contract):
    kernel: Kernel
    owner: Owner
    source: Source
    reads: list[Owner]
    origin: Origin


class Plan(Contract):
    inherit: list[Owner]
    operations: list[Operation]


def reusable(old: Origin | None, current: Origin) -> bool:
    return old is not None and (
        old.seed == current.seed
        and old.strategy == current.strategy
        and old.instructions == current.instructions
        and old.inputs[: len(current.inputs)] == current.inputs
    )


def select(inputs: Inputs) -> Plan:
    if inputs.local and inputs.parent is None:
        raise ValueError("Local geology needs an accepted parent")
    seeds = inputs.seeds()
    inherit: list[Owner] = []
    operations: list[Operation] = []
    changed: set[Owner] = set()
    ready: set[Owner] = set()
    regional = inputs.parent is not None
    for process in GEOLOGY:
        owner = process.owner
        strategy = process.strategies.choose(
            inputs.local, regional=regional or inputs.adopted_region
        )
        if not strategy:
            if not inputs.parent or owner not in inputs.parent:
                raise ValueError(f"Missing inherited geology for {owner}")
            inherit.append(owner)
        else:
            if not ready.issuperset(process.reads):
                raise ValueError("A stage input is missing or cyclic")
            origin = inputs.origin(process, strategy, seeds[owner])
            if not changed.isdisjoint(process.reads) or not reusable(
                inputs.base.get(owner), origin
            ):
                source: Source = "local" if inputs.local else ("regional" if regional else "world")
                if owner == Owner.LANDMASS_TOPOLOGY and inputs.adopted_revision:
                    source = "adopted"
                operations.append(
                    Operation(
                        kernel=inputs.kernel(owner),
                        owner=owner,
                        source=source,
                        reads=list(process.reads),
                        origin=origin,
                    )
                )
                changed.add(owner)
        ready.add(owner)
    return Plan(inherit=inherit, operations=operations)
