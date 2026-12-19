"""Check files against a policy and say what is wrong, why it matters and what to do."""

from collections.abc import Iterable
from dataclasses import dataclass
from pathlib import Path
from typing import override

from tools.boundaries.rules import Breach, Rule
from tools.boundaries.source import Source


@dataclass(frozen=True)
class Finding:
    source: Source
    breach: Breach

    @override
    def __str__(self) -> str:
        line = self.breach.line
        return f"  {self.source.path}:{line}: {self.breach.culprit}\n      {self.source.line(line)}"


@dataclass(frozen=True)
class Report:
    files: int
    findings: dict[Rule, list[Finding]]

    @classmethod
    def of(cls, sources: Iterable[Source], rules: Iterable[Rule]) -> "Report":
        checked = list(sources)
        found = {
            rule: [Finding(source, breach) for source in checked for breach in rule.check(source)]
            for rule in rules
        }
        return cls(len(checked), {rule: rows for rule, rows in found.items() if rows})

    @override
    def __str__(self) -> str:
        files = "1 file" if self.files == 1 else f"{self.files} files"
        if not self.findings:
            return f"boundaries: OK ({files})"
        sections = [
            "\n".join([describe(rule), *map(str, rows)]) for rule, rows in self.findings.items()
        ]
        count = sum(map(len, self.findings.values()))
        broken = ", ".join(rule.id for rule in self.findings)
        total = f"boundaries: {count} found in {files} ({broken})"
        return "\n\n".join([*sections, total])


def describe(rule: Rule) -> str:
    governed = ", ".join(rule.packages) or "every file"
    return f"{rule.id} ({governed})\n  Why: {rule.because}\n  Instead: {rule.instead}"


def collect(roots: Iterable[Path]) -> list[Source]:
    """Every Python file below the roots. A root with none is a mistake in the call."""
    sources: list[Source] = []
    for root in roots:
        paths = [root] if root.is_file() else sorted(root.rglob("*.py*"))
        files = [path for path in paths if path.suffix in {".py", ".pyi"}]
        if not files:
            raise ValueError(f"No Python files at {root}")
        sources.extend(Source(path, path.read_text()) for path in files)
    return sources
