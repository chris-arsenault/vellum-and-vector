"""Contacts, released strain and the positions of actual terrain features."""

from dataclasses import replace

import numpy as np
from shapely import LineString, Point

from atlas.generation.copperhead.arrays import Field, identity
from atlas.generation.copperhead.catalogues.magic import veil
from atlas.generation.copperhead.catalogues.magic.medium import Influence
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes import coherence
from atlas.generation.copperhead.processes.magic.tears import Contacts, dislocate, tears
from atlas.generation.copperhead.products.landforms import Formation, Group, Landforms, Section
from atlas.generation.copperhead.products.magic import Layer, Opening, VeilLayer
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.materials.rock import Rock
from atlas.generation.requests import Defaults

AREA = Scale(bounds=(-20000, -20000, 20000, 20000), cylindrical=False, latitudes=None)
GRID = Grid.cover(AREA.bounds, 250)
X, Y = GRID.points()
A: Field = np.exp(-(((X + 3700) / 5000) ** 2))
B: Field = np.exp(-(((X - 3700) / 5000) ** 2))
EMPTY = Layer(Family(), {}, None)


def front(a: Field = A, b: Field = B) -> VeilLayer:
    return tears(7, AREA, Contacts(GRID, {}, {"pressure": a, "retained": b}, EMPTY), None)


def test_only_a_sharp_incompatible_contact_can_tear() -> None:
    assert not front(A, A)
    assert not front(A, np.zeros_like(B))
    fire = Influence(identity(7, "fire"), A, "energy")
    salt = Influence(identity(7, "salt"), B, "deposit")
    assert not veil.contributors([fire, salt], np.ones_like(A))
    water = front()
    tear = next(iter(water.values()))
    assert set(tear.subject.domain.causes) == {"pressure.intensity", "aurora.retained"}
    assert water.signed(GRID, "east").min() < -GRID.step
    assert water.signed(GRID, "east").max() > GRID.step


def test_crossing_contacts_accumulate_and_discharge_together() -> None:
    plants = {"vitality": A, "deposit": B}
    _, _, _, living = veil.fronts(plants, GRID.step, 1)
    _, _, _, both = veil.fronts(plants | {"energy": A, "retained": B}, GRID.step, 1)
    assert living.max() > 0.1
    assert both.max() > 1.5 * living.max()
    item = next(iter(front().values()))
    fields = item.pattern.fields
    seam = fields["seams"] > 0
    assert fields["residual"][seam].mean() < 0.5 * fields["strain"][seam].mean()


def test_spent_tear_preserves_movement_and_remote_partner_after_both_causes_leave() -> None:
    old = front()
    uid = next(iter(old))
    a = Opening(identity(uid, "here"), uid, (0, 0))
    b = Opening(identity(uid, "there"), identity(7, "remote"), (15000, 15000))
    parent = replace(old, openings=veil.pair([a, b], AREA))
    cut = AREA.model_copy(update={"bounds": (-6000, -5000, 6000, 5000)})
    local = Grid.cover(cut.bounds, 125)
    nothing = np.zeros((len(local.y), len(local.x)))
    child = tears(
        7, cut, Contacts(local, {}, {"pressure": nothing, "retained": nothing}, EMPTY), parent
    )
    assert child[uid].subject.domain.causes == old[uid].subject.domain.causes
    assert child.openings == (replace(a, partner=b.id),)
    applied: Field = np.abs(parent.signed(local, "east"))
    before = applied.max().item()
    assert before > 500
    assert 0.8 * before < np.abs(child.signed(local, "east")).max() < 1.2 * before
    assert child[uid].pattern.fields["strain"].max() < 0.01


def test_displaced_peak_tracks_its_host_axis_and_support() -> None:
    layer = front()
    east = layer.signed(GRID, "east")
    row, col = np.unravel_index(east.argmax(), east.shape)
    x, y = GRID.x.item(int(col)), GRID.y.item(int(row))
    axis = LineString([(0, -3000), (0, 3000)])
    uid = identity(7, "host")
    shape = Formation(
        Group.STRUCTURE, "ridge", uid, Rock.BASALT, 0, 6000, 2000, 800, Section.RIDGE, None, axis
    )
    site = Subject(uid, Point(x, y), Radii(6000, 2000), shape, body=Point(x, y).buffer(2400))
    forms = Landforms(7, AREA, Defaults(action="defaults").controls().landforms, {}, (site,))
    peak = np.exp(-((X - x) ** 2 + (Y - y) ** 2) / 800**2)
    ground = Surface(GRID, 150 + 800 * peak)
    shift, moved = dislocate(layer, ground, np.full_like(X, 10000), forms)
    motion = shift.movement
    assert motion is not None
    raised = coherence.moved({uid: np.flatnonzero(peak > 0.5)}, motion)
    # The ore and summit start together. Both must arrive at the moved crest.
    ore = motion.reverse.sample(peak)
    assert ore[row, col] < 0.5
    assert ore.ravel()[moved.heights.argmax()] > ore[row, col]
    crest = shift.forms.sections[0]
    assert crest.centre.x > x + GRID.step
    assert crest.domain.axis is not None
    assert crest.domain.axis.distance(Point(0, 0)) < GRID.step
    i, j = np.unravel_index(moved.heights.argmax(), X.shape)
    assert crest.centre.distance(Point(GRID.x.item(int(j)), GRID.y.item(int(i)))) < 2 * GRID.step
    assert int(moved.heights.argmax()) in raised[uid]


def test_aurora_and_wards_can_seal_an_opening() -> None:
    empty = np.zeros_like(A)
    aperture = np.ones_like(A)
    assert veil.stability(aperture, empty, empty).mean() > 0.9
    assert veil.stability(aperture, aperture, empty).max() < 0.01
    assert veil.stability(aperture, empty, aperture).max() < 0.01


def test_displaced_ground_can_enter_a_crop_without_the_seam() -> None:
    parent = front()
    uid = next(iter(parent))
    cut = AREA.model_copy(update={"bounds": (2100, -1000, 2500, 1000)})
    assert all(not p.geometry.intersects(cut.frame) for p in parent[uid].pattern.paths)
    local = Grid.cover(cut.bounds, 50)
    quiet = np.zeros((len(local.y), len(local.x)))
    child = tears(
        7, cut, Contacts(local, {}, {"pressure": quiet, "retained": quiet}, EMPTY), parent
    )
    assert uid in child
    assert child.signed(local, "east").max() > 500


def test_displaced_material_respects_a_narrow_channel() -> None:
    layer = front()
    east = layer.signed(GRID, "east")
    row, col = np.unravel_index(east.argmax(), east.shape)
    channel = np.abs(X - GRID.x.item(int(col))) < GRID.step
    rock = np.where(channel, 0.0, 1.0)
    ground = Surface(GRID, np.where(channel, -10.0, 100.0))
    forms = Landforms(7, AREA, Defaults(action="defaults").controls().landforms, {})
    # An isolated water column intercepts the full motion in this constructed case.
    shift, moved = dislocate(layer, ground, np.where(channel, -500, 500), forms)
    motion = shift.movement
    assert motion is not None
    assert motion.forward.east[row, col] > GRID.step
    assert moved.heights[row, col] < 0
    assert motion.reverse.sample(rock)[row, col] < 0.01
