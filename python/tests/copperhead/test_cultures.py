"""Unit tests proving causal directions and contract invariants for lean M1 cultures."""

from collections import Counter
from dataclasses import replace
from uuid import UUID

import numpy as np
from shapely import box

from atlas.generation.copperhead.catalogues.cultures.controls import CultureControls, OriginRequest
from atlas.generation.copperhead.catalogues.cultures.land import (
    Access,
    Craft,
    Ground,
    Land,
    Weather,
)
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.processes.cultures import settle
from atlas.generation.copperhead.processes.cultures.chain import develop
from atlas.generation.copperhead.processes.cultures.chance import Luck
from atlas.generation.copperhead.processes.cultures.diffusion import diffuse_memes, shape_affinity
from atlas.generation.copperhead.processes.cultures.livelihood import (
    initial_affinity,
    initial_livelihood,
)
from atlas.generation.copperhead.processes.cultures.magic import step_magic
from atlas.generation.copperhead.products.cultures.people import Tie
from atlas.generation.copperhead.products.cultures.survey import Survey
from atlas.generation.copperhead.products.cultures.traits import (
    Affinity,
    Government,
    HouseWalls,
    NeighborLink,
    PresenceRole,
    Relation,
)
from atlas.generation.copperhead.scale import Scale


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


def _world_view(seed: int) -> View:
    return View(Scale(bounds=(-2e6, -2e6, 2e6, 2e6)), box(-2e6, -2e6, 2e6, 2e6), seed)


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
    cultures = settle(_world_view(23), survey, seed=23, options=CultureControls())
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
    cultures = settle(_world_view(11), survey, seed=11, options=controls)
    found = {item.id: item for item in cultures.roster}
    pinned_ids = {subject.id for subject in cultures.origins.resolved if subject.pinned}
    assert oid in found
    assert oid in pinned_ids
    assert found[oid].name == "Vaelor"
    assert found[oid].major is True
    assert "metal" in found[oid].people.affinity.resources


def test_first_class_faiths_spread_schism_and_keep_minorities() -> None:
    survey = _survey(28)
    cultures = settle(_world_view(23), survey, seed=23, options=CultureControls())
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
    assert any(item.craft is Craft.SALT for item in magic_res.practised())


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
    cultures = settle(_world_view(23), survey, seed=23, options=CultureControls())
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
