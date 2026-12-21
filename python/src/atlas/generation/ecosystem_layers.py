"""Publish landscapes, rare soils and the ground between them."""

from collections.abc import Iterator

import numpy as np

from atlas.contracts import Record
from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.ecosystems import ALL, DIFFERENCES, SOILS
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.spatial import Geometry, area, on_chart, union

from .marks import GroupedMark, Mark, kind

# Common country is pale, so that landscapes people would name stand out from it.
# The map outlines the same landscapes in the same colours.
COVER_COLOURS = {
    "rainforest": "#1f6b3c",
    "jungle clearings": "#8fae84",
    "giant forest": "#1f7a6c",
    "giant parkland": "#8db5a8",
    "broadleaf forest": "#6f9a54",
    "broadleaf parkland": "#a9b98c",
    "conifer forest": "#4d7470",
    "conifer parkland": "#a0b0a2",
    "dry forest": "#94994f",
    "savanna": "#cfa53f",
    "swamp forest": "#3a8580",
    "wet parkland": "#94ada0",
    "mangrove": "#3f9a8c",
    "open mangrove": "#98b8aa",
    "meadow": "#bcc798",
    "steppe": "#d9c468",
    "cold steppe": "#c3bb80",
    "giant grassland": "#a5c33f",
    "scrub": "#b8a885",
    "cactus country": "#b99a4e",
    "saltbush": "#c6b3a6",
    "heath": "#95718f",
    "tundra": "#a5a9ae",
    "peat bog": "#5f6f6c",
    "reed marsh": "#66b5a6",
    "salt marsh": "#94cbbc",
    "mushroom forest": "#b9478f",
    "mushroom mire": "#7748a0",
    "dry mushroom country": "#de6474",
    "frostcap ground": "#a59ae0",
    "sand sea": "#e6a65a",
    "stone desert": "#b97450",
    "salt desert": "#efe6d8",
    "cold desert": "#d0ae92",
    "barren": "#b3afa8",
}
SOIL_COLOURS = {
    "bare rock": "#8d8a88",
    "thin stony soil": "#b3a48d",
    "salt crust": "#f4eee6",
    "peat": "#4a372c",
    "wet clay": "#6b8a90",
    "black earth": "#322c27",
    "bottomland": "#7a9a55",
    "sour sand": "#d8c7a0",
    "red earth": "#b4603f",
    "desert ground": "#e2b77d",
    "brown earth": "#94694a",
}
SOIL_NAMES = tuple(s.key for s in SOILS)
LANDSCAPES = np.array([ALL.names.index(m.name) for m in ALL.members], dtype=np.int64)


def cover(w: World) -> Field:
    """The named landscape on each cell. Water and ice are left out by the mask."""
    found = np.maximum(w.read(Ecosystems).cover, 0)
    return LANDSCAPES[found].astype(np.float64)


def soil(w: World) -> Field:
    return np.maximum(w.read(Ecosystems).soil, 0).astype(np.float64)


def landscapes(w: World) -> Iterator[Mark]:
    made = w.read(Ecosystems)
    glaciers = union(s.geometry for s in addressable(w.ice.glaciers))

    def dry(shape: Geometry) -> Geometry:
        seen = on_chart(shape, w.domain, w.scale)
        return area(seen.intersection(w.land.surface).difference(glaciers))

    for site in addressable(made.places):
        place = site.domain
        difference = DIFFERENCES[place.difference]
        attrs: Record = {
            "family": place.family,
            "setApartBy": difference.words,
            "source": difference.source,
            "great": place.great,
            "areaKm2": place.area_m2 / 1e6,
        }
        yield GroupedMark(
            site.id,
            "biomes",
            kind(place.kind),
            "Landscapes",
            dry(site.geometry),
            attrs,
            name=place.title,
        )
    for land in addressable(made.lands):
        yield GroupedMark(
            land.id, "soils", kind(land.domain.soil), "Remarkable ground", dry(land.geometry)
        )
