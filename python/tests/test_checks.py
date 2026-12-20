import os
import shutil
from pathlib import Path
from subprocess import run

from pydantic import BaseModel

REPO_ROOT = Path(__file__).resolve().parents[2]


def _tecton_bin() -> str:
    extra_path = (
        f"{Path.home() / '.local/bin'}:{Path.home() / '.cargo/bin'}:{os.environ.get('PATH', '')}"
    )
    found = shutil.which("tecton", path=extra_path)
    assert found is not None, "tecton binary not found on PATH"
    return found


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


def test_climate_cannot_read_magic(tmp_path: Path) -> None:
    shutil.copyfile(REPO_ROOT / "tecton.toml", tmp_path / "tecton.toml")
    package = tmp_path / "python/src/atlas/generation/copperhead"
    for rel_file, code in (
        (
            "catalogues/magic/fire.py",
            "from atlas.generation.copperhead.processes.climate import solve\n",
        ),
        (
            "processes/climate/__init__.py",
            "def solve(state: object) -> object:\n    return state\n",
        ),
        (
            "processes/climate/direct.py",
            "from atlas.generation.copperhead.catalogues.magic.fire import warming_c\n",
        ),
        (
            "processes/climate/provider.py",
            "from atlas.generation.copperhead.catalogues.magic.fields import Pressure as Force\n",
        ),
    ):
        target = package / rel_file
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(code)

    result = run(
        [_tecton_bin(), "--root", str(tmp_path), "check", "--json"],
        capture_output=True,
        text=True,
        check=False,
    )

    class _Violation(BaseModel):
        file: str
        rule_id: str

    class _Report(BaseModel):
        violations: list[_Violation]

    violations = _Report.model_validate_json(result.stdout).violations
    for suffix, rule_id in (
        ("direct.py", "ARCH-DEP"),
        ("direct.py", "ARCH-CLIMATE-INPUTS"),
        ("fire.py", "ARCH-DEP"),
        ("provider.py", "ARCH-CLIMATE-INPUTS"),
    ):
        assert any(v.file.endswith(suffix) and v.rule_id == rule_id for v in violations), (
            f"missing {rule_id} for {suffix}: {violations}"
        )
    assert not any(
        v.file.endswith("__init__.py") and v.rule_id in {"ARCH-CLIMATE-INPUTS", "ARCH-DEP"}
        for v in violations
    )


def test_changed_check_catches_magic_read_inside_a_new_package(tmp_path: Path) -> None:
    run(["git", "init", "--quiet"], cwd=tmp_path, check=True)
    shutil.copyfile(REPO_ROOT / "tecton.toml", tmp_path / "tecton.toml")
    package = tmp_path / "python/src/atlas/generation/copperhead/processes/climate/new"
    package.mkdir(parents=True, exist_ok=True)
    (package / "consumer.py").write_text(
        "from atlas.generation.copperhead.catalogues.magic.fire import warming_c\n"
    )
    result = run(
        [_tecton_bin(), "--root", str(tmp_path), "check", "--changed", "--json"],
        capture_output=True,
        text=True,
        check=False,
    )
    assert "ARCH-CLIMATE-INPUTS" in result.stdout, result.stderr
    assert "consumer.py" in result.stdout, result.stderr
