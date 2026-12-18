"""Project a signed, coverage-weighted contribution onto a physical grid."""

from dataclasses import dataclass, field

import numpy as np

from atlas.generation.copperhead.arrays import Field, key
from atlas.generation.copperhead.catalogues.landforms.sampling import Frame, coordinates
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.landforms import Feature
from atlas.generation.copperhead.spatial import GroundIndex
from atlas.generation.materials.rock import ROCKS

from .terrain import Patch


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
        )
        inside = f.model.coverage(frame)
        heat = f.model.thermal(frame)
        if not np.any(inside):
            return Patch(np.zeros_like(x), np.zeros_like(x), inside, heat)
        z, hard = f.model.sample(frame)
        rock = ROCKS[f.rock]
        hard = np.clip(0.72 * hard + 0.28 * rock.hardness, 0.0, 1.0)
        z = z * (0.86 + 0.28 * rock.hardness)
        return Patch(z * f.relief * inside, hard * inside, inside, heat)
