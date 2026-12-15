"""Check constraints missing from strict Pyright and Ruff."""

import ast
import io
import re
import tokenize
from collections.abc import Iterator
from pathlib import Path

DIRECTIVE = re.compile(r"#\s*(?:pyright\s*:|type:\s*ignore|(?:ruff:\s*)?noqa\b)", re.I)


def violations(path: Path, source: str) -> Iterator[str]:
    for token in tokenize.generate_tokens(io.StringIO(source).readline):
        if token.type == tokenize.COMMENT and DIRECTIVE.search(token.string):
            yield f"{path}:{token.start[0]}: inline checker override"
    for node in ast.walk(ast.parse(source)):
        if isinstance(node, ast.Attribute) and node.attr in {"model_construct", "construct"}:
            yield f"{path}:{node.lineno}: bypassed model validation"
        if isinstance(node, ast.Import):
            modules = [item.name for item in node.names]
        elif isinstance(node, ast.ImportFrom):
            modules = [node.module or "", *(item.name for item in node.names)]
        else:
            continue
        for module in modules:
            parts = module.split(".")
            if "src" in path.parts and "noise_lab" in parts:
                yield f"{path}:{node.lineno}: experimental lab dependency"
            if "gis" in path.parts and "generation" in parts:
                yield f"{path}:{node.lineno}: GIS depends on generation"


def main() -> None:
    errors = [
        error
        for root in ("src", "tests", "tools")
        for path in Path(root).rglob("*.py*")
        if path.suffix in {".py", ".pyi"}
        for error in violations(path, path.read_text())
    ]
    if errors:
        raise SystemExit("\n".join(errors))


if __name__ == "__main__":
    main()
