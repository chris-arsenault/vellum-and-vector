"""Check physical responses and both routes from geographic sites to land."""

from dataclasses import replace

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues import forms
from atlas.generation.copperhead.catalogues.island_bank import (
    SINGLE_SKERRIES,
    STEPPING_ARC,
    STRAIT_CLUSTER,
    Node,
    Style,
    develop,
)
from atlas.generation.copperhead.catalogues.island_relief import (
    MESA_ATOLL,
    RIDGE_OROGEN,
    VOLCANIC_CONE,
)
from atlas.generation.copperhead.families.islands import occurrence
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.grid import Grid, Incision, IncisionLaw
from atlas.generation.copperhead.processes.continents import Controls, region, resolve
from atlas.generation.copperhead.processes.continents.breakup import HotSpot, OpenWater
from atlas.generation.copperhead.products.continents import Continents, IslandDomain
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.spatial import union


def test_strait_cuts_cross_a_shared_bank_and_reef_passes_leave_a_lagoon() -> None:
    grid = Grid.cover((-0.4, -0.3, 0.4, 0.3), 0.005)
    nodes = [Node(0, 0, 0.23, 0.145, 0, 1)]
    style = Style(SINGLE_SKERRIES, 0, RIDGE_OROGEN)
    ridge = develop(style, nodes, grid, 7)
    cut = develop(replace(style, cut_mode=STRAIT_CLUSTER), nodes, grid, 7)
    assert ridge.spine.structure.max() > 0.5
    assert np.count_nonzero(cut.land.channels > 0.5) > 2 * np.count_nonzero(
        ridge.land.channels > 0.5
    )
    assert grid.above(cut.shore).area < 0.9 * grid.above(ridge.shore).area
    atoll = develop(Style(SINGLE_SKERRIES, 1, MESA_ATOLL), nodes, grid, 7)
    rim = grid.above(atoll.shore)
    assert rim.distance(Point(0, 0)) > 0.08
    assert rim.area > 0.01


def test_neighbouring_chain_slots_share_a_bank_without_losing_the_smaller_island() -> None:
    scale = Scale(cylindrical=False, latitudes=None)
    centres = [(270000.0, 310000.0), (293000.0, 321000.0)]
    points = np.array(centres)
    layout = np.array([(15800.0, 8100.0, -2.92), (47300.0, 24300.0, -1.88)])
    rings = [np.array(Point(p).buffer(4000).exterior.coords) for p in centres]
    chain = forms.Chain("hotspot-track", points, np.column_stack((points, layout)), rings)
    uid = identity(7, "track")
    pieces = HotSpot(uid, 8000.0).members(chain, OpenWater(scale, union([])), 0.55)
    (small, large), (a, b) = [m.land for m in pieces], [m.isle for m in pieces]
    assert a.id == identity(uid, "member/0")
    assert b.id == identity(uid, "member/1")
    assert a.domain.bank is not None
    assert a.domain.bank == b.domain.bank
    assert a.domain.bank.cut_mode == STEPPING_ARC
    assert small.geometry.area < large.geometry.area
    assert small.geometry.disjoint(large.geometry)


def test_offscreen_bank_keeps_its_physical_character_and_the_visible_shore() -> None:
    scale = Scale(bounds=(0, 0, 80000, 40000), cylindrical=False, latitudes=(-5.0, 5.0))
    domain = IslandDomain(None, "volcanicIsle", (6000, 3500), 0.0, 0.55)
    isle = occurrence(identity(6, "isle"), Point(40000, 20000), domain)
    parent = resolve(Continents(13, scale, (), Family(subjects=(isle,))), Controls())
    subject = next(p for p in parent.islands.resolved if p.id == isle.id)
    assert subject.domain.bank is not None
    assert subject.domain.bank.crown == VOLCANIC_CONE
    child = region(parent, parent.scale.window((42500, 15000, 48000, 25000)))
    held = next(p for p in child.islands.resolved if p.id == isle.id)
    assert not child.domain.covers(held.centre)
    assert held.domain.site is not None
    assert held.domain.site == subject.domain.site
    # Changing only the stored bank stream must change detail in the crop.
    altered = replace(held.domain.site, seed=13)
    other = replace(subject, domain=replace(subject.domain, site=altered))
    second = region(replace(parent, islands=Family(subjects=(other,))), child.scale)
    alternate = next(m.geometry for m in second.land if m.id == isle.id)
    assert alternate.intersection(held.geometry).area > 0.8 * held.geometry.area
    assert alternate.symmetric_difference(held.geometry).area > 10 * child.scale.detail**2
    assert held.geometry.area > 0
    assert held.geometry.intersects(child.domain.boundary)
    assert any(m.id == isle.id and m.geometry == held.geometry for m in child.land)


def test_python_controls_rock_resistance_in_the_shared_solver() -> None:
    x, y = Grid.cover((-16.5, -12.5, 16.5, 12.5), 1).points()
    h = (1 - np.abs(x) / 16) * (1 - y**2 / 144)
    rock = np.ones_like(h)
    soft, _ = Incision(0.04, 0, 3, IncisionLaw(resistance=0.0)).cut(h, rock)
    hard, _ = Incision(0.04, 0, 3, IncisionLaw(resistance=0.8)).cut(h, rock)
    assert np.mean(h - soft) > 2 * np.mean(h - hard) > 0


def test_finer_shore_develops_inlets_without_raising_a_displaced_offshore_rim() -> None:
    grid = Grid.cover((0, 0, 120, 80), 1)
    x, y = grid.points()
    established = grid.above(40 - x)
    # The bank has fine scale coves, but its old offshore peak was excluded
    # by the parent's coast shaping and cannot make a second island.
    field = np.maximum(40 - x + 4 * np.sin(y / 2), 12 - np.hypot(x - 85, y - 40))
    refined = grid.refine_shore(field, established, 8)
    assert refined[:, 60:].max() < 0
    assert np.count_nonzero(refined[:, 41] > 0) > 10
    assert np.count_nonzero(refined[:, 38] < 0) > 10
