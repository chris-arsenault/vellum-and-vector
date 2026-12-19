"""One Python file as the rules read it: where it sits, what it uses and what it remarks."""

import ast
import io
import tokenize
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path


@dataclass(frozen=True)
class Use:
    """A module, name or attribute the file reaches for, by its full dotted name."""

    name: str
    line: int

    @property
    def parts(self) -> frozenset[str]:
        return frozenset(self.name.split("."))

    def within(self, package: str) -> bool:
        return self.name == package or self.name.startswith(package + ".")


@dataclass(frozen=True)
class Comment:
    text: str
    line: int


@dataclass(frozen=True)
class Source:
    path: Path
    text: str

    @cached_property
    def module(self) -> str:
        """The dotted name it is imported by, for a file of the shipped package."""
        parts = self.path.with_suffix("").parts
        if "src" not in parts:
            return ""
        inside = parts[len(parts) - parts[::-1].index("src") :]
        return ".".join(inside[:-1] if inside[-1] == "__init__" else inside)

    def line(self, number: int) -> str:
        return self.text.splitlines()[number - 1].strip()

    @cached_property
    def tree(self) -> ast.Module:
        return ast.parse(self.text, str(self.path))

    @cached_property
    def imports(self) -> tuple[Use, ...]:
        found: list[Use] = []
        for node in ast.walk(self.tree):
            if isinstance(node, ast.Import):
                found.extend(Use(item.name, node.lineno) for item in node.names)
            elif isinstance(node, ast.ImportFrom):
                origin = self.origin(node)
                found.extend(
                    Use(f"{origin}.{item.name}" if origin else item.name, node.lineno)
                    for item in node.names
                )
        return tuple(found)

    def origin(self, node: ast.ImportFrom) -> str:
        """The package a `from` import names, with leading dots resolved."""
        if not node.level:
            return node.module or ""
        parts = self.module.split(".")
        if self.path.name == "__init__.py":
            parts.append("")
        return ".".join([*parts[: -node.level], *([node.module] if node.module else [])])

    @cached_property
    def attributes(self) -> tuple[Use, ...]:
        return tuple(
            Use(node.attr, node.lineno)
            for node in ast.walk(self.tree)
            if isinstance(node, ast.Attribute)
        )

    @cached_property
    def comments(self) -> tuple[Comment, ...]:
        tokens = tokenize.generate_tokens(io.StringIO(self.text).readline)
        return tuple(
            Comment(token.string, token.start[0])
            for token in tokens
            if token.type == tokenize.COMMENT
        )
