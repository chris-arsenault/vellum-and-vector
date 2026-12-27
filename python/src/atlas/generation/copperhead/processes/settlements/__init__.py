"""M2 Settlements: high-resolution multi-support siting and Age-of-Discovery cultural population."""

from shapely import Point

from atlas.generation.copperhead.catalogues.settlements import SettlementControls
from atlas.generation.copperhead.families import settlements as settlement_family
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.settlements import Settlements

from .ground import SettlementGround
from .loci import discover_candidates
from .populate import populate_settlements
from .refine import RegionalSettlementContext
from .refine import refine_settlements as refine
from .select import select_sites

__all__ = ["RegionalSettlementContext", "place", "refine"]


def place(
    view: View,
    ground: SettlementGround,
    cultures: Cultures,
    seed: int,
    controls: SettlementControls,
) -> Settlements:
    """Discover physical loci, resolve density-driven catchments and populate from M1 cultures."""
    candidates = discover_candidates(ground, seed, controls, resolve_m=view.scale.resolve_m)
    selected, corridors = select_sites(candidates, ground, seed, controls)
    populated = populate_settlements(selected, cultures, seed, chart=ground.effective_chart())
    point_by_id = {site.id: site.candidate.point for site in selected}
    pinned_ids = {site.id for site in selected if site.pinned}

    subjects = tuple(
        settlement_family.known(
            item,
            Point(point_by_id[item.id]),
            pinned=item.id in pinned_ids,
        )
        for item in populated
    )
    return Settlements(settlement_family.establish(view, subjects), corridors)
