"""Signed relief on established tectonic axes and through structural basins."""

from atlas.generation.copperhead.catalogues.tectonics import Role

from .definition import Section

SECTIONS = {
    Role.TRENCH: (Section.TRENCH, -2.85, "subduction-trench"),
    Role.RIDGE: (Section.RIDGE, 1.45, "spreading-ridge"),
    Role.TRANSFORM: (Section.TRANSFORM, -0.028, None),
    Role.RIFT: (Section.RIFT, -0.021, None),
    Role.OPENING: (Section.RIFT, -0.021, None),
}
