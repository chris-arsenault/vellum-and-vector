"""Single-pass siting fields, 5-channel nuisance exposure, capacity, O(V) grade & addressing.

Maintains O(1) link-indexed `StreetFields` with 1-hop junction propagation, evaluates
prevailing-wind and downslope/downstream directional exposure for the 5 nuisance channels,
ranks buildable lots in priority order, paces standalone rural roofs continuously, measures
building-pad slope in O(V) across all constituent polygons, and assigns cumulative arc-length
3-part odd/even street addresses with straightest-continuation spine chaining.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass, replace
from math import ceil, cos, floor, hypot, sin
from uuid import UUID

from shapely import LineString, Point, Polygon, STRtree
from shapely.ops import nearest_points

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.street.holdings import HoldingUse, holding_use_spec
from atlas.generation.copperhead.catalogues.street.premises import (
    Occupation,
    PremisesChoice,
    premises_spec,
)
from atlas.generation.copperhead.catalogues.street.tiers import StreetKind, street_tier_spec
from atlas.generation.copperhead.catalogues.street.trades import (
    NuisanceProfile,
    TradeSpecialty,
    trade_spec,
)
from atlas.generation.copperhead.products.street import (
    Building,
    Holding,
    Neighborhood,
    StreetLink,
)
from atlas.generation.copperhead.products.urban import CityDestination, CityWonder, CityWork
from atlas.generation.copperhead.spatial import Geometry, coords, polygons

type HeightSampler = Callable[[XY], float]
type WoodlandSampler = Callable[[XY], float]

# Physical grading, clearance, field propagation and siting thresholds.
MAX_BUILDING_SLOPE = 0.45
GRADE_FOUNDATION_SLOPE = 0.18
CLEAR_WOODLAND_THRESHOLD = 0.65

HOP_STANDING_DECAY = 0.40
HOP_TRADE_DECAY = 0.35
HOP_NUISANCE_DECAY = 0.35
DIMINISHING_COUNT_RATE = 0.16
REGARD_CLAMP = 0.55
STANDING_SHIFT_CLAMP = 0.38
STANDING_MIN = 0.02
STANDING_MAX = 0.98
NUISANCE_STANDING_DRAG = 0.14
SEGREGATION_BASE = 0.45
SEGREGATION_SPAN = 0.95
RECORD_SEG_BASE = 0.65
RECORD_SEG_SPAN = 0.70

SINGLE_STORY_MIXED_USE_PENALTY = 0.40
MIN_RESIDENTIAL_SHARE = 0.01
MIN_HOUSE_CAPACITY = 2
MIN_LOT_AREA_M2 = 16.0
ANCHOR_CORNER_AREA_M2 = 95.0
PRIORITY_SQUARE = 1000.0
PRIORITY_CIVIC = 600.0
PRIORITY_COLLECTOR_CORNER = 280.0
PRIORITY_MINOR_CORNER = 120.0
PRIORITY_TIER_STEP = 40.0
PRIORITY_STANDING_SCALE = 120.0
PRIORITY_AREA_CAP_M2 = 500.0
PRIORITY_AREA_SCALE = 40.0
MAX_TIER_RANK = 4

RURAL_BASE_PERSONS_PER_ROOF = 2.2
RURAL_EXTRA_PERSONS_PER_ROOF = 0.8
RURAL_POP_HALF_SAT = 60.0
RURAL_CAPACITY_MARGIN = 1.25

MAX_GRADE_SAMPLES = 24
MIN_POLY_GRADE_SAMPLES = 4
MIN_POLYLINE_POINTS = 2
MIN_RUN_M = 1.0
DOWNSTREAM_REF_DIST_M = 20.0
DOWNSTREAM_SLOPE_SCALE = 0.02
DOWNSTREAM_MIN_DROP_M = 2.0
WATER_DOWNSTREAM_REACH_M = 80.0
WATER_DOWNSTREAM_BOOST = 0.35
MIN_DISPLACEMENT_M = 1e-3

WEST_ORIENT_CUTOFF = -0.15
MIN_CHORD_LEN_M = 1e-3
MIN_APPROACH_LEN_M = 0.05
APPROACH_SPINE_SNAP_TOL_M = 0.50
TANGENT_EPS_MAX_M = 0.5
TANGENT_EPS_MIN_M = 1e-3
TANGENT_EPS_SHARE = 1e-3
NUISANCE_CHANNEL_COUNT = 5


@dataclass(frozen=True)
class PremisesContext:
    """Terrain, woodland and inherited M5 monument context for `generate_premises`."""

    height_fn: HeightSampler
    woodland_fn: WoodlandSampler
    monument_works: tuple[CityWork, ...] = ()
    wonders: tuple[CityWonder, ...] = ()
    major_destinations: tuple[CityDestination, ...] = ()


@dataclass(frozen=True)
class WaterIndex:
    """Strictly typed STRtree wrapper over water polygons avoiding untyped array indexing."""

    tree: STRtree
    geoms: tuple[Geometry, ...]

    def distance_to(self, target: Geometry) -> float:
        """Exact Euclidean distance (m) from `target` to the nearest water polygon."""
        idx = int(self.tree.nearest(target))
        return float(target.distance(self.geoms[idx]))


@dataclass(frozen=True)
class RuralPace:
    """Current standalone rural siting tally evaluated against its continuous roof budget."""

    placed_count: int
    placed_capacity: int
    budget: int | None


@dataclass(frozen=True)
class NuisanceExposure:
    """Directional wind and drainage exposure at a candidate lot in `[-1, +1]`."""

    downwind: float = 0.0
    downstream: float = 0.0


@dataclass(frozen=True)
class RankedLot:
    """One buildable holding prioritized for single-pass siting."""

    lot: Holding
    lot_area_m2: float
    anchor: bool
    priority: float
    street_kind: StreetKind


@dataclass(frozen=True)
class _WaySpine:
    """Ordered connected polyline spine for one `published_way_id` with arc-length offsets."""

    components: tuple[LineString, ...]
    offsets: tuple[float, ...]
    street_name: str


def _clamp(value: float, low: float, high: float) -> float:
    return min(high, max(low, value))


def _build_link_adjacency(
    links: tuple[StreetLink, ...],
) -> tuple[dict[UUID, int], tuple[tuple[int, ...], ...]]:
    link_index: dict[UUID, int] = {}
    by_node: dict[UUID, list[int]] = {}
    for idx, link in enumerate(links):
        link_index[link.id] = idx
        by_node.setdefault(link.from_node, []).append(idx)
        by_node.setdefault(link.to_node, []).append(idx)
    neighbors: list[tuple[int, ...]] = []
    for idx, link in enumerate(links):
        seen: dict[int, None] = {}
        for node_id in (link.from_node, link.to_node):
            for other in by_node.get(node_id, ()):
                if other != idx:
                    seen[other] = None
        neighbors.append(tuple(seen))
    return link_index, tuple(neighbors)


def _add_nuisance(bucket: list[float], profile: NuisanceProfile, weight: float) -> None:
    channels = (
        profile.smoke,
        profile.foulness,
        profile.noise,
        profile.disorder,
        profile.stigma,
    )
    for i, val in enumerate(channels):
        bucket[i] = min(1.0, bucket[i] + val * weight)


class StreetFields:
    """Dense link-indexed dynamic standing, trade clustering and 5-channel nuisance fields.

    Precomputes 1-hop node adjacency once at initialization so every siting lookup and
    update executes in O(deg) without O(W*E) scans.
    """

    def __init__(self, links: tuple[StreetLink, ...]) -> None:
        link_index, neighbors = _build_link_adjacency(links)
        count = len(links)
        self._link_index: dict[UUID, int] = link_index
        self._link_neighbors: tuple[tuple[int, ...], ...] = neighbors
        self._link_regard: list[float] = [0.0] * count
        self._link_trades: list[dict[TradeSpecialty, float]] = [{} for _ in range(count)]
        self._link_counts: list[int] = [0] * count
        self._link_nuisance: list[list[float]] = [
            [0.0] * NUISANCE_CHANNEL_COUNT for _ in range(count)
        ]

    def local_standing(self, link_id: UUID, base_standing: float, segregation: float) -> float:
        """Evaluate local street standing after dynamic regard and nuisance drag."""
        idx = self._link_index.get(link_id)
        if idx is None:
            return _clamp(base_standing, STANDING_MIN, STANDING_MAX)
        seg = unit(segregation)
        scale = SEGREGATION_BASE + SEGREGATION_SPAN * seg
        nuisance = self.link_nuisance(link_id)
        nuisance_drag = NUISANCE_STANDING_DRAG * nuisance.total() * seg
        shift = _clamp(
            self._link_regard[idx] * scale - nuisance_drag,
            -STANDING_SHIFT_CLAMP,
            STANDING_SHIFT_CLAMP,
        )
        return _clamp(base_standing + shift, STANDING_MIN, STANDING_MAX)

    def street_trades(self, link_id: UUID) -> tuple[tuple[TradeSpecialty, float], ...]:
        """Return active trade intensities along `link_id` (including 1-hop spillover)."""
        idx = self._link_index.get(link_id)
        if idx is None:
            return ()
        trades = self._link_trades[idx]
        if not trades:
            return ()
        return tuple(sorted(trades.items(), key=lambda pair: pair[0].value))

    def link_nuisance(self, link_id: UUID) -> NuisanceProfile:
        """Return accumulated 5-channel nuisance intensity currently active on `link_id`."""
        idx = self._link_index.get(link_id)
        if idx is None:
            return NuisanceProfile()
        raw = self._link_nuisance[idx]
        return NuisanceProfile(
            smoke=unit(raw[0]),
            foulness=unit(raw[1]),
            noise=unit(raw[2]),
            disorder=unit(raw[3]),
            stigma=unit(raw[4]),
        )

    def record(self, link_id: UUID, choice: PremisesChoice, segregation: float) -> None:
        """Record a sited premises on `link_id` and propagate 1 hop across junctions."""
        idx = self._link_index.get(link_id)
        if idx is None:
            return
        decay = 1.0 / (1.0 + DIMINISHING_COUNT_RATE * self._link_counts[idx])
        spec = premises_spec(choice.premises_kind)
        trade_delta = 0.0
        nuisance = NuisanceProfile()
        if choice.trade is not None:
            t_spec = trade_spec(choice.trade)
            nuisance = t_spec.nuisance
            trade_delta = t_spec.standing_delta - NUISANCE_STANDING_DRAG * nuisance.total()
        seg_mult = RECORD_SEG_BASE + RECORD_SEG_SPAN * unit(segregation)
        delta = (spec.standing_delta + trade_delta) * decay * seg_mult
        self._link_regard[idx] = _clamp(self._link_regard[idx] + delta, -REGARD_CLAMP, REGARD_CLAMP)
        neighbors = self._link_neighbors[idx]
        for nb in neighbors:
            self._link_regard[nb] = _clamp(
                self._link_regard[nb] + HOP_STANDING_DECAY * delta,
                -REGARD_CLAMP,
                REGARD_CLAMP,
            )
        if choice.trade is not None:
            self._record_trade(idx, neighbors, choice.trade, nuisance, decay)
        self._link_counts[idx] += 1

    def _record_trade(
        self,
        idx: int,
        neighbors: tuple[int, ...],
        trade: TradeSpecialty,
        nuisance: NuisanceProfile,
        decay: float,
    ) -> None:
        bucket = self._link_trades[idx]
        bucket[trade] = bucket.get(trade, 0.0) + 1.0
        _add_nuisance(self._link_nuisance[idx], nuisance, decay)
        for nb in neighbors:
            nb_bucket = self._link_trades[nb]
            nb_bucket[trade] = nb_bucket.get(trade, 0.0) + HOP_TRADE_DECAY
            _add_nuisance(self._link_nuisance[nb], nuisance, HOP_NUISANCE_DECAY * decay)

    def seed_from_building(self, building: Building, segregation: float) -> None:
        """Seed standing and trade fields from an already-sited or precinct building."""
        spec = premises_spec(building.premises_kind)
        choice = PremisesChoice(
            premises_kind=building.premises_kind,
            occupation=building.occupation,
            building_function=building.building_function,
            use_tag=building.use_tag,
            roof_composition=building.roof_composition,
            floors=building.floors,
            tier=spec.tier,
            trade=building.trade,
        )
        self.record(building.street_id, choice, segregation)


def compute_directional_exposure(
    lot_entry: XY,
    area_center: XY,
    area: Neighborhood,
    water_index: WaterIndex | None,
    height_fn: HeightSampler,
) -> NuisanceExposure:
    """Compute local `(downwind, downstream)` factors in `[-1, +1]` for 5-channel nuisance."""
    dx = lot_entry[0] - area_center[0]
    dy = lot_entry[1] - area_center[1]
    dist = hypot(dx, dy)

    downwind = 0.0
    if dist > MIN_DISPLACEMENT_M and area.wind_strength > 0.0:
        wx = cos(area.wind_angle_rad)
        wy = sin(area.wind_angle_rad)
        alignment = (dx * wx + dy * wy) / dist
        downwind = _clamp(alignment * unit(area.wind_strength), -1.0, 1.0)

    dz = height_fn(area_center) - height_fn(lot_entry)
    ref_drop = max(DOWNSTREAM_MIN_DROP_M, DOWNSTREAM_SLOPE_SCALE * max(dist, DOWNSTREAM_REF_DIST_M))
    downstream = _clamp(dz / ref_drop, -1.0, 1.0)

    if water_index is not None and abs(dz) > MIN_DISPLACEMENT_M:
        water_dist = water_index.distance_to(Point(lot_entry[0], lot_entry[1]))
        if water_dist <= WATER_DOWNSTREAM_REACH_M:
            near_share = 1.0 - water_dist / WATER_DOWNSTREAM_REACH_M
            sign = 1.0 if dz > 0.0 else -1.0
            downstream = _clamp(
                downstream + sign * WATER_DOWNSTREAM_BOOST * near_share,
                -1.0,
                1.0,
            )

    return NuisanceExposure(downwind=downwind, downstream=downstream)


def rank_lots(
    lots: tuple[Holding, ...],
    links: tuple[StreetLink, ...],
    occupied: frozenset[UUID] = frozenset(),
) -> tuple[RankedLot, ...]:
    """Order buildable holdings by priority: squares, civic, main corners, tier, standing, area."""
    link_kinds: dict[UUID, StreetKind] = {link.id: link.kind for link in links}
    ranked: list[RankedLot] = []
    for lot in lots:
        if lot.id in occupied or not holding_use_spec(lot.use_kind).buildable:
            continue
        lot_area_m2 = lot.area_m2()
        if lot_area_m2 < MIN_LOT_AREA_M2:
            continue
        street_kind = link_kinds.get(lot.street_id, StreetKind.STREET)
        tier = street_tier_spec(street_kind)
        priority = _lot_priority(lot, lot_area_m2, tier.rank, is_collector=tier.is_collector)
        is_main_corner = (
            lot.corner
            and street_kind is StreetKind.PRINCIPAL
            and lot_area_m2 >= ANCHOR_CORNER_AREA_M2
        )
        anchor = lot.square_facing or lot.use_kind is HoldingUse.CIVIC or is_main_corner
        ranked.append(
            RankedLot(
                lot=lot,
                lot_area_m2=lot_area_m2,
                anchor=anchor,
                priority=priority,
                street_kind=street_kind,
            )
        )
    ranked.sort(key=lambda item: (-item.priority, str(item.lot.id)))
    return tuple(ranked)


def _lot_priority(lot: Holding, lot_area_m2: float, rank: int, *, is_collector: bool) -> float:
    tier_bonus = float(max(0, MAX_TIER_RANK - rank)) * PRIORITY_TIER_STEP
    area_bonus = (
        min(lot_area_m2, PRIORITY_AREA_CAP_M2) / PRIORITY_AREA_CAP_M2
    ) * PRIORITY_AREA_SCALE
    priority = tier_bonus + lot.standing * PRIORITY_STANDING_SCALE + area_bonus
    if lot.square_facing:
        priority += PRIORITY_SQUARE
    if lot.use_kind is HoldingUse.CIVIC:
        priority += PRIORITY_CIVIC
    if lot.corner:
        priority += PRIORITY_COLLECTOR_CORNER if is_collector else PRIORITY_MINOR_CORNER
    return priority


def compute_capacity(
    choice: PremisesChoice,
    footprint_area_m2: float,
    area: Neighborhood,
    eff_standing: float,
) -> int:
    """Compute mixed-use residential capacity with 0.40x penalty on single-story shops/workshops."""
    spec = premises_spec(choice.premises_kind)
    res_share = spec.residential_share
    if choice.trade is not None:
        res_share = 0.5 * (res_share + trade_spec(choice.trade).residential_share)
    if choice.occupation in (Occupation.SHOP, Occupation.WORKSHOP) and choice.floors <= 1:
        res_share *= SINGLE_STORY_MIXED_USE_PENALTY
    if res_share <= MIN_RESIDENTIAL_SHARE:
        return 0
    ws = unit(0.55 * area.wealth + 0.45 * eff_standing)
    non_house_pad = 0.0 if choice.occupation is Occupation.HOUSE else 3.0
    base_m2 = (
        8.5 + 4.0 * max(0, spec.tier - 1) + max(0.0, spec.standing_delta) * 16.0 + non_house_pad
    )
    m2_per_person = base_m2 + ws * (base_m2 * 0.85)
    cap = floor(footprint_area_m2 * float(choice.floors) * res_share / m2_per_person)
    if choice.occupation is Occupation.HOUSE:
        return max(MIN_HOUSE_CAPACITY, cap)
    return max(0, cap)


def rural_building_budget(area: Neighborhood, *, dense_urban: bool) -> int | None:
    """Continuous rural roof pacing budget without hard clamps; never exceeds 1 roof per person."""
    if dense_urban or area.is_working_land or not area.is_standalone or area.population <= 0:
        return None
    pop = float(area.population)
    persons_per_roof = RURAL_BASE_PERSONS_PER_ROOF + RURAL_EXTRA_PERSONS_PER_ROOF * (
        pop / (pop + RURAL_POP_HALF_SAT)
    )
    target = ceil(pop / persons_per_roof)
    return max(1, min(area.population, target))


def rural_pace_reached(
    pace: RuralPace,
    area: Neighborhood,
    lot: Holding,
    *,
    anchor: bool,
) -> bool:
    """True when a standalone rural settlement has reached its continuous roof budget."""
    if pace.budget is None:
        return False
    if pace.placed_count >= area.population:
        return True
    if anchor or lot.use_kind in (HoldingUse.FARMSTEAD, HoldingUse.CIVIC):
        return False
    min_cap = ceil(float(area.population) * RURAL_CAPACITY_MARGIN)
    return pace.placed_count >= pace.budget and pace.placed_capacity >= min_cap


def _polygon_grade_samples(poly: Polygon, quota: int) -> tuple[XY, list[XY]]:
    rep = poly.centroid
    center: XY = (float(rep.x), float(rep.y))
    ring = coords(poly.exterior)
    n_verts = len(ring) - 1 if len(ring) > 1 else len(ring)
    if n_verts <= 0:
        return center, []
    step = max(1, ceil(n_verts / max(MIN_POLY_GRADE_SAMPLES, quota)))
    verts = [(float(ring.item(i, 0)), float(ring.item(i, 1))) for i in range(0, n_verts, step)]
    return center, verts


def _poly_local_grade(
    center: XY,
    verts: list[XY],
    height_fn: HeightSampler,
) -> tuple[float, list[tuple[XY, float]]]:
    z_center = height_fn(center)
    samples: list[tuple[XY, float]] = [(center, z_center)]
    max_grade = 0.0
    min_pair = (center, z_center)
    max_pair = (center, z_center)
    prev_pair: tuple[XY, float] | None = None

    for pt in verts:
        z_val = height_fn(pt)
        pair = (pt, z_val)
        samples.append(pair)
        if z_val < min_pair[1]:
            min_pair = pair
        if z_val > max_pair[1]:
            max_pair = pair
        d_c = max(MIN_RUN_M, hypot(pt[0] - center[0], pt[1] - center[1]))
        max_grade = max(max_grade, abs(z_val - z_center) / d_c)
        if prev_pair is not None:
            d_e = max(MIN_RUN_M, hypot(pt[0] - prev_pair[0][0], pt[1] - prev_pair[0][1]))
            max_grade = max(max_grade, abs(z_val - prev_pair[1]) / d_e)
        prev_pair = pair

    d_span = max(MIN_RUN_M, hypot(max_pair[0][0] - min_pair[0][0], max_pair[0][1] - min_pair[0][1]))
    max_grade = max(max_grade, abs(max_pair[1] - min_pair[1]) / d_span)
    return max_grade, samples


def site_grade(height_fn: HeightSampler, entry: XY, footprint: Geometry) -> float:
    """O(V) sampled maximum site slope across entry and ALL constituent polygons of `footprint`."""
    polys = polygons(footprint)
    z_entry = height_fn(entry)
    if not polys:
        rep = footprint.centroid
        center = (float(rep.x), float(rep.y))
        dist = max(MIN_RUN_M, hypot(center[0] - entry[0], center[1] - entry[1]))
        return abs(height_fn(center) - z_entry) / dist

    quota = max(MIN_POLY_GRADE_SAMPLES, ceil(MAX_GRADE_SAMPLES / len(polys)))
    max_grade = 0.0
    min_pair = (entry, z_entry)
    max_pair = (entry, z_entry)

    for poly in polys:
        center, verts = _polygon_grade_samples(poly, quota)
        local_grade, samples = _poly_local_grade(center, verts, height_fn)
        max_grade = max(max_grade, local_grade)
        for pt, z_val in samples:
            if z_val < min_pair[1]:
                min_pair = (pt, z_val)
            if z_val > max_pair[1]:
                max_pair = (pt, z_val)
            d_entry = max(MIN_RUN_M, hypot(pt[0] - entry[0], pt[1] - entry[1]))
            max_grade = max(max_grade, abs(z_val - z_entry) / d_entry)

    d_global = max(
        MIN_RUN_M, hypot(max_pair[0][0] - min_pair[0][0], max_pair[0][1] - min_pair[0][1])
    )
    return max(max_grade, abs(max_pair[1] - min_pair[1]) / d_global)


def _link_coords_oriented(link: StreetLink, *, reverse: bool) -> list[XY]:
    pts = (
        list(link.path)
        if len(link.path) >= MIN_POLYLINE_POINTS
        else [link.from_point, link.to_point]
    )
    if reverse:
        pts.reverse()
    return pts


def _orient_spine_points(points: list[XY]) -> list[XY]:
    if len(points) < MIN_POLYLINE_POINTS:
        return points
    dx = points[-1][0] - points[0][0]
    dy = points[-1][1] - points[0][1]
    chord = hypot(dx, dy)
    if chord <= MIN_CHORD_LEN_M:
        return points
    ux = dx / chord
    if ux < WEST_ORIENT_CUTOFF or (abs(ux) <= abs(WEST_ORIENT_CUTOFF) and dy < 0.0):
        return list(reversed(points))
    return points


def _chain_way_links(way_links: list[StreetLink]) -> _WaySpine:
    """Chain a street's links into ordered `LineString` spines with cumulative arc offsets."""
    street_name = next((link.name for link in way_links if link.name.strip()), "")
    if not street_name and way_links:
        street_name = street_tier_spec(way_links[0].kind).name

    by_node: dict[UUID, list[int]] = {}
    for idx, link in enumerate(way_links):
        by_node.setdefault(link.from_node, []).append(idx)
        by_node.setdefault(link.to_node, []).append(idx)

    used: set[int] = set()
    components: list[LineString] = []
    endpoint_nodes = sorted(
        (node for node, inc in by_node.items() if len(inc) == 1),
        key=lambda n: _node_xy(n, way_links, by_node[n][0]),
    )
    all_nodes = endpoint_nodes + sorted(
        (node for node, inc in by_node.items() if len(inc) != 1),
        key=lambda n: _node_xy(n, way_links, by_node[n][0]),
    )
    for start_node in all_nodes:
        for link_idx in by_node[start_node]:
            if link_idx in used:
                continue
            pts = _walk_component(start_node, link_idx, way_links, by_node, used)
            oriented = _orient_spine_points(pts)
            if len(oriented) >= MIN_POLYLINE_POINTS:
                components.append(LineString(oriented))

    components.sort(key=lambda line: (float(line.coords[0][0]), float(line.coords[0][1])))
    offsets: list[float] = []
    cum = 0.0
    for line in components:
        offsets.append(cum)
        cum += float(line.length)
    return _WaySpine(components=tuple(components), offsets=tuple(offsets), street_name=street_name)


def _node_xy(node: UUID, way_links: list[StreetLink], link_idx: int) -> XY:
    link = way_links[link_idx]
    return link.from_point if link.from_node == node else link.to_point


def _unit_tangent(p0: XY, p1: XY) -> XY:
    dx, dy = p1[0] - p0[0], p1[1] - p0[1]
    length = hypot(dx, dy)
    return (dx / length, dy / length) if length > MIN_CHORD_LEN_M else (0.0, 0.0)


def _pick_straightest_link(
    curr_node: UUID,
    pts: list[XY],
    candidates: list[int],
    way_links: list[StreetLink],
) -> int:
    if len(candidates) == 1 or len(pts) < MIN_POLYLINE_POINTS:
        return candidates[0]
    in_tan = _unit_tangent(pts[-2], pts[-1])
    best_idx = candidates[0]
    best_score = (-2.0, "")
    for cand in candidates:
        link = way_links[cand]
        reverse = link.to_node == curr_node and link.from_node != curr_node
        seg = _link_coords_oriented(link, reverse=reverse)
        out_tan = _unit_tangent(seg[0], seg[1]) if len(seg) >= MIN_POLYLINE_POINTS else (0.0, 0.0)
        dot = in_tan[0] * out_tan[0] + in_tan[1] * out_tan[1]
        key_tuple = (dot, str(link.id))
        if key_tuple > best_score:
            best_score = key_tuple
            best_idx = cand
    return best_idx


def _walk_component(
    start_node: UUID,
    first_idx: int,
    way_links: list[StreetLink],
    by_node: dict[UUID, list[int]],
    used: set[int],
) -> list[XY]:
    pts: list[XY] = []
    curr_node = start_node
    next_idx: int | None = first_idx
    while next_idx is not None:
        used.add(next_idx)
        link = way_links[next_idx]
        reverse = link.to_node == curr_node and link.from_node != curr_node
        seg = _link_coords_oriented(link, reverse=reverse)
        if not pts:
            pts.extend(seg)
        else:
            pts.extend(seg[1:] if len(seg) > 1 else seg)
        curr_node = link.from_node if reverse else link.to_node
        candidates = [cand for cand in by_node.get(curr_node, ()) if cand not in used]
        next_idx = (
            _pick_straightest_link(curr_node, pts, candidates, way_links) if candidates else None
        )
    return pts


def _project_onto_spine(
    entrance: XY,
    spine: _WaySpine,
) -> tuple[float, bool, XY]:
    """Project `entrance` onto the ordered street spine by cumulative polyline arc-length."""
    ent_pt = Point(entrance[0], entrance[1])
    best_dist = float("inf")
    best_arc = 0.0
    best_left = True
    best_junction: XY = entrance

    for line, offset in zip(spine.components, spine.offsets, strict=True):
        dist = float(ent_pt.distance(line))
        if dist >= best_dist:
            continue
        best_dist = dist
        local_s = float(line.project(ent_pt))
        j_pt = line.interpolate(local_s)
        jx, jy = float(j_pt.x), float(j_pt.y)
        best_junction = (jx, jy)
        best_arc = offset + local_s
        best_left = _side_of_line(line, local_s, entrance, best_junction)

    return best_arc, best_left, best_junction


def _side_of_line(line: LineString, arc_s: float, entrance: XY, junction: XY) -> bool:
    length = float(line.length)
    if length <= MIN_CHORD_LEN_M:
        return True
    eps = _clamp(length * TANGENT_EPS_SHARE, TANGENT_EPS_MIN_M, TANGENT_EPS_MAX_M)
    p0 = line.interpolate(max(0.0, arc_s - eps))
    p1 = line.interpolate(min(length, arc_s + eps))
    tx = float(p1.x) - float(p0.x)
    ty = float(p1.y) - float(p0.y)
    cross = tx * (entrance[1] - junction[1]) - ty * (entrance[0] - junction[0])
    return cross >= 0.0


def _ensure_approach_route(building: Building, junction: XY, spine: _WaySpine) -> LineString:
    """Build or extend the private walkway/driveway without zigzagging along the street spine."""
    ex, ey = building.entrance
    jx, jy = junction
    if building.approach_route is not None and not building.approach_route.is_empty:
        existing = coords(building.approach_route)
        pts: list[XY] = [
            (float(existing.item(i, 0)), float(existing.item(i, 1))) for i in range(len(existing))
        ]
        if pts:
            end_pt = Point(pts[-1][0], pts[-1][1])
            spine_dist = min(
                (float(end_pt.distance(comp)) for comp in spine.components),
                default=float("inf"),
            )
            if (
                spine_dist > APPROACH_SPINE_SNAP_TOL_M
                and hypot(pts[-1][0] - jx, pts[-1][1] - jy) > MIN_APPROACH_LEN_M
            ):
                pts.append((jx, jy))
        if len(pts) >= MIN_POLYLINE_POINTS:
            return LineString(pts)
    if hypot(ex - jx, ey - jy) > MIN_APPROACH_LEN_M:
        return LineString([(ex, ey), (jx, jy)])
    return LineString([(ex, ey), (ex + MIN_APPROACH_LEN_M, ey)])


def _fallback_spine(indices: list[int], buildings: list[Building]) -> _WaySpine:
    pts = sorted(buildings[i].entrance for i in indices)
    if (
        len(pts) >= MIN_POLYLINE_POINTS
        and hypot(pts[-1][0] - pts[0][0], pts[-1][1] - pts[0][1]) > MIN_CHORD_LEN_M
    ):
        line = LineString([pts[0], pts[-1]])
        return _WaySpine(components=(line,), offsets=(0.0,), street_name="Street")
    pt = pts[0] if pts else (0.0, 0.0)
    line = LineString([pt, (pt[0] + 1.0, pt[1])])
    return _WaySpine(components=(line,), offsets=(0.0,), street_name="Street")


def assign_street_addresses(
    buildings: tuple[Building, ...] | list[Building],
    links: tuple[StreetLink, ...],
) -> tuple[Building, ...]:
    """Assign 3-part arc-length odd/even street addresses and explicit approach routes.

    Groups links by `published_way_id` once in O(E), chains each way into an ordered street
    spine using straightest-continuation at T-junctions, projects building entrances by
    cumulative polyline arc-length (`line_locate_point`), assigns odd numbers on the left
    and even numbers on the right, and ensures a non-zigzagging `approach_route`.
    """
    if not buildings:
        return ()

    items = list(buildings)
    link_by_id: dict[UUID, StreetLink] = {}
    links_by_way: dict[UUID, list[StreetLink]] = {}
    for link in links:
        link_by_id[link.id] = link
        way_key = link.source_way_id if link.source_way_id is not None else link.id
        links_by_way.setdefault(way_key, []).append(link)

    by_way: dict[UUID, list[int]] = {}
    for idx, bld in enumerate(items):
        by_way.setdefault(bld.published_way_id, []).append(idx)

    for way_id, indices in by_way.items():
        way_links = links_by_way.get(way_id)
        if not way_links:
            seen: dict[UUID, StreetLink] = {}
            for idx in indices:
                found = link_by_id.get(items[idx].street_id)
                if found is not None:
                    seen[found.id] = found
            way_links = list(seen.values())
        spine = _chain_way_links(way_links) if way_links else _fallback_spine(indices, items)
        _number_way_buildings(items, indices, spine)

    return tuple(items)


def _number_way_buildings(
    items: list[Building],
    indices: list[int],
    spine: _WaySpine,
) -> None:
    left: list[tuple[float, str, int, XY]] = []
    right: list[tuple[float, str, int, XY]] = []
    for idx in indices:
        bld = items[idx]
        arc_s, is_left, junction = _project_onto_spine(bld.entrance, spine)
        entry = (arc_s, str(bld.id), idx, junction)
        if is_left:
            left.append(entry)
        else:
            right.append(entry)

    left.sort(key=lambda row: (row[0], row[1]))
    right.sort(key=lambda row: (row[0], row[1]))
    street_label = spine.street_name or "Street"

    for rank, (_, _, idx, junction) in enumerate(left):
        num = rank * 2 + 1
        bld = items[idx]
        items[idx] = replace(
            bld,
            address_number=num,
            address=f"{num} {street_label}",
            approach_route=_ensure_approach_route(bld, junction, spine),
        )
    for rank, (_, _, idx, junction) in enumerate(right):
        num = rank * 2 + 2
        bld = items[idx]
        items[idx] = replace(
            bld,
            address_number=num,
            address=f"{num} {street_label}",
            approach_route=_ensure_approach_route(bld, junction, spine),
        )


def nearest_point_on_geom(origin: XY, target: Geometry) -> XY:
    """Return the nearest point on `target` to `origin`."""
    _, on_target = nearest_points(Point(origin[0], origin[1]), target)
    return (float(on_target.x), float(on_target.y))


def build_water_index(water: tuple[Geometry, ...]) -> WaterIndex | None:
    """Build a typed `WaterIndex` over non-empty water polygons, or None when absent."""
    valid = tuple(geom for geom in water if not geom.is_empty)
    return WaterIndex(tree=STRtree(list(valid)), geoms=valid) if valid else None


__all__ = [
    "NuisanceExposure",
    "PremisesContext",
    "RankedLot",
    "StreetFields",
    "assign_street_addresses",
    "compute_capacity",
    "compute_directional_exposure",
    "rank_lots",
    "rural_building_budget",
    "site_grade",
]
