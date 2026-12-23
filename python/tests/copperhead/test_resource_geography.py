"""Resource populations use supplied ground, with no marked landscape required."""

from dataclasses import replace

import numpy as np
import pytest

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, LANDSCAPES
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS, Province
from atlas.generation.copperhead.catalogues.resources.common import COMBINATIONS, ordinary
from atlas.generation.copperhead.families import resources
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.families.resources import Country, Survey
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.ecosystems import Downwind, Earth, Ecosystems, Felt
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.subjects import Family, Radii, Subject
from atlas.generation.materials.crust import Crust
from atlas.generation.materials.rock import Rock
from atlas.generation.resource_layers import resource_marks


def supplied(scale: Scale) -> Survey:
    grid = Grid.cover(scale.bounds, scale.span / 72)
    x, _ = grid.points()
    height = np.where(x < 25000, -16.0, 120.0)
    sea = height < 0
    zero = np.zeros_like(x)
    cover = np.where(sea, -1, EVERY.members.index(LANDSCAPES["steppe"])).astype(np.int64)
    life = Ecosystems(
        grid,
        scale.cylindrical,
        cover,
        np.zeros_like(cover),
        Earth(zero + 0.85, zero + 0.4, zero, zero, zero + 1),
        zero + 180,
        Downwind(zero, zero, zero),
        Felt(*(zero for _ in Felt._fields)),
        zero,
        Family(),
        Family(),
        (),
        sea & False,
    )
    rocks = np.full_like(cover, ROCK_KEYS.index(Rock.GRANITE))
    country = Country(Surface(grid, height), life, sea, rocks, zero + 17, wraps=False)
    uid = identity(9, "block")
    province = Province(Crust.SHIELD, 0.6, scale.span, uid, 0.5)
    block = Subject(
        uid, scale.frame.centroid, Radii(scale.span, scale.span), province, body=scale.frame
    )
    structure = Structure(7, scale, scale, Family(subjects=(block,)), Family())
    return Survey(View(scale, scale.frame), country, structure)


def test_quiet_country_can_hold_both_kinds_and_refine_them(monkeypatch: pytest.MonkeyPatch) -> None:
    # Sample a few occurrences at the ordinary physical size.
    sparse = tuple(
        replace(group, spacing=0.24, coverage=group.coverage * (group.spacing / 0.24) ** 2)
        for group in resources.RANGES
    )
    monkeypatch.setattr(resources, "RANGES", sparse)
    scale = Scale(bounds=(0, 0, 120000, 90000), cylindrical=False)
    made = supplied(scale).develop(None)
    parent = checkpoint.decode(checkpoint.encode(made))
    assert isinstance(parent, Resources)
    assert all(family.resolved for family in parent.families)
    assert all(s.domain.material != "Oil" for s in parent.sources)
    tree = max(parent.families[1].resolved, key=lambda s: s.geometry.area)
    marks = list(resource_marks(parent, scale))
    host = next(m for m in marks if m.id == tree.id)
    assert host.attrs["renewal"] == tree.domain.source.renewal
    assert any(m.attrs.get("companion") for m in marks)
    assert any(m.links and m.links[0][0] == "Part of" for m in marks)
    assert tree.domain.heart is not None
    p = tree.geometry.representative_point()
    assert tree in parent.nearby(p, 1)
    x, y = min(max(p.x, 12000), 108000), min(max(p.y, 9000), 81000)
    child = scale.window((x - 12000, y - 9000, x + 12000, y + 9000))
    result = supplied(child).develop(parent)
    kept = next(s for s in result.sources if s.id == tree.id)
    assert kept.domain.heart == tree.domain.heart
    assert kept.geometry.intersects(tree.geometry)
    assert result.details[kept.id].yield_.richness > 0


def test_everyday_materials_can_share_the_same_ground() -> None:
    woods = next(i for i, entry in enumerate(EVERY.members) if entry.dominant == "trees")
    cover = np.array([woods, woods, -1], dtype=np.int64)
    rock = np.full_like(cover, ROCK_KEYS.index(Rock.GRANITE))
    wet = np.array([0.0, 0.95, 0.95])
    local = ordinary(rock, cover, wet, wet, cover >= 0)
    dry, bog, sea = [COMBINATIONS[int(local.item(i))] for i in range(local.size)]
    assert "Timber" in dry
    assert "Building stone" in dry
    assert "Peat" not in dry
    assert "Peat" in bog
    assert "Timber" in bog
    assert sea == "None"
