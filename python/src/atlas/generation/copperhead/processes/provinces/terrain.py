"""Develop the substrate on established coastal ground."""

from dataclasses import dataclass

import numpy as np
import shapely as geo
from scipy import ndimage as ndi

from atlas.generation.copperhead.arrays import Field
from atlas.generation.copperhead.catalogues.substrate import Spectra, Uplands
from atlas.generation.copperhead.catalogues.tectonics import Role
from atlas.generation.copperhead.grid import smoothstep
from atlas.generation.copperhead.processes.continents import Coast
from atlas.generation.copperhead.products.provinces import (
    CRUST_KEYS,
    ROCK_KEYS,
    Structure,
    Substrate,
)
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.spatial import copies
from atlas.generation.materials.crust import CRUSTS, Crust
from atlas.generation.materials.rock import ROCKS


@dataclass(frozen=True)
class InheritedGround:
    """The parent's bare rock and finished ground, and how far this map keeps them."""

    rock: Surface
    finished: Surface
    weight: Field
    wraps: bool

    def under(self, bare: Surface, shore: Field) -> tuple[Surface, Surface]:
        """Add the same newly resolved rock detail to the parent's two grades."""
        points = bare.grid.points()
        detail = bare.detail(shore, self.rock.step)

        def carry(source: Surface) -> Surface:
            return bare.over(source.sample(*points, wraps=self.wraps), shore, detail, self.weight)

        return carry(self.rock), carry(self.finished)


def develop(coast: Coast, st: Structure, seed: int, roughness: float) -> Substrate:
    grid = coast.surface.grid
    fields = Spectra(seed, st.chart, grid)
    xy = np.column_stack((fields.x.ravel(), fields.y.ravel()))
    samples = st.sample(xy, nearest=True)
    if np.any(samples.province < 0):
        raise ValueError("Substrate requires a geological province")
    shape = fields.x.shape
    wavelength = 0.55 * min(st.chart.width, st.chart.height)
    # Blend the properties across contacts, preserving the localized rock identity.
    sigma = min(35000.0, 0.02 * wavelength, 0.03 * st.scale.span) / grid.step

    def soften(field: Field) -> Field:
        return ndi.gaussian_filter(
            field, sigma, mode=("nearest", "wrap" if st.scale.cylindrical else "nearest")
        )

    facts = [CRUSTS[k].relief for k in CRUST_KEYS]

    def blend(values: list[float]) -> Field:
        return soften(np.array(values)[samples.crust].reshape(shape))

    ridged = blend([r.ridged for r in facts])
    grain = samples.grain.reshape(shape)
    hardness = np.array([ROCKS[k].hardness for k in ROCK_KEYS])[samples.rock].reshape(shape)
    fine = np.zeros(shape)
    for crust, values in fields.fine(grain, ridged).items():
        fine += values * soften(
            np.equal(samples.crust, CRUST_KEYS.index(crust)).astype(float).reshape(shape)
        )
    uplands = Uplands(
        blend([r.base_m for r in facts]),
        blend([r.swells_m for r in facts]),
        blend([r.hills_m for r in facts]),
        ridged,
    )
    land = uplands.rise(fields, fine * (0.6 + 0.8 * hardness), roughness)

    def mask(crust: Crust) -> Field:
        return np.equal(samples.crust, CRUST_KEYS.index(crust)).astype(float).reshape(shape)

    young = np.zeros(shape)
    if any(t.domain.role == Role.RIDGE for t in st.paths):
        paths = [
            g for t in st.paths if t.domain.role == Role.RIDGE for g in copies(t.geometry, st.scale)
        ]
        idx, distance = geo.STRtree(paths).query_nearest(
            geo.points(xy), return_distance=True, all_matches=False
        )
        d = np.empty(shape, dtype=np.float64)
        d.ravel()[idx[0]] = distance
        young = np.exp(-d / 350000.0) * smoothstep(0.0, 40000.0, d)
    shore = coast.distance
    wet = shore < 0
    to_break = np.full_like(shore, np.inf)
    if wet.any():
        to_break[wet] = st.shelf_break.distances(xy[wet.ravel()])
    sea = fields.sea(
        np.maximum(-shore, 0.0),
        mask(Crust.SHELF_SEDIMENT),
        mask(Crust.MARINE_SEDIMENT),
        young,
        to_break,
    )
    target = np.where(shore > 0, land * smoothstep(0.0, wavelength * 0.02, shore), sea)
    return Substrate(coast.blend_substrate(target), samples)
