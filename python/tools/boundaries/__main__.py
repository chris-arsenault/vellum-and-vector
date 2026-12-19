"""Run the policy: `python -m tools.boundaries [--rules] [PATH...]`."""

from argparse import ArgumentParser, Namespace
from pathlib import Path

from tools.boundaries.policy import RULES
from tools.boundaries.report import Report, collect, describe

ROOTS = ("src", "tests", "tools", "native/atlas_native.pyi")


class Options(Namespace):
    def __init__(self) -> None:
        super().__init__()
        self.paths = [Path(root) for root in ROOTS]
        self.rules = False


def main() -> None:
    parser = ArgumentParser(prog="python -m tools.boundaries", description="Check boundaries.")
    parser.add_argument("paths", nargs="*", type=Path, default=Options().paths)
    parser.add_argument("--rules", action="store_true", help="list the rules and stop")
    options = parser.parse_args(namespace=Options())
    if options.rules:
        print("\n\n".join(map(describe, RULES)))
        return
    try:
        report = Report.of(collect(options.paths), RULES)
    except (SyntaxError, ValueError) as exc:
        parser.error(str(exc))
    print(report)
    raise SystemExit(1 if report.findings else 0)


if __name__ == "__main__":
    main()
