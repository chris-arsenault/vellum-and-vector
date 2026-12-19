from pathlib import Path

import pytest

from tools.boundaries.policy import RULES
from tools.boundaries.report import Report, collect
from tools.boundaries.source import Source

GIS = "src/atlas/gis/library.py"
GENERATION = "src/atlas/generation/publication.py"
MAPS = "src/atlas/maps/layout.py"
TEST = "tests/test_library.py"


def broken(path: str, text: str) -> set[str]:
    return {rule.id for rule in Report.of([Source(Path(path), text)], RULES).findings}


@pytest.mark.parametrize(
    ("path", "text", "rule"),
    [
        (MAPS, "from atlas.gis.database import Maps", "maps-stand-alone"),
        (GIS, "import atlas.generation", "storage-without-generation"),
        (GIS, "from atlas.hosts import application", "storage-without-generation"),
        (GIS, "from atlas import hosts as servers", "storage-without-generation"),
        (GIS, "from ..generation import terrain", "storage-without-generation"),
        (GENERATION, "from atlas.gis.store import MapStore", "generation-through-ports"),
        (GENERATION, "import random as draws", "chance-from-atlas"),
        (GENERATION, "from secrets import randbelow", "chance-from-atlas"),
        (GENERATION, "from os import urandom", "chance-from-atlas"),
        (GENERATION, "import os as system; system.urandom(8)", "chance-from-atlas"),
        (GENERATION, "import numpy as np; np.random.default_rng(42)", "chance-from-atlas"),
        (GENERATION, "from atlas_native import raster_samples as s", "products-not-pictures"),
        (GENERATION, "import atlas_native as n; n.raster_samples(1)", "products-not-pictures"),
        (GENERATION, "from atlas.gis import inspection as viewer", "products-not-pictures"),
        (GIS, "from docs.design import noise_lab", "no-lab-in-package"),
        (TEST, "Model.model_construct()", "validated-models"),
        (TEST, "x = 1  # pyright: ignore", "no-inline-overrides"),
        (TEST, "# noqa", "no-inline-overrides"),
    ],
)
def test_each_boundary_is_kept(path: str, text: str, rule: str) -> None:
    assert rule in broken(path, text)


@pytest.mark.parametrize(
    ("path", "text"),
    [
        (GENERATION, "from atlas_native import process_seeds"),
        (GENERATION, "from .ports import PublishedMaps"),
        (GIS, "import random"),
        (GIS, "from atlas.gis.inspection import readings"),
        (GIS, "from .maps import hosts"),
        (TEST, "from atlas.generation import drafts"),
        (TEST, "from docs.design import noise_lab"),
    ],
)
def test_a_rule_leaves_other_packages_alone(path: str, text: str) -> None:
    assert not broken(path, text)


def test_rules_have_their_own_names() -> None:
    assert len({rule.id for rule in RULES}) == len(RULES)


def test_report_says_where_why_and_what_instead() -> None:
    source = Source(Path(GIS), "import json\nfrom atlas.generation import drafts, schedule\n")
    text = str(Report.of([source], RULES))
    rule = next(rule for rule in RULES if rule.id == "storage-without-generation")
    assert rule.because in text
    assert rule.instead in text
    assert f"{GIS}:2: atlas.generation.drafts" in text
    assert "from atlas.generation import drafts, schedule" in text
    assert "2 found in 1 file (storage-without-generation)" in text


def test_a_root_without_python_is_refused(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="No Python files"):
        collect([tmp_path])
