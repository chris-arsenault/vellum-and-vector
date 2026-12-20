"""Behavior of the physical libraries shared with native generation."""

from atlas.generation.materials.crust import CRUSTS, Crust, LandCrust, Share
from atlas.generation.materials.rock import ROCKS, MagicSystem, Rock


def test_rock_identities_and_transformations() -> None:
    assert list(ROCKS) == list(Rock)
    assert list(CRUSTS) == list(Crust)
    assert {r.made_by for r in ROCKS.values() if r.made_by} == set(MagicSystem)
    assert ROCKS[Rock.SANDSTONE].under_heat == Rock.QUARTZITE
    assert ROCKS[Rock.LIMESTONE].under_heat == Rock.MARBLE


def test_rock_ground_and_transport() -> None:
    ordinary = ROCKS[Rock.STRATA]
    basalt = ROCKS[Rock.BASALT]
    shale = ROCKS[Rock.SHALE]
    granite = ROCKS[Rock.GRANITE]
    limestone = ROCKS[Rock.LIMESTONE]
    sandstone = ROCKS[Rock.SANDSTONE]
    assert ordinary.weathering == ordinary.carries_fire == 1
    assert basalt.weathering > granite.weathering
    assert basalt.carries_fire > ROCKS[Rock.GNEISS].carries_fire
    assert basalt.mafic
    assert not granite.mafic
    assert sandstone.weathered_texture > shale.weathered_texture
    assert limestone.permeability > shale.permeability
    assert limestone.residue < sandstone.residue
    assert limestone.calcareous
    assert not granite.calcareous
    assert ROCKS[Rock.QUARTZITE].exposure > shale.exposure


def test_bed_order_controls_waterfall_contacts() -> None:
    shale, sandstone = ROCKS[Rock.SHALE], ROCKS[Rock.SANDSTONE]
    granite, limestone = ROCKS[Rock.GRANITE], ROCKS[Rock.LIMESTONE]
    assert sandstone.caprock_undercutting(shale) > shale.caprock_undercutting(sandstone)
    assert sandstone.caprock_undercutting(shale) > granite.caprock_undercutting(granite) + 0.35
    assert granite.massive_cliff_habit > sandstone.massive_cliff_habit + 0.3
    assert ROCKS[Rock.BASALT].fracture_slot_habit > shale.fracture_slot_habit + 0.35
    assert limestone.contact_travertine(granite) > granite.contact_travertine(limestone) > 0
    assert granite.travertine_habit == 0


def test_crust_exposure_and_suite_order() -> None:
    shield = CRUSTS[Crust.SHIELD]
    basin = CRUSTS[Crust.SEDIMENTARY]
    assert isinstance(shield, LandCrust)
    assert isinstance(basin, LandCrust)
    assert shield.exposure > basin.exposure + 0.25
    assert CRUSTS[Crust.OCEAN_BASALT].escarpment_exposure == 0 < basin.escarpment_exposure
    assert basin.intervals[0][1] == Rock.SANDSTONE
    assert basin.intervals[-1][1] == Rock.STRATA
    assert shield.intervals[-1][1] == Rock.GRANITE


def test_deeper_burial_remakes_more_of_a_pile() -> None:
    shale = {Rock.SHALE: 1.0}
    shallow = {s.key: s.share for s in Share.remade(shale, (0.8, 0.2))}
    deep = {s.key: s.share for s in Share.remade(shale, (0.2, 0.8))}
    assert shallow[Rock.SLATE] > deep[Rock.SLATE]
    assert deep[Rock.SCHIST] > shallow[Rock.SCHIST]
    assert sum(deep.values()) == sum(shallow.values()) == 1.0


def test_a_mountain_belt_keeps_the_marble_and_quartzite_of_its_old_seas() -> None:
    belt = CRUSTS[Crust.METAMORPHIC]
    assert isinstance(belt, LandCrust)
    assert {s.key for s in belt.suite} == {
        Rock.SLATE,
        Rock.SCHIST,
        Rock.GNEISS,
        Rock.MARBLE,
        Rock.QUARTZITE,
    }
