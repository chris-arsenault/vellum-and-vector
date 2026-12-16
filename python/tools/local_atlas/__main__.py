import sys
from http.client import HTTPException

from .client import Atlas
from .commands import parse, run

if __name__ == "__main__":
    args = sys.argv[1:]
    try:
        options = parse(["--help"] if args in ([], ["help"]) else args)
        run(Atlas.local(), options)
    except (ValueError, OSError, HTTPException, KeyError) as exc:
        raise SystemExit(str(exc)) from exc
