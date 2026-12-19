"""Choose geology inputs, pin unchanged seeds and invalidate downstream products."""

from typing import Annotated, Final, Literal, Self

import atlas_native
from pydantic import Field

from atlas.contracts import Contract
from atlas.generation.manifest import Origin
from atlas.generation.processes import PROCESSES, Local, Owner, Process
from atlas.generation.requests import Landforms
from atlas.maps.geometry import Bounds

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


class GeologyFrame(Contract):
    """The ground being made and the world whose broad relief it belongs to."""

    frame: Bounds
    world_frame: Bounds
    local: Local | None

    @property
    def span(self) -> float:
        # A region preserves the wavelength of the world it samples.
        west, south, east, north = self.frame if self.local else self.world_frame
        return min(east - west, north - south)

    def forms(self) -> Forms:
        return Forms(
            reference_prominence=4.0 if self.local else Landforms().prominence,
            families=["orogens", "escarpments", "volcanics", "impacts"],
        )

    def relief(self) -> Relief:
        span = self.span
        return Relief(
            wavelength=span * 0.55,
            belt_width=None if self.local else min(span * 0.045, 135000.0),
        )

    def kernel(self, owner: Owner) -> Kernel:
        match owner:
            case Owner.LANDMASS_TOPOLOGY:
                return Coast()
            case Owner.GEOLOGICAL_PROVINCES:
                return Provinces()
            case Owner.LANDFORM_DEFINITIONS:
                return self.forms()
            case Owner.ELEVATION:
                return self.relief()
            case _:
                raise ValueError(f"Unknown geology owner {owner}")


class SeedSchedule(Contract):
    """The world seed and per-process rolls, beside those of the map being changed."""

    seed: int
    rolls: Rolls
    old_seed: int | None
    old_rolls: Rolls | None

    def unchanged(self, index: int) -> bool:
        if self.old_rolls is None or self.old_seed != self.seed:
            return False
        return self.old_rolls[index] == self.rolls[index]

    def seeds(self, base: dict[Owner, Origin]) -> dict[Owner, int]:
        """Fresh draws, except where an unchanged roll keeps the stored product's seed."""
        streams = [(str(p.owner), roll) for p, roll in zip(GEOLOGY, self.rolls, strict=True)]
        draws = atlas_native.process_seeds(self.seed, b"", streams)
        kept = {
            process.owner: base[process.owner].seed
            for index, process in enumerate(GEOLOGY)
            if process.owner in base and self.unchanged(index)
        }
        return {p.owner: draw for p, draw in zip(GEOLOGY, draws, strict=True)} | kept


class Lineage(Contract):
    """The parent products and adopted coasts this geology descends from."""

    parent: dict[Owner, str] | None
    adopted_region: bool
    adopted_revision: str | None

    @property
    def regional(self) -> bool:
        return self.parent is not None or self.adopted_region

    def adopts(self, owner: Owner) -> bool:
        return owner == Owner.LANDMASS_TOPOLOGY and bool(self.adopted_revision)

    def supplies(self, owner: Owner) -> bool:
        return self.parent is not None and owner in self.parent

    def inputs(self, owner: Owner) -> list[str]:
        reads = [owner]
        if owner == Owner.LANDMASS_TOPOLOGY:
            reads.extend((Owner.MAGIC_PRESSURE, Owner.MAGIC_AURORA))
        parent = self.parent or {}
        return [parent[key] for key in reads if key in parent]

    def source(self, owner: Owner, local: Local | None) -> Source:
        if self.adopts(owner):
            return "adopted"
        if local:
            return "local"
        return "world" if self.parent is None else "regional"

    def origin(self, owner: Owner, *, strategy: str, seed: int, instructions: str) -> Origin:
        return Origin(
            owner=owner,
            producer=owner,
            strategy=strategy,
            seed=seed,
            instructions=instructions,
            inputs=self.inputs(owner),
            change="Whole",
            base=None,
            cause=self.adopted_revision if self.adopts(owner) else None,
        )


class Controls(Contract):
    """Current author controls beside the products already made from earlier ones."""

    instructions: dict[Owner, str]
    base: dict[Owner, Origin]

    def retains(self, owner: Owner, planned: Origin) -> bool:
        stored = self.base.get(owner)
        return stored is not None and stored.satisfies(planned)


class Operation(Contract):
    kernel: Kernel
    owner: Owner
    source: Source
    reads: list[Owner]
    origin: Origin


class Plan(Contract):
    inherit: list[Owner]
    operations: list[Operation]


class Request(Contract):
    """One geology decision: where, from which draws and parent, and under which controls."""

    ground: GeologyFrame
    draws: SeedSchedule
    lineage: Lineage
    controls: Controls

    @classmethod
    def decode(cls, payload: str) -> Self:
        """The native planner sends one flat record. Each part reads its own fields."""
        return cls(
            ground=GeologyFrame.model_validate_json(payload, extra="ignore"),
            draws=SeedSchedule.model_validate_json(payload, extra="ignore"),
            lineage=Lineage.model_validate_json(payload, extra="ignore"),
            controls=Controls.model_validate_json(payload, extra="ignore"),
        )

    def strategy(self, process: Process) -> str | None:
        """None means the accepted parent's product is inherited."""
        chosen = process.strategies.choose(self.ground.local, regional=self.lineage.regional)
        if chosen is None and not self.lineage.supplies(process.owner):
            raise ValueError(f"Missing inherited geology for {process.owner}")
        return chosen

    def operation(self, process: Process, strategy: str, seed: int) -> Operation:
        owner = process.owner
        return Operation(
            kernel=self.ground.kernel(owner),
            owner=owner,
            source=self.lineage.source(owner, self.ground.local),
            reads=list(process.reads),
            origin=self.lineage.origin(
                owner,
                strategy=strategy,
                seed=seed,
                instructions=self.controls.instructions[owner],
            ),
        )

    def plan(self) -> Plan:
        if self.ground.local and self.lineage.parent is None:
            raise ValueError("Local geology needs an accepted parent")
        seeds = self.draws.seeds(self.controls.base)
        inherit: list[Owner] = []
        operations: dict[Owner, Operation] = {}
        for process in GEOLOGY:
            owner = process.owner
            strategy = self.strategy(process)
            if strategy is None:
                inherit.append(owner)
                continue
            operation = self.operation(process, strategy, seeds[owner])
            stale = not operations.keys().isdisjoint(process.reads)
            if stale or not self.controls.retains(owner, operation.origin):
                operations[owner] = operation
        return Plan(inherit=inherit, operations=list(operations.values()))
