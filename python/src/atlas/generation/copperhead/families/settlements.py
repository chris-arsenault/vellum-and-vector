"""Settlements as scale-persistent subjects across world and regional maps."""

from dataclasses import replace
from math import pi, sqrt

from shapely import Point

from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Effect, Family, Radii, Subject

from .resolution import Localization, View, resolve

METRES_PER_KM = 1000.0
MIN_DENSITY_KM2 = 100.0
MIN_URBAN_DIAMETER_M = 200.0


def urban_diameter_m(settlement: Settlement) -> float:
    """Equivalent circular built-up diameter in metres from realized population and density."""
    area_km2 = max(0.01, settlement.population / max(MIN_DENSITY_KM2, settlement.density_km2))
    return max(MIN_URBAN_DIAMETER_M, 2.0 * sqrt(area_km2 / pi) * METRES_PER_KM)


def known(settlement: Settlement, point: Point, *, pinned: bool) -> Subject[Settlement]:
    """Wrap a settled place with its built-up extent and physical catchment reach effect."""
    diameter_m = urban_diameter_m(settlement)
    catchment_m = max(diameter_m, settlement.catchment_km * METRES_PER_KM)
    radii = Radii(extent_m=diameter_m, localize_m=catchment_m)
    effects = (Effect(reach_m=catchment_m, kind="catchment", from_body=True),)
    return Subject(
        settlement.id,
        point,
        radii,
        settlement,
        pinned=pinned,
        body=point,
        effects=effects,
    )


def establish(view: View, places: tuple[Subject[Settlement], ...]) -> Family[Settlement]:
    result: tuple[Family[Settlement], list[object]] = resolve(
        view, Family[Settlement](), known=places
    )
    return result[0]


def should_refine(view: View, prior: Family[Settlement]) -> bool:
    """True whenever the child view resolves finer detail than the parent family."""
    return prior.resolve_m is None or view.scale.resolve_m < prior.resolve_m


def refine(
    view: View,
    prior: Settlements,
    *,
    known: tuple[Subject[Settlement], ...] = (),
    localization: Localization[Settlement] | None = None,
) -> Settlements:
    """Retain every established settlement whose catchment reaches the view and resolve additions."""
    result: tuple[Family[Settlement], list[object]] = resolve(
        view, prior.places, known=known, localization=localization
    )
    return replace(prior, places=result[0])
