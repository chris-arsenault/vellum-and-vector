"""The kinds of rule a policy can state. A new kind subclasses Rule and says where it is broken."""

import re
from abc import ABC, abstractmethod
from collections.abc import Iterator
from dataclasses import dataclass
from typing import override

from tools.boundaries.source import Source


@dataclass(frozen=True)
class Breach:
    """One place a rule is broken, and what broke it."""

    line: int
    culprit: str


@dataclass(frozen=True, kw_only=True)
class Rule(ABC):
    id: str
    because: str
    instead: str
    # The packages it governs. An empty list governs every file, tests and tools included.
    packages: tuple[str, ...] = ()

    def governs(self, source: Source) -> bool:
        return not self.packages or any(
            f"{source.module}.".startswith(f"{package}.") for package in self.packages
        )

    def check(self, source: Source) -> list[Breach]:
        """Each culprit once a line, in reading order."""
        if not self.governs(source):
            return []
        return sorted(set(self.breaches(source)), key=lambda breach: (breach.line, breach.culprit))

    @abstractmethod
    def breaches(self, source: Source) -> Iterator[Breach]: ...


@dataclass(frozen=True, kw_only=True)
class Independent(Rule):
    """The governed packages import nothing from these others."""

    of: tuple[str, ...]

    @override
    def breaches(self, source: Source) -> Iterator[Breach]:
        for use in source.imports:
            if any(use.within(package) for package in self.of):
                yield Breach(use.line, use.name)


@dataclass(frozen=True, kw_only=True)
class Unused(Rule):
    """These names appear neither in an import, at any depth, nor as an attribute."""

    names: frozenset[str]

    @override
    def breaches(self, source: Source) -> Iterator[Breach]:
        for use in (*source.imports, *source.attributes):
            if use.parts & self.names:
                yield Breach(use.line, use.name)


@dataclass(frozen=True, kw_only=True)
class Unsaid(Rule):
    """No comment matches this pattern."""

    pattern: re.Pattern[str]

    @override
    def breaches(self, source: Source) -> Iterator[Breach]:
        for comment in source.comments:
            if self.pattern.search(comment.text):
                yield Breach(comment.line, comment.text)
