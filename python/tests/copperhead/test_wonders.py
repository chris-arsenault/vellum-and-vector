"""Survey finished polygons on explicit high, low and protected ground."""

from dataclasses import replace

import numpy as np
import shapely as geo
from worlds import chart

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.water import BASIN
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.wonders import Survey
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.products.water import Drainage, Exchange, Lake, Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.spatial import Geometry
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.geology_features import drainage

GRID = Grid.cover((0, 0, 60_000, 12_000), 500)
SCALE = chart(GRID)
X, Y = GRID.points()
ZERO = np.zeros_like(X)
HIGH = geo.box(2000, 2000, 5000, 5000)
LOW = geo.box(6000, 2000, 8000, 5000)
POOL = geo.box(1000, 1000, 9000, 9000).difference(HIGH.union(LOW))


def survey() -> Survey:
    z = np.where(geo.contains_xy(HIGH, X, Y), 30.0, 5.0)
    return Survey(View(SCALE, SCALE.frame), Surface(GRID, z), np.zeros_like(X, dtype=bool))


def lake(i: int, body: Geometry, *, saline: bool = True) -> Subject[Lake]:
    basin = Lake(i, BASIN, 10, 20, 5, 4, 0, saline, None)
    return Subject(
        identity(7, str(i)), body.representative_point(), Radii(8000, 3000), basin, body=body
    )


def water(*lakes: Subject[Lake]) -> Water:
    ids = np.arange(X.size)
    flat = ZERO.ravel()
    graph = Drainage(ids, flat, flat, ZERO, ids * 0, flat, Exchange(ids, flat, flat, flat))
    return Water(
        GRID, SCALE.cylindrical, graph, Family(), Family(subjects=lakes, resolve_m=SCALE.resolve_m)
    )


def test_only_exposed_high_ground_becomes_a_linked_lake_island() -> None:
    host = lake(1, POOL, saline=False)
    network = water(host)
    wonders = survey().find(network)
    assert wonders.rings == 2
    (island,) = addressable(wonders.islands)
    assert island.geometry.equals(HIGH)
    assert island.domain.rise_m > 15
    assert not wonders.mirages
    marks = {m.id: m for m in drainage(network, wonders)}
    assert marks[host.id].attrs["islandCount"] == 1
    assert ("contains-island", island.id) in marks[host.id].links
    assert ("island-in", host.id) in marks[island.id].links
    restored = checkpoint.decode(checkpoint.encode(wonders))
    assert isinstance(restored, NaturalWonders)
    assert restored.island_lakes == 1


def test_crop_cuts_and_missing_ground_cannot_manufacture_an_island() -> None:
    finder = survey()
    cut = View(SCALE, SCALE.frame.difference(HIGH))
    result = replace(finder, view=cut).find(water(lake(1, geo.box(1000, 1000, 9000, 9000))))
    assert not result.islands.resolved
    result = replace(finder, ground=Surface(GRID, ZERO - np.inf)).find(water(lake(1, POOL)))
    assert not result.islands.resolved
    assert finder.find(water()).frequency == 0


def test_rare_closed_lake_can_host_a_mirage_and_keep_it_on_refinement() -> None:
    finder = survey()
    others = [lake(i, geo.box(i * 1000, 1000, i * 1000 + 750, 2000)) for i in range(10, 59)]
    host = lake(1, POOL)
    common = finder.find(water(host))
    assert not common.mirages
    result = finder.find(water(host, *others))
    assert result.frequency < 0.05
    (uid,) = result.mirages
    child = replace(finder, ground=finder.ground.raised(X * 0.0005))
    inherited = child.find(water(host), result)
    assert uid in inherited.mirages
    marks = {m.kind: m for m in drainage(water(host), inherited)}
    assert HIGH.contains(marks["salt-mirage"].geometry)
    assert ("on-island", uid) in marks["salt-mirage"].links
    warded = replace(finder, protected=X > 0).find(water(host, *others), result)
    assert not warded.mirages
    fresh = replace(host, domain=replace(host.domain, saline=False))
    assert not finder.find(water(fresh), result).mirages
    gone = child.find(water(lake(1, POOL.union(HIGH))), result)
    assert not gone.islands.resolved


def test_island_in_a_nested_lake_belongs_only_to_its_immediate_host() -> None:
    inner = geo.box(2500, 2500, 4500, 4500)
    islet = geo.box(3000, 3000, 4000, 4000)
    outer = lake(1, POOL)
    nested = lake(2, inner.difference(islet))
    result = survey().find(water(outer, nested))
    islands = addressable(result.islands)
    assert len(islands) == 2
    bodies = {s.domain.lake: s.geometry for s in islands}
    assert bodies[outer.id].equals(HIGH.difference(inner))
    assert bodies[nested.id].equals(islet)
