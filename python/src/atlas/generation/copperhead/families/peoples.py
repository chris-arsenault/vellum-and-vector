"""Peoples as subjects a finer map can find again."""

from dataclasses import replace
from math import ceil, floor, log

from shapely import Point

from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.subjects import Effect, Family, Radii, Subject

from .resolution import View, resolve

# Country within which a people's home is known on a world map.
HOME_M = 430_000.0
MIN_HEARTH_M = 15_000.0
EXTENT_RATIO = 0.45
MAJOR_REACH_MULT = 1.15
LADDER_BASE_M = 1_000.0
LADDER_RATIO = 3.0
RUNG_EPS = 1e-12
MIN_RESOLVE_M = 1e-6


def _hearth_reach_m(placed: Placed) -> float:
    """Derive physical cultural hearth reach continuously from openness, mobility and closure."""
    scale = (
        0.65
        + 0.85 * (1.0 - placed.homeland_closure)
        + 0.45 * placed.trade_openness
        + 0.35 * placed.livelihood_mobility
    )
    if placed.major:
        scale *= MAJOR_REACH_MULT
    return max(MIN_HEARTH_M, HOME_M * scale)


def known(
    placed: Placed,
    point: Point,
    *,
    pinned: bool,
    reach_m: float | None = None,
) -> Subject[Placed]:
    """Wrap a geolocated cultural hearth with real physical radii and off-screen reach."""
    hearth_m = max(MIN_HEARTH_M, reach_m) if reach_m is not None else _hearth_reach_m(placed)
    extent_m = max(MIN_HEARTH_M * EXTENT_RATIO, hearth_m * EXTENT_RATIO)
    radii = Radii(extent_m=extent_m, localize_m=hearth_m)
    effects = (Effect(reach_m=hearth_m, kind="hearth", from_body=True),)
    return Subject(
        placed.people.id,
        point,
        radii,
        placed,
        pinned=pinned,
        body=point,
        effects=effects,
    )


def establish(view: View, homes: tuple[Subject[Placed], ...]) -> Family[Placed]:
    result: tuple[Family[Placed], list[object]] = resolve(view, Family[Placed](), known=homes)
    return result[0]


def should_refine(view: View, prior: Family[Placed]) -> bool:
    """True when the child view resolves finer detail than the parent family."""
    return prior.resolve_m is None or view.scale.resolve_m < prior.resolve_m


def resolution_rungs(view: View, prior: Family[Placed]) -> tuple[tuple[int, float], ...]:
    """Universal geometric resolution rungs (k, band_m) in [view.scale.resolve_m, prior.resolve_m).

    Half-open intervals partition cleanly so nested 1x->5x->25x refinement traverses the
    exact same integer rungs as direct 1x->25x refinement.
    """
    target = view.scale.resolve_m
    previous = prior.resolve_m
    if previous is None:
        k = floor(log(max(MIN_RESOLVE_M, target) / LADDER_BASE_M, LADDER_RATIO))
        return ((k, LADDER_BASE_M * (LADDER_RATIO**k)),)
    if target >= previous:
        return ()
    k_min = ceil(log(max(MIN_RESOLVE_M, target) / LADDER_BASE_M, LADDER_RATIO) - RUNG_EPS)
    k_max = floor(log(max(MIN_RESOLVE_M, previous) / LADDER_BASE_M, LADDER_RATIO) + RUNG_EPS)
    rungs: list[tuple[int, float]] = []
    for k in range(k_max, k_min - 1, -1):
        band_m = LADDER_BASE_M * (LADDER_RATIO**k)
        if target <= band_m < previous:
            rungs.append((k, band_m))
    return tuple(rungs)


def refine(
    view: View,
    prior: Cultures,
    *,
    known: tuple[Subject[Placed], ...] = (),
) -> Cultures:
    """A finer map retains every cultural hearth whose reach overlaps the view and merges known pins."""
    result: tuple[Family[Placed], list[object]] = resolve(view, prior.origins, known=known)
    return replace(prior, origins=result[0])
