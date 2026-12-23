"""Resource populations use supplied ground, with no marked landscape required."""

from dataclasses import replace

import numpy as np
import pytest
from shapely import LineString

from atlas.generation import checkpoint
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, LANDSCAPES
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS, PathSystem, Province, Strand
from atlas.generation.copperhead.catalogues.resources.common import COMBINATIONS, ordinary
from atlas.generation.copperhead.catalogues.resources.forms import Window
from atlas.generation.copperhead.catalogues.resources.sources import MINERALS, SEA, TIMBER
from atlas.generation.copperhead.catalogues.tectonics import FAULTING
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
    country = Country(Surface(grid, height), life, sea, rocks, zero + 17, zero, wraps=False)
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
    assert kept.domain.fracture == tree.domain.fracture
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


def test_same_mineral_splays_along_a_fault_and_can_stay_buried() -> None:
    survey = supplied(Scale(bounds=(0, 0, 120000, 90000), cylindrical=False))
    uid = identity(7, "fault")
    system = PathSystem(uid, survey.structure.blocks[0].id, FAULTING)
    trace = Strand.primary(system, 12000, "axis").along(LineString([(50000, 0), (50000, 90000)]))
    structure = replace(survey.structure, systems=Family(subjects=(trace,)))
    population = resources.Population(
        survey.view, structure, survey.country, resources.RANGES[0], None
    )
    xy = np.array([[50000.0, 45000.0], [90000.0, 45000.0]])
    patch = survey.country.read(xy[:, 0], xy[:, 1], datum=120)
    fracture = population.fracture(xy, patch)
    iron = next(s for s in MINERALS if s.name == "Iron")
    broken, _ = iron.local_body(5, replace(patch.ground, fracture=fracture.item(0)))
    intact, _ = iron.local_body(5, replace(patch.ground, fracture=fracture.item(1)))
    assert broken.arrangement > intact.arrangement
    assert broken.continuity < intact.continuity
    # Keep the same topography and host. Some deposits stay wholly below it.
    depths: list[float] = []
    for seed in range(8):
        w = Window.at(seed, 48)
        flat = survey.country.read(60000 + 10000 * w.x, 30000 + 10000 * w.y, datum=120)
        deposit = iron.draw(w, flat, 0.0, None)
        depths.append(float(deposit.depth[deposit.richness > resources.TRACE].min()))
    assert min(depths) == 0
    assert max(depths) > 50


def test_material_preference_is_regional_and_meets_across_the_seam() -> None:
    survey = supplied(Scale(bounds=(0, 0, 120000, 90000), cylindrical=True))
    points = np.array([[0.0, 41000.0], [120000.0, 41000.0], [56000.0, 41000.0], [80000.0, 41000.0]])
    # Keep the ground identical even across the longitude join.
    patch = survey.country.read(np.full(4, 70000.0), points[:, 1])
    weights = resources.RANGES[0].weights(survey.structure, points, patch)
    assert np.allclose(weights[:, 0], weights[:, 1])
    assert np.ptp(weights, axis=1).max() > 0.5


def test_banks_prefer_different_waters_and_timber_can_live_outside_woods() -> None:
    survey = supplied(Scale(bounds=(0, 0, 120000, 90000), cylindrical=False))
    patch = survey.country.read(
        np.array([5000.0, 5000.0, 5000.0, 50000.0, 50000.0]), np.full(5, 45000.0)
    )
    depths = np.array([-17.0, -32.0, -7.0, 120.0, 120.0])
    patch = replace(
        patch,
        habitat=replace(patch.habitat, elevation=depths),
        warmth=np.array([22.0, 15.0, 26.0, 14.0, 14.0]),
        exposure=np.array([0.18, 0.72, 0.51, 0.0, 0.0]),
        wooded=np.array([0.0, 0.0, 0.0, 0.0, 1.0]),
    )
    pearl, dye, coral = (s.weight(patch) for s in SEA)
    assert pearl.item(0) > dye.item(0)
    assert dye.item(1) > coral.item(1)
    assert coral.item(2) > pearl.item(2)
    rough = replace(patch, exposure=np.ones(5))
    assert SEA[0].weight(rough).item(0) < pearl.item(0) / 2
    cold = replace(patch, warmth=np.zeros(5))
    assert SEA[2].weight(cold).item(2) < coral.item(2) / 2
    wood = TIMBER[0].weight(patch)
    assert wood.item(4) > wood.item(3) > 0
