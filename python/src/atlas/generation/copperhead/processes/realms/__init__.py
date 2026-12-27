"""M3 Ways, Trade & Realms: 4-pass multimodal corridors, resource trade flows and polities."""

from dataclasses import dataclass, field, replace

from atlas.generation.copperhead.catalogues.realms import RealmsControls
from atlas.generation.copperhead.families import realms as realm_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlements

from .ground import RealmGround
from .realms import RealmInputs, finalize_realms, form_realms
from .refine import RegionalRealmsContext
from .refine import refine_realms_and_ways as refine
from .roadwork import Joined, Relaid, Roadwork, Stretch
from .trade import compute_trade_flows
from .travel import build_travel_network
from .ways import upgrade_ways

__all__ = [
    "Joined",
    "RealmsRun",
    "RegionalRealmsContext",
    "Relaid",
    "Roadwork",
    "Stretch",
    "build",
    "refine",
]


@dataclass(frozen=True)
class RealmsRun:
    """Seed and authoring controls for one M3 Ways, Trade & Realms pass."""

    seed: int
    controls: RealmsControls = field(default_factory=RealmsControls)


def build(
    view: View,
    ground: RealmGround,
    settlements: Settlements,
    cultures: Cultures,
    run: RealmsRun,
) -> tuple[Ways, Realms]:
    """Run Pass 1 (travel) -> Pass 2 (trade) -> Pass 3 (realms) -> Pass 4 (ways & reach)."""
    seed, controls = run.seed, run.controls
    travel = build_travel_network(ground, settlements, seed, controls)
    trade = compute_trade_flows(ground, settlements, cultures, travel, (seed, controls))
    inputs = RealmInputs(ground, settlements, cultures, travel, trade, controls)
    initial = form_realms(inputs, seed)

    # Pass 4: upgrade corridors by trade + imperial backing, refresh trade on upgraded roads,
    # then run one bounded reach update so imperial highways genuinely pull trade & borders.
    _, upgraded_days, _, road_boosts = upgrade_ways(settlements, travel, trade, initial, seed)
    upgraded_travel = replace(travel, travel_days=upgraded_days)
    upgraded_trade = compute_trade_flows(
        ground,
        settlements,
        cultures,
        upgraded_travel,
        (seed, controls),
    )
    upgraded_inputs = RealmInputs(
        ground, settlements, cultures, upgraded_travel, upgraded_trade, controls
    )
    updated = form_realms(
        upgraded_inputs,
        seed,
        effective_days=upgraded_days,
        road_boosts=road_boosts,
    )
    final_ways, _, final_quality, _ = upgrade_ways(
        settlements, travel, upgraded_trade, updated, seed
    )

    way_subjects = tuple(realm_family.known_way(way, geom) for way, geom in final_ways)
    ways_product = Ways(
        routes=realm_family.establish_ways(view, way_subjects),
        ledgers=upgraded_trade.ledgers,
    )

    way_qualities = tuple(way.quality for way, _ in final_ways)
    finalized = finalize_realms(
        upgraded_inputs,
        updated,
        final_quality,
        seed=seed,
        way_qualities=way_qualities,
    )
    realm_subjects = tuple(
        realm_family.known_realm(realm, territory, pinned=pinned)
        for realm, territory, pinned in finalized.realms
    )
    resolved = tuple(settlements.places.resolved)
    unclaimed = tuple(resolved[idx].id for idx in updated.unclaimed_indices)
    realms_product = Realms(
        polities=realm_family.establish_realms(view, realm_subjects),
        unclaimed_ids=unclaimed,
        local_cultures=finalized.local_cultures,
        local_faiths=finalized.local_faiths,
    )
    return ways_product, realms_product
