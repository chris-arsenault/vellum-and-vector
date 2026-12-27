"""Unit tests proving causal directions and contract invariants for lean M1 cultures."""

from collections import Counter
from dataclasses import replace
from uuid import UUID

import numpy as np
import pytest
from pydantic import ValidationError
from shapely import box

from atlas.generation import checkpoint
from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls, OriginRequest
from atlas.generation.copperhead.catalogues.cultures.domains import LIVINGS, MAGIC_TRADITIONS
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.families import peoples as people_family
from atlas.generation.copperhead.families.resolution import View, addressable
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.processes.cultures import refine as refine_cultures
from atlas.generation.copperhead.processes.cultures import settle
from atlas.generation.copperhead.processes.cultures.chain import develop
from atlas.generation.copperhead.processes.cultures.chance import Luck
from atlas.generation.copperhead.processes.cultures.diffusion import diffuse_memes, shape_affinity
from atlas.generation.copperhead.processes.cultures.livelihood import (
    initial_affinity,
    initial_livelihood,
    step_livelihood,
)
from atlas.generation.copperhead.processes.cultures.magic import step_magic
from atlas.generation.copperhead.processes.cultures.sampling import Atlas
from atlas.generation.copperhead.products.cultures.people import Cultures, Tie
from atlas.generation.copperhead.products.cultures.survey import Survey
from atlas.generation.copperhead.products.cultures.traits import (
    Admission,
    Affinity,
    Government,
    HouseWalls,
    NeighborLink,
    PresenceRole,
    Relation,
)
from atlas.generation.copperhead.scale import Quality, Scale
from atlas.generation.materials.rock import MagicSystem


def _land(
    weather: Weather | None = None,
    ground: Ground | None = None,
    access: Access | None = None,
    magic: tuple[tuple[Craft, float], ...] = (),
) -> Land:
    return Land(
        weather=weather or Weather(warmth_c=15.0, season_c=16.0, rain_m=1.1, aridity=0.2),
        ground=ground
        or Ground(
            fertility=0.7,
            height_m=200.0,
            relief_m=100.0,
            wooded=0.2,
            stone=0.2,
            metal=0.1,
            clay=0.3,
        ),
        access=access or Access(coast=0.0, river=0.3, beasts=0.2),
        magic=magic,
    )


def _survey(count: int = 24) -> Survey:
    variants = (
        _land(
            ground=Ground(0.85, 100.0, 60.0, 0.1, 0.2, 0.1, 0.4),
            access=Access(0.0, 0.7, 0.1),
            magic=((Craft.HALLOWED, 0.5),),
        ),
        _land(
            weather=Weather(18.0, 22.0, 0.35, 0.72),
            ground=Ground(0.25, 250.0, 120.0, 0.05, 0.3, 0.1, 0.2),
            magic=((Craft.SALT, 0.6),),
        ),
        _land(
            weather=Weather(16.0, 10.0, 1.3, 0.15),
            access=Access(0.95, 0.2, 0.2),
            magic=((Craft.PRESSURE, 0.6),),
        ),
        _land(
            weather=Weather(12.0, 14.0, 1.4, 0.10),
            ground=Ground(0.55, 180.0, 150.0, 0.85, 0.2, 0.1, 0.3),
            magic=((Craft.GREENWOOD, 0.6),),
        ),
        _land(
            ground=Ground(0.20, 800.0, 900.0, 0.2, 0.85, 0.85, 0.2),
            magic=((Craft.FIRE, 0.7),),
        ),
        _land(
            weather=Weather(-2.0, 24.0, 0.6, 0.35),
            ground=Ground(0.20, 600.0, 600.0, 0.2, 0.6, 0.2, 0.1),
            magic=((Craft.AURORA, 0.7),),
        ),
        _land(
            weather=Weather(22.0, 12.0, 1.2, 0.1),
            ground=Ground(0.65, 150.0, 100.0, 0.3, 0.2, 0.1, 0.3),
            magic=((Craft.VEIL, 0.7),),
        ),
    )
    lands = tuple(variants[i % len(variants)] for i in range(count))
    angles = np.linspace(0.0, 2 * np.pi, count, endpoint=False)
    radii = 600_000.0 + 250_000.0 * (np.arange(count) % 3)
    pts = np.asarray(
        np.column_stack([radii * np.cos(angles), radii * np.sin(angles)]), dtype=np.float64
    )
    dx = pts[:, 0:1] - pts[:, 0:1].T
    dy = pts[:, 1:2] - pts[:, 1:2].T
    travel_km = np.asarray(np.hypot(dx, dy) / 1000.0, dtype=np.float64)
    return Survey(lands=lands, travel_km=travel_km, points=pts, area_km2=6_000_000.0)


def _world_view() -> View:
    return View(Scale(bounds=(-2e6, -2e6, 2e6, 2e6)), box(-2e6, -2e6, 2e6, 2e6), None)


def test_livelihood_responds_to_country_and_cultural_affinity() -> None:
    luck = Luck(7, 0, "t")
    grain_land = _land(
        ground=Ground(0.9, 100.0, 50.0, 0.05, 0.2, 0.1, 0.3),
        access=Access(0.0, 0.8, 0.1),
    )
    steppe = _land(
        weather=Weather(14.0, 24.0, 0.4, 0.75),
        ground=Ground(0.2, 200.0, 80.0, 0.02, 0.2, 0.1, 0.2),
        access=Access(0.0, 0.05, 0.3),
    )
    coast = _land(
        ground=Ground(0.15, 20.0, 40.0, 0.1, 0.2, 0.1, 0.2),
        access=Access(0.95, 0.2, 0.1),
    )
    mine_land = _land(ground=Ground(0.1, 900.0, 1000.0, 0.1, 0.8, 0.9, 0.2))

    farm = initial_livelihood(grain_land, initial_affinity(grain_land, luck), luck)
    herd = initial_livelihood(steppe, initial_affinity(steppe, luck), luck)
    maritime = Affinity(16.0, 14.0, 0.2, water_bias=0.95, elevation_bias=0.1, resources=("sea",))
    highland = Affinity(6.0, 14.0, 0.2, water_bias=0.1, elevation_bias=0.95, resources=("metal",))
    fish = initial_livelihood(coast, maritime, luck)
    mine = initial_livelihood(mine_land, highland, luck)

    assert farm.share("grain") > herd.share("grain")
    assert herd.share("herds") > farm.share("herds")
    assert fish.share("fishing") > farm.share("fishing")
    assert mine.share("mining") > farm.share("mining")


def test_settle_produces_unique_names_diverse_majors_and_blended_voices() -> None:
    survey = _survey(28)
    cultures = settle(_world_view(), survey, seed=23, options=CultureControls())
    roster = cultures.roster

    assert len(roster) >= 10
    names = [item.name for item in roster]
    assert len(names) == len(set(names)), "Duplicate people names generated"

    majors = [item for item in roster if item.major]
    assert 5 <= len(majors) <= 8
    major_roots = Counter(item.people.root for item in majors)
    assert len(major_roots) >= 5
    assert major_roots.most_common(1)[0][1] <= max(3, len(majors) // 2)

    assert any(item.people.language.blend for item in roster), "Expected NameForge contact blends"
    for item in roster:
        facts = item.facts()
        assert len(item.people.domain_vector()) == 28
        assert "dominantLivelihood" in facts
        assert "languageProfile" in facts
        assert "resourceFocus" in facts
        assert "houseWalls" in facts
        assert "presenceRole" in facts
        assert item.hooks


def test_authored_origin_affinity_is_preserved_and_pinned() -> None:
    survey = _survey(20)
    oid = UUID("11111111-2222-3333-4444-555555555555")
    controls = CultureControls(
        origins=(
            OriginRequest(
                id=oid,
                point=(600_000.0, 0.0),
                name="Vaelor",
                major=True,
                warmth_c=4.0,
                water_bias=0.85,
                resource_focus=("metal", "stone"),
            ),
        )
    )
    cultures = settle(_world_view(), survey, seed=11, options=controls)
    found = {item.id: item for item in cultures.roster}
    pinned_ids = {subject.id for subject in cultures.origins.resolved if subject.pinned}
    assert oid in found
    assert oid in pinned_ids
    assert found[oid].name == "Vaelor"
    assert found[oid].major is True
    assert "metal" in found[oid].people.affinity.resources


def test_first_class_faiths_spread_schism_and_keep_minorities() -> None:
    survey = _survey(28)
    cultures = settle(_world_view(), survey, seed=23, options=CultureControls())
    roster = cultures.roster
    faiths = {f.id: f for f in cultures.faiths}

    assert len(faiths) >= 4
    faith_names = [f.name for f in cultures.faiths]
    assert len(faith_names) == len(set(faith_names)), "Duplicate faith names"

    for item in roster:
        primary = faiths[item.people.faith.primary]
        assert item.people.faith.burial is primary.burial

    adherents = Counter(item.people.faith.primary for item in roster)
    assert adherents.most_common(1)[0][1] >= 2
    assert adherents.most_common(1)[0][1] < len(roster), (
        "Single faith should not swallow entire world"
    )

    saw_minority = False
    saw_schism = False
    saw_cross_root = False
    for s in range(1, 9):
        soc = develop(survey, seed=s, options=CultureControls())
        if any(len(p.faith.shares) >= 2 for p in soc.people.values()):
            saw_minority = True
        if any(f.parent is not None for f in soc.faiths.values()):
            saw_schism = True
        roots_by_faith: dict[UUID, set[UUID]] = {}
        for p in soc.people.values():
            roots_by_faith.setdefault(p.faith.primary, set()).add(p.root)
        if any(len(roots) >= 2 for roots in roots_by_faith.values()):
            saw_cross_root = True
    assert saw_minority
    assert saw_schism
    assert saw_cross_root


def test_magic_responds_to_craft_media() -> None:
    survey = _survey(28)
    society = develop(survey, seed=5, options=CultureControls())
    active = {craft for person in society.people.values() for craft in person.active_crafts}
    assert len(active) >= 4

    sample_person = next(iter(society.people.values()))
    salt_land = _land(
        weather=Weather(20.0, 18.0, 0.3, 0.7),
        access=Access(0.6, 0.1, 0.1),
        magic=((Craft.SALT, 0.9),),
    )
    salt_p = replace(
        sample_person,
        land=salt_land,
        faith=replace(sample_person.faith, jealous=False),
        homeland=replace(sample_person.homeland, closure=0.1),
    )
    magic_res, _ = step_magic(salt_p, era=3, luck=Luck(1, 3, "salt"), foe_crafts=frozenset())
    assert Craft is MagicSystem
    assert Craft.SALT.value == "salt"
    assert any(item.craft is Craft.SALT for item in magic_res.practised())
    assert magic_res.pervasive_key in (None, "salt")


def test_authority_rises_more_on_stored_grain_than_mobile_steppe() -> None:
    survey = _survey(28)
    peoples = [
        p
        for s in range(6, 10)
        for p in develop(survey, seed=s, options=CultureControls()).people.values()
    ]
    grain_levels = [p.authority.levels for p in peoples if p.livelihood.dominant == "grain"]
    herds_levels = [p.authority.levels for p in peoples if p.livelihood.dominant == "herds"]
    assert grain_levels
    assert herds_levels
    assert sum(grain_levels) / len(grain_levels) > sum(herds_levels) / len(herds_levels)
    assert any(p.authority.form in (Government.LORDS, Government.OFFICERS) for p in peoples)
    assert len({p.built.walls for p in peoples}) >= 3
    assert all(isinstance(p.built.walls, HouseWalls) for p in peoples)


def test_dag_authority_and_trade_reshape_affinity() -> None:
    survey = _survey(28)
    society = develop(survey, seed=4, options=CultureControls())
    base = next(iter(society.people.values()))
    faith = society.faiths[base.faith.primary]

    neutral_aff = Affinity(
        15.0, 14.0, 0.2, water_bias=0.2, elevation_bias=0.2, resources=(), inertia=1.0
    )
    highland_lord = replace(
        base,
        land=_land(ground=Ground(0.4, 800.0, 900.0, 0.2, 0.7, 0.5, 0.2)),
        affinity=neutral_aff,
        authority=replace(base.authority, form=Government.LORDS, levels=2),
        war=replace(base.war, frequency=0.5),
    )
    shaped_lord, _ = shape_affinity(highland_lord, faith, era=4, luck=Luck(7, 4, "lord"))
    assert shaped_lord.elevation_bias > neutral_aff.elevation_bias
    assert "stone" in shaped_lord.resources

    merchant_council = replace(
        base,
        land=_land(
            access=Access(0.7, 0.5, 0.1), ground=Ground(0.5, 50.0, 40.0, 0.3, 0.2, 0.6, 0.3)
        ),
        affinity=neutral_aff,
        authority=replace(base.authority, form=Government.COUNCIL, levels=0),
        trade=replace(base.trade, openness=0.75, broker_share=0.35),
        war=replace(base.war, frequency=0.05),
    )
    shaped_merch, _ = shape_affinity(merchant_council, faith, era=4, luck=Luck(7, 4, "merch"))
    assert shaped_merch.water_bias > neutral_aff.water_bias
    assert shaped_merch.inertia < neutral_aff.inertia
    assert len(shaped_merch.resources) >= 1


def test_anisotropic_diffusion_conducts_across_open_trade_and_halts_at_closed_war() -> None:
    survey = _survey(20)
    society = develop(survey, seed=3, options=CultureControls())
    sample = list(society.people.values())[:3]
    a, b, c = sample[0], sample[1], sample[2]

    donor = replace(
        a,
        war=replace(a.war, riding=0.95),
        trade=replace(a.trade, openness=0.90),
        homeland=replace(a.homeland, closure=0.05),
        livelihood=replace(a.livelihood, techniques=frozenset({"smelting", "seafaring"})),
    )
    open_nb = replace(
        b,
        affinity=replace(b.affinity, inertia=1.0),
        war=replace(b.war, riding=0.0),
        homeland=replace(b.homeland, closure=0.05),
        trade=replace(
            b.trade,
            openness=0.70,
            links=(
                NeighborLink(
                    donor.id,
                    Relation.SWORN_MARKET,
                    trade=0.85,
                    hostility=0.0,
                    marriage=0.5,
                    kin=False,
                ),
            ),
        ),
        livelihood=replace(b.livelihood, techniques=frozenset()),
    )
    closed_foe = replace(
        c,
        war=replace(c.war, riding=0.0),
        homeland=replace(c.homeland, closure=0.95),
        trade=replace(
            c.trade,
            openness=0.10,
            links=(
                NeighborLink(
                    donor.id, Relation.WAR, trade=0.0, hostility=0.95, marriage=0.0, kin=False
                ),
            ),
        ),
        livelihood=replace(c.livelihood, techniques=frozenset()),
    )
    ties = (
        Tie(donor.id, open_nb.id, border=True, strength=0.9, since=1),
        Tie(donor.id, closed_foe.id, border=True, strength=0.9, since=1),
    )
    after = diffuse_memes(
        {donor.id: donor, open_nb.id: open_nb, closed_foe.id: closed_foe}, ties, era=5, seed=11
    )

    assert after[open_nb.id].war.riding > after[closed_foe.id].war.riding + 0.15
    assert after[open_nb.id].trade.openness > after[closed_foe.id].trade.openness + 0.40


def test_state_war_and_inequality_maintain_off_diagonal_archetypes() -> None:
    survey = _survey(28)
    peoples = [
        p
        for s in range(1, 9)
        for p in develop(survey, seed=s, options=CultureControls()).people.values()
    ]
    peaceful_states = [p for p in peoples if p.authority.levels >= 2 and p.war.frequency < 0.28]
    warlike_decentral = [p for p in peoples if p.authority.levels <= 1 and p.war.frequency >= 0.28]
    low_ineq_states = [
        p for p in peoples if p.authority.levels >= 2 and p.authority.inequality < 0.42
    ]
    assert peaceful_states, "Expected peaceful multi-level states"
    assert warlike_decentral, "Expected decentralized raiding/feuding peoples"
    assert low_ineq_states, "Expected civic/checked states with moderate inequality"


def test_roster_wipes_prehistory_map_except_isolationist_and_authored_hints() -> None:
    survey = _survey(28)
    cultures = settle(_world_view(), survey, seed=23, options=CultureControls())
    roles = Counter(item.role for item in cultures.roster)
    assert len(roles) >= 2
    for item in cultures.roster:
        assert item.hearth is not None
        if item.role is not PresenceRole.ISOLATIONIST:
            assert item.hearth.point is None
        else:
            assert item.hearth.point is not None
    for ended in cultures.gone:
        assert not ended.name.startswith(("Founder-", "Branch-"))


def test_regional_refinement_preserves_world_cast_and_branches_local_folk_and_sects() -> None:
    survey = _survey(28)
    world_view = _world_view()
    world_cultures = settle(world_view, survey, seed=23, options=CultureControls())

    step = 25_000.0
    xs = np.arange(-500_000.0, 500_000.0, step, dtype=np.float64)
    ys = np.arange(-400_000.0, 400_000.0, step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    dry = (np.abs(xx) < 420_000.0) & (np.abs(yy) < 340_000.0)
    marine = ~dry
    ridge = np.exp(-(((xx + 180_000.0) / 110_000.0) ** 2))
    heights = np.where(dry, 160.0 + 1150.0 * ridge, -300.0)
    magic = {c: np.zeros_like(heights) for c in Craft}
    magic[Craft.HALLOWED] = np.where(dry & (ridge > 0.45), 0.85, 0.0)

    child_atlas = Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full_like(heights, 14.0),
            "season_c": np.full_like(heights, 15.0),
            "rain_m": np.full_like(heights, 1.0),
            "aridity": np.where(xx > 150_000.0, 0.72, 0.18),
        },
        ground={
            "fertility": np.where(dry, 0.65, 0.0),
            "wooded": np.where(dry & (yy < -80_000.0), 0.80, 0.20),
            "stone": np.where(dry, np.clip(0.25 + 0.65 * ridge, 0.0, 1.0), 0.0),
            "clay": np.where(dry, 0.35, 0.0),
            "metal": np.where(dry, 0.30, 0.0),
        },
        access={
            "coast": marine.astype(float),
            "river": np.where(dry & (np.abs(yy) < 60_000.0), 0.80, 0.10),
            "beasts": np.where(dry, 0.15, 0.0),
        },
        magic=magic,
    )
    child_bounds = (-500_000.0, -400_000.0, 500_000.0, 400_000.0)
    child_view = View(Scale(bounds=child_bounds), box(*child_bounds), None)
    refined = refine_cultures(child_view, world_cultures, child_atlas, seed=23)

    world_ids = {item.id for item in world_cultures.roster}
    refined_ids = {item.id for item in refined.roster}
    assert world_ids.issubset(refined_ids)
    assert {f.id for f in world_cultures.faiths}.issubset({f.id for f in refined.faiths})

    branches = [item for item in refined.roster if item.id not in world_ids]
    assert branches, "Expected at least one regional folk branch on zoomed child map"
    assert len({item.name for item in refined.roster}) == len(refined.roster)
    for branch in branches:
        assert branch.major is False
        assert branch.parent in world_ids
        assert branch.hearth is not None
        assert branch.hearth.point is not None

    new_sects = [f for f in refined.faiths if f.id not in {wf.id for wf in world_cultures.faiths}]
    assert any(sect.admission is Admission.LOCAL for sect in new_sects)


def _child_atlas_for(bounds: tuple[float, float, float, float], step: float) -> Atlas:
    xs = np.arange(bounds[0], bounds[2], step, dtype=np.float64)
    ys = np.arange(bounds[1], bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    dry = np.ones_like(xx, dtype=bool)
    marine = np.zeros_like(xx, dtype=bool)
    cx = 0.5 * (bounds[0] + bounds[2])
    cy = 0.5 * (bounds[1] + bounds[3])
    span = max(1.0, bounds[2] - bounds[0])
    ridge = np.exp(-(((xx - (cx - 0.18 * span)) / (0.12 * span)) ** 2))
    heights = 140.0 + 1100.0 * ridge
    magic = {c: np.zeros_like(heights) for c in Craft}
    magic[Craft.HALLOWED] = np.where(ridge > 0.50, 0.85, 0.0)
    return Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full_like(heights, 15.0),
            "season_c": np.full_like(heights, 14.0),
            "rain_m": np.full_like(heights, 1.0),
            "aridity": np.where(xx > cx + 0.15 * span, 0.75, 0.18),
        },
        ground={
            "fertility": np.full_like(heights, 0.65),
            "wooded": np.where(yy < cy - 0.12 * span, 0.82, 0.22),
            "stone": np.clip(0.25 + 0.65 * ridge, 0.0, 1.0),
            "clay": np.full_like(heights, 0.35),
            "metal": np.full_like(heights, 0.30),
        },
        access={
            "coast": np.zeros_like(heights),
            "river": np.where(np.abs(yy - cy) < 0.08 * span, 0.82, 0.12),
            "beasts": np.full_like(heights, 0.15),
        },
        magic=magic,
    )


def test_culture_offscreen_hearth_reach_quality_refinement_pins_and_checkpoint() -> None:
    survey = _survey(24)
    bounds = (-2e6, -2e6, 2e6, 2e6)
    draft_view = View(Scale(bounds=bounds, quality=Quality.DRAFT), box(*bounds), None)
    offscreen_id = UUID("11111111-aaaa-4bbb-8ccc-000000000001")
    world_cultures = settle(
        draft_view,
        survey,
        seed=23,
        options=CultureControls(
            origins=(
                OriginRequest(
                    id=offscreen_id,
                    point=(-650_000.0, 0.0),
                    name="Outreach",
                    major=True,
                ),
            )
        ),
    )

    # Off-screen hearth just outside crop survives Family.within via Effect(kind="hearth").
    crop_bounds = (-500_000.0, -400_000.0, 500_000.0, 400_000.0)
    crop_view = View(Scale(bounds=crop_bounds, quality=Quality.DRAFT), box(*crop_bounds), None)
    carried = people_family.refine(crop_view, world_cultures)
    carried_ids = {s.id for s in carried.origins.resolved}
    assert offscreen_id in carried_ids
    assert addressable(carried.origins)

    # Raising quality DRAFT -> FINE at identical bounds refines without a zoom ratio gate.
    fine_view = View(Scale(bounds=bounds, quality=Quality.FINE), box(*bounds), None)
    fine_atlas = _child_atlas_for(bounds, 80_000.0)
    regional_pin_id = UUID("11111111-aaaa-4bbb-8ccc-000000000002")
    fine_refined = refine_cultures(
        fine_view,
        world_cultures,
        fine_atlas,
        seed=23,
        options=CultureControls(
            origins=(
                OriginRequest(
                    id=regional_pin_id,
                    point=(120_000.0, -80_000.0),
                    name="Pinfolk",
                    major=False,
                ),
            )
        ),
    )
    assert any(
        item.id == regional_pin_id and item.name == "Pinfolk" for item in fine_refined.roster
    )
    assert any(s.id == regional_pin_id and s.pinned for s in fine_refined.origins.resolved)
    assert len(fine_refined.roster) > len(world_cultures.roster) + 1

    # Far-away regional branches dropped by origins.within are also dropped from roster.
    far_bounds = (1_400_000.0, 1_400_000.0, 1_900_000.0, 1_900_000.0)
    far_view = View(Scale(bounds=far_bounds, quality=Quality.FINE), box(*far_bounds), None)
    far_atlas = _child_atlas_for(far_bounds, 20_000.0)
    far_refined = refine_cultures(far_view, fine_refined, far_atlas, seed=23)
    far_origin_ids = {s.id for s in far_refined.origins.resolved}
    for item in far_refined.roster:
        if item.people.birth.split_cause.startswith("regional_"):
            assert item.id in far_origin_ids

    # Checkpoint round-trip preserves Cultures product and CultureControls.
    decoded = checkpoint.decode(checkpoint.encode(fine_refined))
    assert isinstance(decoded, Cultures)
    assert {item.id for item in decoded.roster} == {item.id for item in fine_refined.roster}
    assert {s.id for s in decoded.origins.resolved} == {s.id for s in fine_refined.origins.resolved}


def test_culture_controls_validation_and_domain_catalogue_metadata() -> None:
    # CamelCase alias support and strict numeric bounds.
    ctrl = CultureControls.model_validate(
        {
            "origins": [
                {
                    "id": "11111111-2222-3333-4444-555555555555",
                    "point": [100.0, 200.0],
                    "name": "Aurelians",
                    "warmthC": 18.0,
                    "waterBias": 0.6,
                    "elevationBias": 0.2,
                    "resourceFocus": ["metal"],
                }
            ]
        }
    )
    assert ctrl.origins[0].warmth_c == 18.0
    assert ctrl.origins[0].water_bias == 0.6

    with pytest.raises(ValidationError):
        OriginRequest(
            id=UUID("11111111-2222-3333-4444-555555555555"),
            point=(float("nan"), 0.0),
            name="Bad",
        )
    with pytest.raises(ValidationError):
        OriginRequest(
            id=UUID("11111111-2222-3333-4444-555555555555"),
            point=(0.0, 0.0),
            name="Bad",
            water_bias=-0.1,
        )

    assert all(way.key and way.name and way.about for way in LIVINGS)
    assert all(trad.key and trad.name and trad.about for trad in MAGIC_TRADITIONS)


def test_livelihood_mining_carrying_and_balanced_presence_roles() -> None:
    luck = Luck(19, 0, "livelihood")
    flat_farm = _land(
        ground=Ground(0.90, 80.0, 40.0, 0.05, 0.15, 0.05, 0.35),
        access=Access(0.0, 0.75, 0.1),
    )
    ore_highland = _land(
        weather=Weather(4.0, 16.0, 0.7, 0.25),
        ground=Ground(0.15, 1100.0, 950.0, 0.15, 0.80, 0.85, 0.15),
        access=Access(0.0, 0.10, 0.15),
    )
    quarry_highland = _land(
        weather=Weather(5.0, 16.0, 0.7, 0.25),
        ground=Ground(0.20, 950.0, 900.0, 0.15, 0.82, 0.0, 0.15),
        access=Access(0.0, 0.10, 0.15),
    )
    arid_corridor = _land(
        weather=Weather(22.0, 18.0, 0.25, 0.82),
        ground=Ground(0.18, 120.0, 80.0, 0.04, 0.20, 0.05, 0.20),
        access=Access(0.75, 0.25, 0.10),
    )

    farm_live = initial_livelihood(flat_farm, initial_affinity(flat_farm, luck), luck)
    ore_live = initial_livelihood(ore_highland, initial_affinity(ore_highland, luck), luck)
    quarry_live = initial_livelihood(quarry_highland, initial_affinity(quarry_highland, luck), luck)
    assert ore_live.dominant == "mining"
    assert quarry_live.share("mining") > farm_live.share("mining") + 0.25

    survey = _survey(28)
    society = develop(survey, seed=23, options=CultureControls())
    sample = next(iter(society.people.values()))
    trader = replace(
        sample,
        land=arid_corridor,
        affinity=initial_affinity(arid_corridor, luck),
        livelihood=initial_livelihood(arid_corridor, initial_affinity(arid_corridor, luck), luck),
        trade=replace(sample.trade, openness=0.58),
    )
    for era in range(1, 5):
        next_live, next_aff, _ = step_livelihood(
            trader, era, Luck(19, era, "carry"), trade_pull=0.45
        )
        trader = replace(trader, livelihood=next_live, affinity=next_aff)
    assert trader.livelihood.share("carrying") > trader.livelihood.share("grain")
    assert trader.livelihood.share("carrying") > farm_live.share("carrying") + 0.15

    # Across multiple seeds, diaspora stays bounded well below 50% and mining emerges.
    role_counts: Counter[PresenceRole] = Counter()
    dom_counts: Counter[str] = Counter()
    for s in (1, 3, 7, 11, 17, 23):
        cultures = settle(_world_view(), survey, seed=s, options=CultureControls())
        role_counts.update(item.role for item in cultures.roster)
        dom_counts.update(item.people.livelihood.dominant for item in cultures.roster)

    total = sum(role_counts.values())
    assert role_counts[PresenceRole.DIASPORA] / total < 0.45
    assert role_counts[PresenceRole.REGIONAL] / total >= 0.20
    assert role_counts[PresenceRole.ISOLATIONIST] >= 3
    assert len(role_counts) >= 3
    assert dom_counts["mining"] >= 3


def _world_ground_atlas(bounds: tuple[float, float, float, float], step: float) -> Atlas:
    """Continuous world-coordinate terrain & magic so nested and direct crops see identical ground."""
    xs = np.arange(bounds[0], bounds[2], step, dtype=np.float64)
    ys = np.arange(bounds[1], bounds[3], step, dtype=np.float64)
    xx, yy = np.meshgrid(xs, ys)
    dry = np.ones_like(xx, dtype=bool)
    marine = np.zeros_like(xx, dtype=bool)
    peak_a = np.exp(-(((xx - 4_740_000.0) ** 2 + (yy - 1_490_000.0) ** 2) / (65_000.0**2)))
    peak_b = np.exp(-(((xx - 4_835_000.0) ** 2 + (yy - 1_485_000.0) ** 2) / (55_000.0**2)))
    ridge = np.maximum(peak_a, peak_b)
    heights = 180.0 + 1250.0 * ridge
    magic = {c: np.zeros_like(heights) for c in Craft}
    magic[Craft.HALLOWED] = np.clip(0.95 * ridge, 0.0, 1.0)
    return Atlas(
        grid=Grid(xs, ys, step),
        wraps=False,
        dry=dry,
        marine=marine,
        heights=heights,
        weather={
            "warmth_c": np.full_like(heights, 14.0),
            "season_c": np.full_like(heights, 15.0),
            "rain_m": np.full_like(heights, 1.0),
            "aridity": np.full_like(heights, 0.25),
        },
        ground={
            "fertility": np.full_like(heights, 0.55),
            "wooded": np.full_like(heights, 0.30),
            "stone": np.clip(0.25 + 0.70 * ridge, 0.0, 1.0),
            "clay": np.full_like(heights, 0.30),
            "metal": np.clip(0.15 + 0.65 * ridge, 0.0, 1.0),
        },
        access={
            "coast": np.zeros_like(heights),
            "river": np.full_like(heights, 0.25),
            "beasts": np.full_like(heights, 0.15),
        },
        magic=magic,
    )


def test_nested_and_direct_regional_refinement_share_rung_branches() -> None:
    world_bounds = (0.0, 0.0, 6_000_000.0, 3_000_000.0)
    region_5x_bounds = (4_169_136.0, 1_196_346.8, 5_369_136.0, 1_796_346.8)
    finer_25x_bounds = (4_649_136.0, 1_436_346.8, 4_889_136.0, 1_556_346.8)

    world_view = View(Scale(bounds=world_bounds), box(*world_bounds), None)
    view_5x = View(Scale(bounds=region_5x_bounds), box(*region_5x_bounds), None)
    view_25x = View(Scale(bounds=finer_25x_bounds), box(*finer_25x_bounds), None)

    world_cultures = settle(world_view, _survey(28), seed=23, options=CultureControls())
    rungs_1_to_5 = people_family.resolution_rungs(view_5x, world_cultures.origins)
    rungs_1_to_25 = people_family.resolution_rungs(view_25x, world_cultures.origins)

    atlas_5x = _world_ground_atlas(region_5x_bounds, step=20_000.0)
    atlas_25x = _world_ground_atlas(finer_25x_bounds, step=4_000.0)

    region_5x = refine_cultures(view_5x, world_cultures, atlas_5x, seed=23)
    rungs_5_to_25 = people_family.resolution_rungs(view_25x, region_5x.origins)
    assert (*rungs_1_to_5, *rungs_5_to_25) == rungs_1_to_25

    nested_25x = refine_cultures(view_25x, region_5x, atlas_25x, seed=23)
    direct_25x = refine_cultures(view_25x, world_cultures, atlas_25x, seed=23)

    nested_in_frame = {
        s.id: s.domain.name
        for s in nested_25x.origins.resolved
        if s.domain.people.birth.split_cause.startswith("regional_")
        and view_25x.frame.covers(s.centre)
    }
    direct_in_frame = {
        s.id: s.domain.name
        for s in direct_25x.origins.resolved
        if s.domain.people.birth.split_cause.startswith("regional_")
        and view_25x.frame.covers(s.centre)
    }

    assert nested_in_frame, "Expected regional folk branch inside 25x crop"
    assert nested_in_frame == direct_in_frame
