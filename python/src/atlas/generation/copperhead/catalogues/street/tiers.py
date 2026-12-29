"""Metric street hierarchy tiers and physical crossing/grading bounds for M6 Streets.

Each tier declares its default carriageway width, grade envelope, organic curvature share,
bridge eligibility, published `roadClass` token, and `catalogue.json` feature kind.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType

# Physical street-scale limits shared across street layout, crossings, and grading.
DEFAULT_BASE_WIDTH_M = 5.5
MIN_CARRIAGEWAY_M = 1.2
FORD_MAX_WIDTH_M = 4.0
BRIDGE_MAX_SPAN_M = 36.0
MAX_GRADE_CUT_M = 3.5
STAIRS_GRADE = 0.17
MAX_STAIRS_GRADE = 0.36
MIN_LINK_LENGTH_M = 6.0
DISTRICT_COLLAR_M = 180.0
STANDALONE_MAX_RADIUS_M = 560.0
STANDALONE_MIN_RADIUS_M = 95.0


class StreetKind(StrEnum):
    """Five-rank metric street hierarchy from principal thoroughfares to country tracks."""

    PRINCIPAL = "principal"
    STREET = "street"
    LANE = "lane"
    ALLEY = "alley"
    TRACK = "track"


@dataclass(frozen=True, kw_only=True)
class StreetTierSpec:
    """Authoritative physical and publication properties of one street tier."""

    key: StreetKind
    """Serialized catalogue key for this street tier."""
    name: str
    """Human-readable tier title."""
    about: str
    """Role this tier plays in town circulation."""
    rank: int
    """Hierarchy rank from 0 (widest arterial) to 4 (country track)."""
    width_share: float
    """Multiplier applied to `StreetLayoutControls.width_m`."""
    width_m: float
    """Default carriageway width (m) at neutral `DEFAULT_BASE_WIDTH_M`."""
    max_grade: float
    """Maximum sustained longitudinal grade (rise/run) accepted on this tier."""
    curve_share: float
    """Lateral bow amplitude as a share of link length on organic ground."""
    bridge_eligible: bool
    """Whether this tier may bridge rivers up to `BRIDGE_MAX_SPAN_M` (else ford/footbridge)."""
    frontage_access: float
    """Passing commercial custom seen by a lot fronting this tier [0, 1]."""
    road_class: str
    """Frontend `roadClass` styling token (`roadStyles.ts`)."""
    catalogue_kind: str
    """Published feature kind on the `roads` layer (`catalogue.json`)."""
    stair_capable: bool = False
    """Whether steep climbs above `STAIRS_GRADE` may become stepped pedestrian stairs."""
    is_collector: bool = False
    """Whether style collector-width amplification applies to this tier."""

    def allows_grade(self, grade: float) -> bool:
        """True when absolute longitudinal grade stays within this tier's physical limit."""
        limit = MAX_STAIRS_GRADE if self.stair_capable else self.max_grade
        return abs(grade) <= limit

    def needs_stairs(self, grade: float) -> bool:
        """True when a climb is too steep for wheeled paving and steps into pedestrian stairs."""
        abs_grade = abs(grade)
        return self.stair_capable and STAIRS_GRADE < abs_grade <= MAX_STAIRS_GRADE

    def can_bridge(self, span_m: float) -> bool:
        """True when this tier may span a watercourse of width `span_m` with a bridge."""
        return self.bridge_eligible and 0.0 < span_m <= BRIDGE_MAX_SPAN_M

    def allows_segment(self, grade: float, water_span_m: float = 0.0) -> bool:
        """True when a candidate street segment obeys both grade and water-crossing limits."""
        if not self.allows_grade(grade):
            return False
        if water_span_m <= 0.0:
            return True
        return water_span_m <= FORD_MAX_WIDTH_M or self.can_bridge(water_span_m)


STREET_TIERS: tuple[StreetTierSpec, ...] = (
    StreetTierSpec(
        key=StreetKind.PRINCIPAL,
        name="Thoroughfare",
        about="Primary carriage arterial carrying through-traffic, markets and processions.",
        rank=0,
        width_share=1.55,
        width_m=DEFAULT_BASE_WIDTH_M * 1.55,
        max_grade=0.14,
        curve_share=0.09,
        bridge_eligible=True,
        frontage_access=1.00,
        road_class="mainStreet",
        catalogue_kind="thoroughfare",
        is_collector=True,
    ),
    StreetTierSpec(
        key=StreetKind.STREET,
        name="Street",
        about="Everyday two-way neighborhood street linking blocks, squares and shops.",
        rank=1,
        width_share=1.05,
        width_m=DEFAULT_BASE_WIDTH_M * 1.05,
        max_grade=0.16,
        curve_share=0.11,
        bridge_eligible=True,
        frontage_access=0.88,
        road_class="street",
        catalogue_kind="street",
        is_collector=True,
    ),
    StreetTierSpec(
        key=StreetKind.LANE,
        name="Lane",
        about="Secondary residential or workshop lane serving interior blocks and village greens.",
        rank=2,
        width_share=0.68,
        width_m=DEFAULT_BASE_WIDTH_M * 0.68,
        max_grade=0.20,
        curve_share=0.15,
        bridge_eligible=True,
        frontage_access=0.65,
        road_class="lane",
        catalogue_kind="lane",
        stair_capable=True,
    ),
    StreetTierSpec(
        key=StreetKind.ALLEY,
        name="Alley",
        about="Narrow foot passage, back-lane or stepped hillside stair cutting through deep blocks.",
        rank=3,
        width_share=0.42,
        width_m=DEFAULT_BASE_WIDTH_M * 0.42,
        max_grade=0.22,
        curve_share=0.08,
        bridge_eligible=False,
        frontage_access=0.30,
        road_class="alley",
        catalogue_kind="alley",
        stair_capable=True,
    ),
    StreetTierSpec(
        key=StreetKind.TRACK,
        name="Track",
        about="Unpaved field lane, farmstead drive or woodland track crossing by ford.",
        rank=4,
        width_share=0.52,
        width_m=DEFAULT_BASE_WIDTH_M * 0.52,
        max_grade=0.22,
        curve_share=0.20,
        bridge_eligible=False,
        frontage_access=0.42,
        road_class="track",
        catalogue_kind="trail",
    ),
)

STREET_TIER_BY_KEY: MappingProxyType[StreetKind, StreetTierSpec] = MappingProxyType(
    {spec.key: spec for spec in STREET_TIERS}
)


def street_tier_spec(kind: StreetKind) -> StreetTierSpec:
    """Return the authoritative specification for one street tier."""
    return STREET_TIER_BY_KEY[kind]


def carriageway_width(kind: StreetKind, base_width_m: float, collector_mult: float = 1.0) -> float:
    """Compute metric carriageway width continuously from `base_width_m` for `kind`."""
    spec = street_tier_spec(kind)
    mult = collector_mult if spec.is_collector else 1.0
    return max(MIN_CARRIAGEWAY_M, base_width_m * spec.width_share * mult)
