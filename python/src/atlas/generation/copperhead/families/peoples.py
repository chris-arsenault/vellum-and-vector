"""Peoples as subjects a finer map can find again."""

from dataclasses import replace

from shapely import Point

from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.subjects import Family, Radii, Subject

from .resolution import View, resolve

# Country within which a people's home is known on a world map.
HOME_M = 430_000.0


def known(placed: Placed, point: Point, *, pinned: bool) -> Subject[Placed]:
    radii = Radii(0, HOME_M)
    return Subject(placed.people.id, point, radii, placed, pinned=pinned, body=point)


def establish(view: View, homes: tuple[Subject[Placed], ...]) -> Family[Placed]:
    result: tuple[Family[Placed], list[object]] = resolve(view, Family[Placed](), known=homes)
    return result[0]


def refine(view: View, prior: Cultures) -> Cultures:
    """A finer map keeps every people it can see, and the world they came from."""
    result: tuple[Family[Placed], list[object]] = resolve(view, prior.origins)
    return replace(prior, origins=result[0])
