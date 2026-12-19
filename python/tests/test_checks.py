from pathlib import Path
from subprocess import run

from tools.boundaries import violations


def test_guardrails() -> None:
    for source in [
        "import atlas.generation",
        "from atlas.hosts import application",
        "from ..generation import terrain",
        "from docs.design import noise_lab",
        "Model.model_construct()",
        "x = 1  # pyright: ignore",
        "# noqa",
    ]:
        assert list(violations(Path("src/atlas/gis/library.py"), source))


def test_generation_draws_come_from_atlas_chance() -> None:
    path = Path("src/atlas/generation/geography.py")
    for source in [
        "import random as draws",
        "from secrets import randbelow",
        "from os import urandom",
        "import os as system; system.urandom(8)",
        "import numpy as np; np.random.default_rng(42)",
    ]:
        assert list(violations(path, source))
    assert not list(violations(path, "from atlas_native import process_seeds"))


def test_generation_cannot_inspect_published_pixels() -> None:
    path = Path("src/atlas/generation/publication.py")
    for source in [
        "from atlas.gis.inspection import readings",
        "from atlas.gis import inspection as viewer",
        "from atlas_native import raster_samples as sample",
        "import atlas_native as native; native.raster_samples(1, read, points)",
    ]:
        assert list(violations(path, source))
        assert not list(violations(Path("src/atlas/gis/inspection.py"), source))


def test_negative_type_cases(tmp_path: Path) -> None:
    (tmp_path / "native.pyi").write_text("def grid(values): ...\n")
    source = tmp_path / "bad.py"
    source.write_text("""
import native
from atlas.contracts import MapRef
from atlas.gis.description import Layers, Open

def swapped(r:MapRef)->MapRef:
    return MapRef(map_id=r.revision, revision=r.map_id)

def incomplete(r:Open|Layers)->None:
    match r.method:
        case 'open': print(r.args)

def unsafe()->None:
    print(native.grid([]))
""")
    result = run(
        ["pyright", "--project", ".", str(source)], capture_output=True, text=True, check=False
    )
    assert result.returncode == 1, result.stdout
    for diagnostic in ("reportArgumentType", "reportMatchNotExhaustive", "reportUnknown"):
        assert diagnostic in result.stdout, result.stdout


def test_disallow_any_and_cast(tmp_path: Path) -> None:
    source = tmp_path / "dynamic.py"
    source.write_text(
        "from typing import Any, cast\ndef leak(value: Any) -> int:\n    return cast(int,value)\n"
    )
    result = run(
        ["ruff", "check", "--config", "pyproject.toml", str(source)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 1
    assert "TID251" in result.stdout
    assert "ANN401" in result.stdout


def test_strict_ruff_clean_code_and_encapsulation_rules(tmp_path: Path) -> None:
    source = tmp_path / "dirty.py"
    source.write_text(
        """from ..parent import item


class Box:
    def __init__(self) -> None:
        self._secret = 1


def bad(a: int, b: int, c: int, d: int, e: int, flag: bool) -> int:
    box = Box()
    total = box._secret + int(bool(item))
    if a > 0:
        total += 1
    if b > 0:
        total += 1
    if c > 0:
        total += 1
    if d > 0:
        total += 1
    if e > 0:
        total += 1
    if flag:
        total += 1
    if a > b:
        total += 1
    if b > c:
        total += 1
    if c > d:
        total += 1
    if d > e:
        total += 1
    if e > a:
        total += 1
    return total
"""
    )
    result = run(
        ["ruff", "check", "--config", "pyproject.toml", str(source)],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 1
    for expected in ("C901", "PLR0912", "PLR0913", "FBT001", "SLF001", "TID252"):
        assert expected in result.stdout, result.stdout


def test_reject_inferred_any(tmp_path: Path) -> None:
    source = tmp_path / "leak.py"
    source.write_text("import json\ndef leak(raw: bytes) -> int:\n    return json.loads(raw)\n")
    result = run(
        ["basedpyright", "-p", "any.json", str(source)], capture_output=True, text=True, check=False
    )
    assert result.returncode == 1
    assert "reportAny" in result.stdout, result.stdout
