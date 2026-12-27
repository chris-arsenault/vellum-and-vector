"""Pydantic authoring controls and physical layout constants for M5 Urban generation.

Controls expose only continuous domain knobs and optional civic overrides — no off-by-default
engineering toggles.
"""

from pydantic import BaseModel, ConfigDict, Field
from pydantic.alias_generators import to_camel

from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.urban.orders import CivicOrder

# --- City body growth physical constants ---
BODY_ROAD_CORRIDOR_M = 260.0
BODY_ROAD_BOOST = 1.75
BODY_WATER_BOOST = 1.45
BODY_SLOPE_DRAG = 10.0
BODY_STEEP_BAR_GRADE = 0.85
BODY_PACE_STRENGTH = 0.62
BODY_WARP_FRACTION = 0.13
BODY_MAX_EXTENT_MULT = 2.4

# --- City wall & fortification physical constants ---
WALL_STEP_M = 75.0
WALL_MIN_SHELTER_SHARE = 0.01
WALL_STEEP_CLIFF_GRADE = 0.24
WALL_OLD_WEAR_SCALE_M = 280.0
WALL_SHELTER_DENSITY_BOOST = 1.38

# --- Principal thoroughfare physical constants ---
WAY_CURVE_AMPLITUDE_SHARE = 0.14
WAY_SWITCHBACK_GRADE = 0.11
WAY_PARALLEL_SUPPRESS_SHARE = 0.55


class CityProgramControls(BaseModel):
    """Authoring controls governing civic charter, ward subdivision and focal destinations."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    catchment_scale: float = Field(default=1.0, gt=0.0, le=4.0)
    """Multiplier on ward subdivision (>1 yields more, finer wards; <1 yields broader wards)."""
    density: float = Field(default=0.55, ge=0.0, le=1.0)
    """Baseline urban crowding and built roof intensity."""
    use_mix: float = Field(default=0.65, ge=0.0, le=1.0)
    """Baseline propensity for trade, craft and residential uses to share frontages."""
    diversity: float = Field(default=0.65, ge=0.0, le=1.0)
    """Strength of the pull away from repeating identical district roles and characters."""
    monumentality: float = Field(default=1.0, ge=0.0, le=3.0)
    """Multiplier on expected city-founded major works and civic reserves."""
    green_share: float = Field(default=1.0, ge=0.0, le=3.0)
    """Multiplier on parks, sacred groves and urban commons."""
    civic_order: CivicOrder | None = None
    """Optional author override fixing the city's governance order."""
    practised_craft: Craft | None = None
    """Optional author override fixing a city-wide magical craft."""


class CityLayoutControls(BaseModel):
    """Authoring controls governing city body growth, thoroughfares, walls and tract detail."""

    model_config = ConfigDict(
        frozen=True,
        extra="forbid",
        allow_inf_nan=False,
        alias_generator=to_camel,
        populate_by_name=True,
    )
    body_spread: float = Field(default=1.0, gt=0.0, le=3.0)
    """Multiplier on organic urban body spread relative to population density."""
    way_density: float = Field(default=1.0, gt=0.0, le=3.0)
    """Multiplier on principal thoroughfare and arterial network density."""
    fortification: float = Field(default=1.0, ge=0.0, le=3.0)
    """Multiplier on defensive wall construction propensity derived from posture and threat."""
    tract_detail: float = Field(default=1.0, gt=0.0, le=3.0)
    """Multiplier on intra-district tract subdivision granularity."""
