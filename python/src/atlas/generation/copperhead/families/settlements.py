"""Settlements as scale-persistent subjects across world and regional maps."""

from dataclasses import replace

from shapely import Point

from atlas.generation.copperhead.products.settlements import Settlement, Settlements
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .resolution import View, resolve

METRES_PER_KM = 1000.0


def known(settlement: Settlement, point: Point, *, pinned: bool) -> Subject[Settlement]:
    """Wrap a settled place with its physical service catchment radius."""
    radii = Radii(0.0, settlement.catchment_km * METRES_PER_KM)
    return Subject(settlement.id, point, radii, settlement, pinned=pinned, body=point)


def establish(view: View, places: tuple[Subject[Settlement], ...]) -> Family[Settlement]:
    result: tuple[Family[Settlement], list[object]] = resolve(
        view, Family[Settlement](), known=places
    )
    return result[0]


def refine(view: View, prior: Settlements) -> Settlements:
    """A child region retains every established settlement whose catchment reaches it."""
    result: tuple[Family[Settlement], list[object]] = resolve(view, prior.places)
    return replace(prior, places=result[0])
