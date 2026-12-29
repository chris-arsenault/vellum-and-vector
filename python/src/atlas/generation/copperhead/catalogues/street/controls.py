"""Pydantic authoring controls for all four M6 Street processes.

Controls expose strictly continuous physical and social knobs — zero off-by-default
engineering toggles (bridges, fords, hillside stairs, road/foundation grading, woodland
clearance and gravity millraces are always active wherever warranted).
"""

from __future__ import annotations

from typing import Annotated

from pydantic import BaseModel, ConfigDict, Field
from pydantic.alias_generators import to_camel

type UnitShare = Annotated[float, Field(ge=0.0, le=1.0)]
type StreetWidthM = Annotated[float, Field(gt=1.0, le=20.0)]
type FrontageDepthM = Annotated[float, Field(gt=6.0, le=60.0)]
type LotGrainM = Annotated[float, Field(gt=3.0, le=40.0)]
type RoofCoverage = Annotated[float, Field(ge=0.1, le=1.0)]
type WalkRadiusM = Annotated[float, Field(gt=20.0, le=1000.0)]


class StreetControlModel(BaseModel):
    """Frozen, strict camelCase base contract shared by all M6 street process controls."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )


class StreetLayoutControls(StreetControlModel):
    """Authoring controls governing street network grain, order, connectivity and width."""

    density: UnitShare = 0.55
    order: UnitShare = 0.45
    connectivity: UnitShare = 0.42
    through_traffic: UnitShare = 0.50
    width_m: StreetWidthM = 5.5
    frontage_depth_m: FrontageDepthM = 20.0


class LocalHoldingsControls(StreetControlModel):
    """Authoring controls governing parcel subdivision grain, variety and open ground."""

    grain_m: LotGrainM = 10.0
    frontage_depth_m: FrontageDepthM = 22.0
    diversity: UnitShare = 0.62
    commons: UnitShare = 0.26
    gardens: UnitShare = 0.32


class PremisesControls(StreetControlModel):
    """Authoring controls governing building coverage, height, occupancy and trade clustering."""

    density: UnitShare = 0.82
    coverage: RoofCoverage = 0.70
    height: UnitShare = 0.45
    occupancy: UnitShare = 0.78
    household_size: UnitShare = 0.50
    condition: UnitShare = 0.75
    trade_clustering: UnitShare = 0.56


class LocalWorksControls(StreetControlModel):
    """Authoring controls governing civic service catchments, quality and upkeep."""

    coverage: UnitShare = 0.60
    civic: UnitShare = 0.52
    quality: UnitShare = 0.65
    walk_m: WalkRadiusM = 170.0
    upkeep: UnitShare = 0.65
    defenses: UnitShare = 0.24
