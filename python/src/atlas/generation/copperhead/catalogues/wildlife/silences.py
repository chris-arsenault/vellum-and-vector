"""Why no animal lives in some country where plenty grows."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Reason:
    key: str
    words: str
    # Families of landscape it can happen to. Empty means any.
    families: frozenset[str] = frozenset()
    # Only where the growth has magic in it.
    magical: bool = False


UNREACHED = Reason("unreached", "No animal has ever reached it")

REASONS = (
    Reason("shunned", "Animals will not enter it, and nobody knows why"),
    Reason("left", "Every animal left it in one season and none has come back"),
    Reason(
        "eaten",
        "Something ate everything here and then starved",
        frozenset({"grassland", "forest", "jungle", "moor"}),
    ),
    Reason("spores", "The spores kill whatever breathes them", frozenset({"mushroom"})),
    Reason("bad water", "The water poisons whatever drinks it", frozenset({"swamp", "desert"})),
    Reason("magic", "Animals turn back where the magic begins", magical=True),
)
EVERY_REASON = {r.key: r for r in (UNREACHED, *REASONS)}
