"""Coastal terrain starts from a real waterline and persists through refinement."""

from dataclasses import replace

import numpy as np
import shapely as geo

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.coastal_margins import (
    DENDRITIC,
    DROWNED,
    EMERGENT,
    HILLY,
    PLUNGING_FOLDS,
    WAVE_SCOUR,
    CoastStyle4D,
    Fabric,
)
from atlas.generation.copperhead.catalogues.coastal_systems import (
    BOTTLENECK_BAY,
    CoastalSystemStyle,
)
from atlas.generation.copperhead.catalogues.forms import Causes, Reach
from atlas.generation.copperhead.catalogues.kinds import CoastKind
from atlas.generation.copperhead.catalogues.margins import margin_grid
from atlas.generation.copperhead.catalogues.tectonics import Margin
from atlas.generation.copperhead.families import coasts
from atlas.generation.copperhead.processes.continents import CoastContext, Controls, region
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.scale import Scale


def test_drowning_the_same_drainage_network_moves_the_shore_inland() -> None:
    grid = margin_grid(96)
    x, y = grid.points()
    coast = CoastStyle4D(HILLY, DROWNED, DENDRITIC, WAVE_SCOUR)

    def exposed(style: CoastStyle4D) -> int:
        terrain = style.build(7, len(grid.x), ground=y)
        return int(np.count_nonzero(style.sample(terrain, x, y, grid.step).heights > 0))

    assert exposed(coast) < 0.8 * exposed(replace(coast, submergence=EMERGENT))


def mainland() -> Landmass:
    reach = Reach(
        0,
        500000,
        CoastKind.HEADLAND,
        48,
        Causes(0.0, Margin.CONTINENTAL),
        (400000, 200000),
        geo.LineString([(150000, 200000), (650000, 200000)]),
    )
    return Landmass(
        identity(7, "mainland"), geo.box(50000, 200000, 750000, 370000), reaches=(reach,)
    )


SCALE = Scale(bounds=(0, 0, 800000, 400000), cylindrical=False, latitudes=None, adaptive=2)


def test_bay_floods_established_land_and_reaches_a_child_outside_its_centre() -> None:
    mass = mainland()
    land = coasts.form([mass], SCALE, 1, geo.Polygon())
    parent = Continents(7, SCALE, tuple(land))
    (site,) = land[0].margins
    assert isinstance(site.model, CoastalSystemStyle)
    assert site.model.system == BOTTLENECK_BAY
    assert mass.geometry.difference(parent.surface).area > 0.05 * site.span**2

    child = region(parent, parent.scale.window((405000, 203000, 440000, 238000)))
    assert not child.domain.covers(geo.Point(site.centre))
    retained = next(m for m in child.land if m.id == mass.id)
    assert retained.margins[0].terrain is site.terrain
    # The original rectangle covered this entire crop. It now includes the bay.
    assert 0.25 < child.surface.area / child.domain.area < 0.75
    inherited = parent.surface.intersection(child.domain)
    assert child.surface.symmetric_difference(inherited).area < 0.1 * child.domain.area


def test_coastal_contact_is_local_and_protected_water_stays_open() -> None:
    mass = mainland()
    touching = geo.box(50000, 180000, 90000, 200000)
    (coast,) = coasts.form([mass], SCALE, 0, touching)
    assert isinstance(coast.margins[0].model, CoastStyle4D)
    water = geo.box(310000, 120000, 490000, 200000)
    (protected,) = coasts.form([mass], SCALE, 1, water)
    assert protected.geometry.intersection(water).area == 0
    pinned = replace(mass, pinned=True)
    assert coasts.form([pinned], SCALE, 1, geo.Polygon())[0] is pinned


def test_new_reaches_follow_parent_geological_grain() -> None:
    mass = mainland()
    reach = replace(mass.reaches[0], form="dalmatian")
    parent = Continents(7, SCALE, (replace(mass, reaches=(reach,)),))

    def fabrics(strike: float) -> set[Fabric]:
        child = region(
            parent,
            parent.scale.window((340000, 140000, 460000, 260000)),
            Controls(fragmentation=0),
            context=CoastContext(grain_at=lambda points: np.full(len(points), strike)),
        )
        return {
            site.model.fabric
            for m in child.land
            for site in m.margins
            if isinstance(site.model, CoastStyle4D)
        }

    assert PLUNGING_FOLDS in fabrics(0.0)
    assert PLUNGING_FOLDS not in fabrics(np.pi / 2)
