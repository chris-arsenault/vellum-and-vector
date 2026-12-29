"""M6 Street generation processes: street-layout, local-holdings, premises and local-works."""

from __future__ import annotations

from collections.abc import Callable, Mapping
from uuid import UUID

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.street.controls import (
    LocalHoldingsControls,
    LocalWorksControls,
    PremisesControls,
)
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holdings,
    LocalWorks,
    Premises,
)

from .access import generate_access_network
from .grading import apply_feathered_grading
from .ground import StreetContext, StreetInputs, build_street_ground
from .holdings import generate_holdings
from .millrace import MillRiverReach
from .premises import generate_premises
from .siting import PremisesContext
from .works import (
    DEFAULT_WORKS_CONTEXT,
    LocalWorksContext,
    StreetFabric,
    generate_local_works,
)


def run_street_layout(inputs: StreetInputs, seed: int) -> AccessNetwork:
    """Survey ground and generate the planar `AccessNetwork` for `inputs`."""
    ground = build_street_ground(inputs, seed)
    return generate_access_network(ground, inputs.controls, seed)


def run_local_holdings(
    network: AccessNetwork,
    controls: LocalHoldingsControls,
    seed: int,
    *,
    working_land_access: Mapping[UUID, XY] | None = None,
    height_fn: Callable[[XY], float] | None = None,
) -> Holdings:
    """Subdivide all inhabited and working-land neighborhoods of `network` into `Holdings`."""
    return generate_holdings(
        network,
        controls,
        seed,
        working_land_access=working_land_access,
        height_fn=height_fn,
    )


def run_premises(
    network: AccessNetwork,
    holdings: Holdings,
    controls: PremisesControls,
    seed: int,
    *,
    context: PremisesContext,
) -> Premises:
    """Site buildings, monument precincts, foundations, households, names and addresses."""
    return generate_premises(network, holdings, controls, seed, context=context)


def run_local_works(
    fabric: StreetFabric,
    controls: LocalWorksControls,
    seed: int,
    *,
    context: LocalWorksContext = DEFAULT_WORKS_CONTEXT,
) -> LocalWorks:
    """Site local civic services, street-graph catchments and procedural gravity millraces."""
    return generate_local_works(fabric, controls, seed, context=context)


__all__ = [
    "LocalWorksContext",
    "MillRiverReach",
    "PremisesContext",
    "StreetContext",
    "StreetFabric",
    "StreetInputs",
    "apply_feathered_grading",
    "build_street_ground",
    "run_local_holdings",
    "run_local_works",
    "run_premises",
    "run_street_layout",
]
