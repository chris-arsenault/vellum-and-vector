"""Project a signed, coverage-weighted contribution onto a physical grid."""

from dataclasses import dataclass, field, replace

import numpy as np

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.landforms.crests import UNGROWN, Crests
from atlas.generation.copperhead.catalogues.landforms.sampling import Frame, coordinates
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.patches import Patch
from atlas.generation.copperhead.products.landforms import Feature
from atlas.generation.copperhead.spatial import GroundIndex
from atlas.generation.materials.rock import ROCKS


@dataclass(frozen=True)
class Relief:
    subject: Feature
    edge: GroundIndex = field(init=False)

    def __post_init__(self) -> None:
        subject = self.subject
        if subject.domain.embedded:
            raise ValueError("Sample the host for constituent relief")
        object.__setattr__(self, "edge", GroundIndex([subject.geometry]))

    def sample(self, grid: Grid, hardening: Field | None = None) -> Patch:
        """The contribution of a landform seen for the first time."""
        patch, _ = self.develop(grid, UNGROWN, hardening)
        return patch

    def develop(
        self, grid: Grid, crests: Crests, hardening: Field | None = None
    ) -> tuple[Patch, Crests]:
        """The contribution, and the crests held once this view has refined them."""
        s = self.subject
        f = s.domain
        x, y = grid.points()
        u, v = coordinates(s, x, y)
        signed = self.edge.signed(np.column_stack((x.ravel(), y.ravel()))).reshape(x.shape)
        frame = Frame(
            s,
            key(s.id, "physical"),
            u,
            v,
            x - s.centre.x,
            y - s.centre.y,
            signed,
            grid.step,
            hardening,
            crests,
        )
        inside = f.model.coverage(frame)
        heat = f.model.thermal(frame)
        if not np.any(inside):
            return Patch(np.zeros_like(x), inside, heat), crests
        grown = f.model.crests(frame)
        z, _ = f.model.sample(replace(frame, crests=grown))
        rock = ROCKS[f.rock]
        z = z * (0.86 + 0.28 * rock.hardness)
        return Patch(z * f.relief * inside, inside, heat), grown
