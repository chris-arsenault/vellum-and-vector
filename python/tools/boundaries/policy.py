"""The boundaries this repository keeps. Add a rule here to enforce it."""

import re
from typing import Final

from tools.boundaries.rules import Independent, Rule, Unsaid, Unused

GENERATION: Final = "atlas.generation"
GIS: Final = "atlas.gis"
HOSTS: Final = "atlas.hosts"
MAPS: Final = "atlas.maps"

RULES: Final[tuple[Rule, ...]] = (
    Independent(
        id="maps-stand-alone",
        because="Descriptions of a published map are shared by storage and generation.",
        instead="Keep the description in atlas.maps and the work on it in the package that does it.",
        packages=(MAPS,),
        of=(GIS, GENERATION, HOSTS),
    ),
    Independent(
        id="storage-without-generation",
        because="Maps are viewed, edited and exported where no generator is installed.",
        instead="Take what is needed as an argument, described by a type of atlas.maps.",
        packages=(GIS,),
        of=(GENERATION, HOSTS),
    ),
    Independent(
        id="generation-through-ports",
        because="Generation runs against any store a host supplies.",
        instead="Use the protocols of atlas.generation.ports, and let the host pass the store.",
        packages=(GENERATION,),
        of=(GIS, HOSTS),
    ),
    Unused(
        id="chance-from-atlas",
        because="A world is drawn again from its seed, so every draw has to come from it.",
        instead="Draw through the atlas-chance bindings of atlas_native.",
        packages=(GENERATION,),
        names=frozenset({"random", "secrets", "urandom"}),
    ),
    Unused(
        id="products-not-pictures",
        because="Published rasters are outputs. Generation reads its own products.",
        instead="Read the native product or the retained checkpoint.",
        packages=(GENERATION,),
        names=frozenset({"inspection", "raster_samples"}),
    ),
    Unused(
        id="no-lab-in-package",
        because="The noise lab is for experiments and is not shipped.",
        instead="Move what has proved useful into the package.",
        packages=("atlas",),
        names=frozenset({"noise_lab"}),
    ),
    Unused(
        id="validated-models",
        because="model_construct builds a model without checking its values.",
        instead="Call the model, or model_validate for outside data.",
        names=frozenset({"model_construct", "construct"}),
    ),
    Unsaid(
        id="no-inline-overrides",
        because="A comment that silences a checker hides the finding from everyone after.",
        instead="Fix the code the finding names.",
        pattern=re.compile(
            r"#\s*(?:pyright\s*:|type:\s*ignore|(?:ruff:\s*)?noqa\b)", re.IGNORECASE
        ),
    ),
)
