"""Outline the stretches of rare soil people would remark on."""

from dataclasses import dataclass
from math import sqrt
from uuid import UUID

import numpy as np
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field, Indices, identity
from atlas.generation.copperhead.catalogues.ecosystems import SOILS
from atlas.generation.copperhead.country import Country
from atlas.generation.copperhead.families.places import HALF, ROUNDING
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.water import family
from atlas.generation.copperhead.grid import components
from atlas.generation.copperhead.products.ecosystems import SoilLand
from atlas.generation.copperhead.spatial import Geometry, area
from atlas.generation.copperhead.subjects import Family, Radii, Subject

# The least width of a stretch worth remarking on, against the smallest feature of the map.
REMARKED = 2.5


@dataclass(frozen=True)
class Lands:
    view: View
    country: Country
    soil: Indices
    parent: Family[SoilLand]

    def outline(self, cells: Field) -> Geometry:
        cover = ndi.gaussian_filter(cells, ROUNDING, mode=self.country.edges)
        return area(self.country.grid.above(cover, HALF))

    def known(self, soil: str, body: Geometry, claimed: set[UUID]) -> UUID | None:
        """The parent's stretch this one is part of, unless a larger part already has its name."""
        shared = [
            (s.geometry.intersection(body).area, s.id)
            for s in self.parent.resolved
            if s.domain.soil == soil and s.id not in claimed and s.geometry.intersects(body)
        ]
        return max(shared)[1] if shared else None

    def found(self) -> Family[SoilLand]:
        c = self.country
        least = (REMARKED * self.view.scale.resolve_m) ** 2 / c.cell_m2
        claimed: set[UUID] = set()
        made: list[Subject[SoilLand]] = []
        for index, soil in enumerate(SOILS):
            if not soil.rare:
                continue
            labels = components(c.labels(self.soil) == index, wraps=c.wraps)
            sizes = np.bincount(labels.ravel())
            sizes[0] = 0
            for label in np.argsort(-sizes)[: np.count_nonzero(sizes >= least)].tolist():
                body = self.outline((labels == label).astype(np.float64))
                if body.is_empty:
                    continue
                first = np.flatnonzero(labels == label).item(0)
                fresh = identity(c.seed, f"soil/{soil.key}/{c.grid.centres}/{first}")
                uid = self.known(soil.key, body, claimed) or fresh
                claimed.add(uid)
                span = sqrt(body.area)
                domain = SoilLand(soil.key)
                centre = body.representative_point()
                made.append(Subject(uid, centre, Radii(span, span), domain, body=body))
        return family(self.view, made)
