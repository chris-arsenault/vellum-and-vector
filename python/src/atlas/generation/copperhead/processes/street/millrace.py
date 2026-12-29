"""Procedural gravity-fed millrace routing and non-destructive reach splitting for M6 Works.

Routes gravity headrace and tailrace channels automatically for watermills near qualifying
perennial rivers using `STRtree` spatial checks over private blockers, standing water and
other river reaches while permitting negotiated easements across public commons, courts,
squares and road crossings.
"""

from __future__ import annotations

from collections.abc import Callable, Sequence
from dataclasses import dataclass
from itertools import pairwise
from math import ceil, hypot, isfinite, sqrt
from uuid import UUID

import numpy as np
import shapely as geo
from shapely import LineString, Point, Polygon, STRtree
from shapely.ops import nearest_points, substring

from atlas.generation.copperhead.arrays import XY, identity, key
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.products.street import Millrace
from atlas.generation.copperhead.spatial import Geometry, polygons

# Physical hydraulic & excavation constraints for gravity millraces.
MIN_MILL_DISCHARGE_M3S = 0.8
MIN_REACH_LENGTH_M = 5.0
MIN_HEAD_DROP_M = 0.6
HEAD_DROP_SAFETY_FACTOR = 1.06
MAX_MILL_BANK_DISTANCE_M = 80.0
MIN_WHEEL_CLEARANCE_M = 0.5
SOURCE_BANK_TOL_M = 1.0
INTERIOR_TRIM_EPS = 0.02
MIN_END_MARGIN_M = 1.0
MIN_CHANNEL_LEN_M = 5.0
MAX_CHANNEL_LEN_M = 180.0
SMOOTH_BEND_THRESHOLD_M = 18.0
SMOOTH_TANGENT_SHARE = 0.22
MAX_SMOOTH_TANGENT_M = 8.0
DIVERSION_SHARE = 0.16
MAX_MILLRACE_FLOW_M3S = 1.5
FLOW_WIDTH_DIVISOR = 0.65
MIN_MILLRACE_WIDTH_M = 0.7
GROUND_SAMPLE_STEP_M = 3.0
MIN_GROUND_CUT_M = -0.95
MAX_GROUND_CUT_M = 2.5
STATION_TOL_M = 0.25
MIN_SPLIT_SPAN = 1e-4
MIN_BYPASS_DISCHARGE_M3S = 1e-6
TANGENT_EPS = 1e-3
JITTER_HALF_SPAN = 0.08
DEFAULT_HALF_SPAN_MULT = 1.15
WIDE_HALF_SPAN_MULT = 1.45
MIN_POLYLINE_COORDS = 2
DIRECT_CHORD_COORDS = 3
SINGLE_MILL_SEGMENTS = 3
EASEMENT_SEARCH_PAD_M = 12.0

type HeightSampler = Callable[[XY], float]


@dataclass(frozen=True)
class MillRiverReach:
    """One perennial or seasonal river reach available for gravity millrace diversion."""

    id: UUID
    geometry: LineString
    discharge_m3s: float
    width_m: float
    stages_m: tuple[float, float] = (0.0, 0.0)
    downstream_id: UUID | None = None
    perennial: bool = True
    pinned: bool = False

    def length_m(self) -> float:
        """Arc length (m) of this river reach centreline."""
        return float(self.geometry.length)

    def water_level_at(self, s: float) -> float:
        """Water surface elevation (m) at normalized station `s` in `[0.0, 1.0]`."""
        t = min(1.0, max(0.0, s))
        return self.stages_m[0] + (self.stages_m[1] - self.stages_m[0]) * t

    def total_drop_m(self) -> float:
        """Total elevation drop (m) from upstream start to downstream end."""
        return self.stages_m[0] - self.stages_m[1]

    def slope(self) -> float:
        """Average water-surface grade (m/m) along this reach."""
        length = self.length_m()
        return self.total_drop_m() / length if length > 0.0 else 0.0

    def is_millable(self) -> bool:
        """True when perennial discharge, length, and head drop can drive a millrace."""
        if not self.perennial or self.pinned:
            return False
        if self.discharge_m3s < MIN_MILL_DISCHARGE_M3S:
            return False
        return self.length_m() >= MIN_REACH_LENGTH_M and self.total_drop_m() >= MIN_HEAD_DROP_M


@dataclass(frozen=True)
class MillSiteTarget:
    """Target mill facility identity, footprint geometry, and entry point."""

    mill_id: UUID
    geometry: Geometry
    entry: XY
    lot_id: UUID | None = None

    def bank_distance(self, reach: MillRiverReach) -> float:
        """Clearance (m) between this mill site and the edge of `reach`."""
        return float(self.geometry.distance(reach.geometry)) - 0.5 * reach.width_m


@dataclass(frozen=True)
class MillraceGround:
    """Private blockers, public easement commons, water bodies and elevation sampler."""

    private_blockers: tuple[Geometry, ...] = ()
    easement_commons: tuple[Geometry, ...] = ()
    water_polygons: tuple[Geometry, ...] = ()
    height_fn: HeightSampler | None = None

    def sample_ground(
        self, points: np.ndarray[tuple[int, int], np.dtype[np.float64]]
    ) -> np.ndarray[tuple[int], np.dtype[np.float64]] | None:
        """Evaluate ground elevations (m) at sample coordinates, or None when flat."""
        if self.height_fn is None:
            return None
        sampler = self.height_fn
        values = [
            sampler((float(points.item(i, 0)), float(points.item(i, 1))))
            for i in range(len(points))
        ]
        return np.asarray(values, dtype=np.float64)

    def build_index(self) -> MillraceObstacleIndex:
        """Compile an `STRtree`-backed spatial obstacle index from this ground."""
        return MillraceObstacleIndex.from_ground(self)


class MillraceObstacleIndex:
    """`STRtree`-backed private-blocker, dynamic-work and standing-water obstacle index."""

    def __init__(
        self,
        blockers: tuple[Geometry, ...],
        blocker_lots: tuple[UUID | None, ...],
        waters: tuple[Geometry, ...],
    ) -> None:
        self._blockers = blockers
        self._blocker_lots = blocker_lots
        self._blocker_tree = STRtree(list(blockers)) if blockers else None
        self._water_tree = STRtree(list(waters)) if waters else None
        self._dynamic_blockers: list[Geometry] = []

    @classmethod
    def from_ground(cls, ground: MillraceGround) -> MillraceObstacleIndex:
        """Build an index directly from `MillraceGround` tuples."""
        blockers = tuple(g for g in ground.private_blockers if not g.is_empty)
        waters = tuple(g for g in ground.water_polygons if not g.is_empty)
        return cls(blockers, tuple(None for _ in blockers), waters)

    @classmethod
    def from_owned_blockers(
        cls,
        owned_blockers: Sequence[tuple[Geometry, UUID | None]],
        waters: Sequence[Geometry],
    ) -> MillraceObstacleIndex:
        """Build an index tagging each private blocker with its owning lot ID."""
        clean = [(g, lot_id) for g, lot_id in owned_blockers if not g.is_empty]
        blockers = tuple(item[0] for item in clean)
        lot_ids = tuple(item[1] for item in clean)
        clean_waters = tuple(g for g in waters if not g.is_empty)
        return cls(blockers, lot_ids, clean_waters)

    def add_dynamic_blocker(self, footprint: Geometry) -> None:
        """Register an accepted outdoor facility or millrace bed to prevent overlap."""
        if not footprint.is_empty:
            self._dynamic_blockers.append(footprint)

    def is_obstructed(
        self,
        bed: Geometry,
        overland_bed: Geometry,
        skip_lot_id: UUID | None,
    ) -> bool:
        """True when `bed` hits private/dynamic blockers or `overland_bed` hits standing water."""
        if self._water_tree is not None and len(
            self._water_tree.query(overland_bed, predicate="intersects")
        ):
            return True
        if any(geom.intersects(bed) for geom in self._dynamic_blockers):
            return True
        if self._blocker_tree is None:
            return False
        hits = self._blocker_tree.query(bed, predicate="intersects")
        for pos in range(len(hits)):
            idx = int(hits.item(pos))
            owner = self._blocker_lots[idx]
            if skip_lot_id is not None and owner == skip_lot_id:
                continue
            return True
        return False


class _ReachCollisionIndex:
    """`STRtree` index over all river reaches for O(log R) candidate & cross-reach queries."""

    def __init__(self, reaches: Sequence[MillRiverReach]) -> None:
        self._reaches = tuple(reaches)
        self._tree = STRtree([r.geometry for r in self._reaches]) if self._reaches else None
        self._max_half_w = max((0.5 * r.width_m for r in self._reaches), default=0.0)

    def millable_candidates(self, site: MillSiteTarget) -> list[MillRiverReach]:
        """Return millable reaches within `MAX_MILL_BANK_DISTANCE_M`, ordered closest first."""
        if self._tree is None:
            return []
        search_dist = MAX_MILL_BANK_DISTANCE_M + self._max_half_w
        hits = self._tree.query(site.geometry, predicate="dwithin", distance=search_dist)
        candidates: list[MillRiverReach] = []
        for pos in range(len(hits)):
            reach = self._reaches[int(hits.item(pos))]
            if reach.is_millable() and site.bank_distance(reach) <= MAX_MILL_BANK_DISTANCE_M:
                candidates.append(reach)
        candidates.sort(key=lambda r: (site.bank_distance(r), -r.discharge_m3s, str(r.id)))
        return candidates

    def hits_other_reach(self, overland_bed: Geometry, source_id: UUID) -> bool:
        """True when `overland_bed` encroaches on any river reach other than `source_id`."""
        if self._tree is None or overland_bed.is_empty:
            return False
        hits = self._tree.query(overland_bed, predicate="dwithin", distance=self._max_half_w)
        for pos in range(len(hits)):
            other = self._reaches[int(hits.item(pos))]
            if other.id == source_id:
                continue
            if float(other.geometry.distance(overland_bed)) < 0.5 * other.width_m:
                return True
        return False


def _wheel_point_for_reach(site: MillSiteTarget, reach: MillRiverReach) -> XY | None:
    """Anchor the waterwheel near the midpoint of the river-facing face of `site.geometry`."""
    min_clear = 0.5 * reach.width_m + MIN_WHEEL_CLEARANCE_M
    rep = site.geometry.representative_point()
    river_mid = reach.geometry.interpolate(float(reach.geometry.project(rep)))
    face_pt, _ = nearest_points(site.geometry, river_mid)
    if float(face_pt.distance(reach.geometry)) >= min_clear:
        return (float(face_pt.x), float(face_pt.y))
    near_site, _ = nearest_points(site.geometry, reach.geometry)
    if float(near_site.distance(reach.geometry)) >= min_clear:
        return (float(near_site.x), float(near_site.y))
    entry_pt = Point(site.entry[0], site.entry[1])
    if float(entry_pt.distance(reach.geometry)) >= min_clear:
        return site.entry
    if float(rep.distance(reach.geometry)) >= min_clear:
        return (float(rep.x), float(rep.y))
    return None


def _reach_tangent(reach: MillRiverReach, station: float) -> XY | None:
    """Unit tangent vector along `reach` at normalized `station`."""
    s0 = max(0.0, station - TANGENT_EPS)
    s1 = min(1.0, station + TANGENT_EPS)
    if s1 <= s0:
        return None
    p0 = reach.geometry.interpolate(s0, normalized=True)
    p1 = reach.geometry.interpolate(s1, normalized=True)
    dx = float(p1.x) - float(p0.x)
    dy = float(p1.y) - float(p0.y)
    norm = hypot(dx, dy)
    if norm <= 0.0:
        return None
    return (dx / norm, dy / norm)


def _valid_channel(line: LineString, reach: MillRiverReach) -> LineString | None:
    """Check simplicity, length bounds, and that trimmed interior never re-crosses `reach`."""
    length = float(line.length)
    if not line.is_simple or length < MIN_CHANNEL_LEN_M or length > MAX_CHANNEL_LEN_M:
        return None
    interior = substring(line, INTERIOR_TRIM_EPS, 1.0 - INTERIOR_TRIM_EPS, normalized=True)
    if interior.intersects(reach.geometry):
        return None
    return line


def _easement_waypoints(
    intake: XY,
    wheel: XY,
    tail: XY,
    easements: tuple[Geometry, ...],
) -> LineString | None:
    """Build an easement-centered polyline threading public `COMMON`/`COURT` corridors."""
    if not easements:
        return None
    corridor = LineString((intake, wheel, tail)).buffer(EASEMENT_SEARCH_PAD_M)
    touching = [geom for geom in easements if not geom.is_empty and geom.intersects(corridor)]
    if not touching:
        return None
    best = max(touching, key=lambda g: float(g.intersection(corridor).area))
    up_mid = Point(0.5 * (intake[0] + wheel[0]), 0.5 * (intake[1] + wheel[1]))
    down_mid = Point(0.5 * (wheel[0] + tail[0]), 0.5 * (wheel[1] + tail[1]))
    _, up_pt = nearest_points(up_mid, best)
    _, down_pt = nearest_points(down_mid, best)
    return LineString(
        (
            intake,
            (float(up_pt.x), float(up_pt.y)),
            wheel,
            (float(down_pt.x), float(down_pt.y)),
            tail,
        )
    )


def _candidate_channels(
    reach: MillRiverReach,
    stations: tuple[float, float, float],
    wheel: XY,
    easements: tuple[Geometry, ...],
) -> tuple[LineString, ...]:
    """Return ordered valid candidate traces: smooth tangent bend, direct chord, easement route."""
    f_in, f_wheel, f_out = stations
    in_pt = reach.geometry.interpolate(f_in, normalized=True)
    out_pt = reach.geometry.interpolate(f_out, normalized=True)
    intake: XY = (float(in_pt.x), float(in_pt.y))
    tail: XY = (float(out_pt.x), float(out_pt.y))

    raw_traces: list[LineString] = []
    tangent = _reach_tangent(reach, f_wheel)
    min_clear = 0.5 * reach.width_m + MIN_WHEEL_CLEARANCE_M
    smooth_coords: list[XY] = [intake]
    up_len = hypot(wheel[0] - intake[0], wheel[1] - intake[1])
    if tangent is not None and up_len > SMOOTH_BEND_THRESHOLD_M:
        step = min(MAX_SMOOTH_TANGENT_M, up_len * SMOOTH_TANGENT_SHARE)
        pre: XY = (wheel[0] - tangent[0] * step, wheel[1] - tangent[1] * step)
        if float(Point(pre[0], pre[1]).distance(reach.geometry)) >= min_clear:
            smooth_coords.append(pre)
    smooth_coords.append(wheel)
    down_len = hypot(tail[0] - wheel[0], tail[1] - wheel[1])
    if tangent is not None and down_len > SMOOTH_BEND_THRESHOLD_M:
        step = min(MAX_SMOOTH_TANGENT_M, down_len * SMOOTH_TANGENT_SHARE)
        post: XY = (wheel[0] + tangent[0] * step, wheel[1] + tangent[1] * step)
        if float(Point(post[0], post[1]).distance(reach.geometry)) >= min_clear:
            smooth_coords.append(post)
    smooth_coords.append(tail)

    if len(smooth_coords) > DIRECT_CHORD_COORDS:
        raw_traces.append(LineString(smooth_coords))
    raw_traces.append(LineString((intake, wheel, tail)))
    eased = _easement_waypoints(intake, wheel, tail, easements)
    if eased is not None:
        raw_traces.append(eased)

    valid: list[LineString] = []
    for trace in raw_traces:
        checked = _valid_channel(trace, reach)
        if checked is not None:
            valid.append(checked)
    return tuple(valid)


def _validate_ground_cut(
    channel: LineString,
    stages_m: tuple[float, float],
    ground: MillraceGround,
) -> bool:
    """Vectorized validation that channel excavation cut stays within `[-0.95, 2.5]` m."""
    if ground.height_fn is None:
        return True
    count = max(MIN_POLYLINE_COORDS, ceil(float(channel.length) / GROUND_SAMPLE_STEP_M))
    fracs = np.linspace(1.0 / count, (count - 1) / count, count - 1, dtype=np.float64)
    sample_points = [channel.interpolate(float(f), normalized=True) for f in fracs]
    pts = np.asarray(geo.get_coordinates(sample_points), dtype=np.float64)
    elevations = ground.sample_ground(pts)
    if elevations is None:
        return True
    levels = stages_m[0] + fracs * (stages_m[1] - stages_m[0])
    cuts = elevations - levels
    return bool(np.all((cuts >= MIN_GROUND_CUT_M) & (cuts <= MAX_GROUND_CUT_M)))


def _candidate_station_pairs(
    reach: MillRiverReach,
    f_wheel: float,
    jitter: float,
) -> tuple[tuple[float, float], ...]:
    """Generate deterministic `(f_intake, f_tail)` gravity-head candidate pairs around `f_wheel`."""
    length = reach.length_m()
    drop = reach.total_drop_m()
    if length <= 0.0 or drop < MIN_HEAD_DROP_M:
        return ()
    margin = MIN_END_MARGIN_M / length
    min_df = (MIN_HEAD_DROP_M / drop) * HEAD_DROP_SAFETY_FACTOR
    if 1.0 - 2.0 * margin < min_df:
        return ()

    skew = (jitter - 0.5) * 2.0 * JITTER_HALF_SPAN
    half_tight = 0.5 * min_df * DEFAULT_HALF_SPAN_MULT
    half_wide = 0.5 * min_df * WIDE_HALF_SPAN_MULT
    raw_pairs = (
        (f_wheel - half_tight * (1.0 + skew), f_wheel + half_tight * (1.0 - skew)),
        (f_wheel - min_df * 0.72, f_wheel + min_df * 0.42),
        (f_wheel - min_df * 0.42, f_wheel + min_df * 0.72),
        (f_wheel - half_wide, f_wheel + half_wide),
    )
    valid: list[tuple[float, float]] = []
    for raw_in, raw_out in raw_pairs:
        f_in = max(margin, min(f_wheel - MIN_SPLIT_SPAN, raw_in))
        f_out = min(1.0 - margin, max(f_wheel + MIN_SPLIT_SPAN, raw_out))
        if f_out - f_in < min_df:
            deficit = min_df - (f_out - f_in)
            f_in = max(margin, f_in - 0.5 * deficit)
            f_out = min(1.0 - margin, f_out + 0.5 * deficit)
        head_drop = reach.water_level_at(f_in) - reach.water_level_at(f_out)
        in_bounds = margin <= f_in < f_wheel < f_out <= 1.0 - margin
        if in_bounds and head_drop >= MIN_HEAD_DROP_M:
            valid.append((f_in, f_out))
    return tuple(valid)


@dataclass(frozen=True)
class _ReachPlanningEnv:
    """Cohesive obstacle, reach-collision and elevation bundle for routing on one reach."""

    ground: MillraceGround
    obstacles: MillraceObstacleIndex
    reach_index: _ReachCollisionIndex
    jitter: float


def _evaluate_trace(
    channel: LineString,
    reach: MillRiverReach,
    source_envelope: Geometry,
    width_m: float,
    check_ctx: tuple[MillSiteTarget, tuple[float, float], _ReachPlanningEnv],
) -> Geometry | None:
    """Validate ground cut, private blockers, standing water and other reaches for one trace."""
    site, stages_m, env = check_ctx
    if not _validate_ground_cut(channel, stages_m, env.ground):
        return None
    bed = channel.buffer(0.5 * width_m, cap_style="flat", join_style="round")
    overland_bed = bed.difference(source_envelope) if not bed.is_empty else bed
    if overland_bed.is_empty:
        return None
    blocked = env.obstacles.is_obstructed(
        bed, overland_bed, site.lot_id
    ) or env.reach_index.hits_other_reach(overland_bed, reach.id)
    return None if blocked else bed


def _try_reach(
    site: MillSiteTarget,
    reach: MillRiverReach,
    env: _ReachPlanningEnv,
) -> Millrace | None:
    """Attempt to route a gravity millrace from `reach` past `site`."""
    wheel = _wheel_point_for_reach(site, reach)
    if wheel is None:
        return None
    f_wheel = float(reach.geometry.project(Point(wheel[0], wheel[1]), normalized=True))
    flow = min(reach.discharge_m3s * DIVERSION_SHARE, MAX_MILLRACE_FLOW_M3S)
    if flow <= 0.0 or flow >= reach.discharge_m3s:
        return None
    width_m = max(sqrt(flow / FLOW_WIDTH_DIVISOR), MIN_MILLRACE_WIDTH_M)
    source_envelope = reach.geometry.buffer(0.5 * reach.width_m + SOURCE_BANK_TOL_M)

    for f_in, f_out in _candidate_station_pairs(reach, f_wheel, env.jitter):
        stages_m = (reach.water_level_at(f_in), reach.water_level_at(f_out))
        traces = _candidate_channels(
            reach, (f_in, f_wheel, f_out), wheel, env.ground.easement_commons
        )
        for channel in traces:
            bed = _evaluate_trace(channel, reach, source_envelope, width_m, (site, stages_m, env))
            if bed is None:
                continue
            bypass_geom = substring(reach.geometry, f_in, f_out, normalized=True)
            support = bed.union(bypass_geom.buffer(0.5 * reach.width_m))
            in_pt = reach.geometry.interpolate(f_in, normalized=True)
            out_pt = reach.geometry.interpolate(f_out, normalized=True)
            return Millrace(
                mill_id=site.mill_id,
                reach_id=reach.id,
                intake=(float(in_pt.x), float(in_pt.y)),
                return_to=(float(out_pt.x), float(out_pt.y)),
                wheel=wheel,
                channel=channel,
                support=support,
                bed=bed,
                width_m=width_m,
                flow_m3_s=flow,
                stages_m=stages_m,
            )
    return None


def plan_millrace(
    site: MillSiteTarget,
    reaches: Sequence[MillRiverReach],
    ground: MillraceGround,
    seed: int,
    *,
    obstacle_index: MillraceObstacleIndex | None = None,
) -> Millrace | None:
    """Procedurally route a gravity-fed millrace from a qualifying perennial reach to `site`.

    Checks private blockers and standing water via `STRtree` (excluding the source river's own
    channel envelope) while allowing negotiated easements across public `COMMON`/`COURT`/`SQUARE`
    lots and road crossings.
    """
    reach_index = _ReachCollisionIndex(reaches)
    candidates = reach_index.millable_candidates(site)
    if not candidates:
        return None

    obstacles = obstacle_index if obstacle_index is not None else ground.build_index()
    jitter = float(
        keyed(seed, "street.millrace.span", [key(site.mill_id, "millrace-span")], 1).item(0, 0)
    )
    env = _ReachPlanningEnv(
        ground=ground,
        obstacles=obstacles,
        reach_index=reach_index,
        jitter=jitter,
    )
    for reach in candidates:
        planned = _try_reach(site, reach, env)
        if planned is not None:
            return planned
    return None


def _as_linestring(geom: Geometry) -> LineString | None:
    """Narrow a substring or channel geometry to a non-degenerate `LineString`."""
    if isinstance(geom, LineString) and len(geom.coords) >= MIN_POLYLINE_COORDS:
        return geom
    return None


@dataclass(frozen=True)
class _ValidatedDiversion:
    """One validated millrace attachment on its source river reach."""

    race: Millrace
    f_in: float
    f_out: float
    stage_in: float
    stage_out: float
    channel: LineString


def _validate_diversion(
    reach: MillRiverReach,
    race: Millrace,
) -> _ValidatedDiversion | None:
    """Validate that `race` attaches cleanly to `reach` with valid flow and geometry."""
    channel = _as_linestring(race.channel)
    if channel is None or race.flow_m3_s <= 0.0 or race.flow_m3_s >= reach.discharge_m3s:
        return None
    in_pt = Point(race.intake[0], race.intake[1])
    out_pt = Point(race.return_to[0], race.return_to[1])
    f_in = float(reach.geometry.project(in_pt, normalized=True))
    f_out = float(reach.geometry.project(out_pt, normalized=True))
    if not (MIN_SPLIT_SPAN < f_in < f_out < 1.0 - MIN_SPLIT_SPAN):
        return None
    tol = 0.5 * reach.width_m + STATION_TOL_M
    in_dist = float(in_pt.distance(reach.geometry.interpolate(f_in, normalized=True)))
    out_dist = float(out_pt.distance(reach.geometry.interpolate(f_out, normalized=True)))
    stage_in = reach.water_level_at(f_in)
    stage_out = reach.water_level_at(f_out)
    if in_dist > tol or out_dist > tol or not (isfinite(stage_in) and isfinite(stage_out)):
        return None
    return _ValidatedDiversion(
        race=race,
        f_in=f_in,
        f_out=f_out,
        stage_in=stage_in,
        stage_out=stage_out,
        channel=channel,
    )


def _merge_stations(raw: Sequence[float]) -> tuple[float, ...]:
    """Return sorted unique station breakpoints in `[0.0, 1.0]` merging tiny slivers."""
    ordered = sorted(raw)
    merged: list[float] = [0.0]
    for s in ordered:
        if s <= merged[-1] + MIN_SPLIT_SPAN or s >= 1.0 - MIN_SPLIT_SPAN:
            continue
        merged.append(s)
    merged.append(1.0)
    return tuple(merged)


def _select_positive_bypass(
    reach_discharge: float,
    candidates: list[_ValidatedDiversion],
) -> tuple[_ValidatedDiversion, ...]:
    """Accept diversions whose cumulative overlap never drives any bypass segment `<= 0`."""
    accepted: list[_ValidatedDiversion] = []
    for item in candidates:
        trial = [*accepted, item]
        stations = _merge_stations([v for d in trial for v in (d.f_in, d.f_out)])
        ok = True
        for s0, s1 in pairwise(stations):
            mid = 0.5 * (s0 + s1)
            diverted = sum(d.race.flow_m3_s for d in trial if d.f_in <= mid <= d.f_out)
            if reach_discharge - diverted <= MIN_BYPASS_DISCHARGE_M3S:
                ok = False
                break
        if ok:
            accepted.append(item)
    return tuple(accepted)


def _segment_id(
    reach: MillRiverReach,
    accepted: tuple[_ValidatedDiversion, ...],
    seg_idx: int,
    seg_count: int,
) -> UUID:
    """Assign deterministic segment IDs preserving canonical single-mill identities."""
    if seg_idx == 0:
        return reach.id
    if len(accepted) == 1 and seg_count == SINGLE_MILL_SEGMENTS:
        label = "bypassed-reach" if seg_idx == 1 else "tailwater-reach"
        return identity(accepted[0].race.mill_id, label)
    return identity(reach.id, f"split-segment/{seg_idx}")


def _split_reach_events(
    reach: MillRiverReach,
    attached: Sequence[Millrace],
) -> tuple[MillRiverReach, ...]:
    """Split `reach` across all valid millraces at sorted station events conserving discharge."""
    valid = [div for race in attached if (div := _validate_diversion(reach, race)) is not None]
    if not valid:
        return (reach,)
    valid.sort(key=lambda d: (d.f_in, d.f_out, str(d.race.mill_id)))
    accepted = _select_positive_bypass(reach.discharge_m3s, valid)
    if not accepted:
        return (reach,)

    stations = _merge_stations([v for d in accepted for v in (d.f_in, d.f_out)])
    seg_count = len(stations) - 1
    seg_ids = tuple(_segment_id(reach, accepted, idx, seg_count) for idx in range(seg_count))

    segments: list[MillRiverReach] = []
    for idx in range(seg_count):
        s0, s1 = stations[idx], stations[idx + 1]
        geom = _as_linestring(substring(reach.geometry, s0, s1, normalized=True))
        if geom is None:
            return (reach,)
        mid = 0.5 * (s0 + s1)
        diverted = sum(d.race.flow_m3_s for d in accepted if d.f_in <= mid <= d.f_out)
        downstream = seg_ids[idx + 1] if idx + 1 < seg_count else reach.downstream_id
        segments.append(
            MillRiverReach(
                id=seg_ids[idx],
                geometry=geom,
                discharge_m3s=reach.discharge_m3s - diverted,
                width_m=reach.width_m,
                stages_m=(reach.water_level_at(s0), reach.water_level_at(s1)),
                downstream_id=downstream,
                perennial=reach.perennial,
                pinned=reach.pinned,
            )
        )

    raceways: list[MillRiverReach] = []
    for item in accepted:
        rejoin_idx = min(
            range(seg_count),
            key=lambda i: abs(stations[i] - item.f_out),
        )
        raceways.append(
            MillRiverReach(
                id=identity(item.race.mill_id, "millrace"),
                geometry=item.channel,
                discharge_m3s=item.race.flow_m3_s,
                width_m=item.race.width_m,
                stages_m=(item.stage_in, item.stage_out),
                downstream_id=seg_ids[rejoin_idx],
                perennial=reach.perennial,
                pinned=False,
            )
        )

    if len(accepted) == 1 and len(segments) == SINGLE_MILL_SEGMENTS:
        return (segments[0], segments[1], raceways[0], segments[2])
    return (*segments, *raceways)


def split_reach_for_millraces(
    reaches: Sequence[MillRiverReach],
    millraces: Sequence[Millrace],
) -> tuple[MillRiverReach, ...]:
    """Non-destructively split source reaches at all sorted millrace station events.

    Supports single, sequential, shared-endpoint, partially overlapping, and wrapping millraces
    on the same reach, skips any diversion that would drive bypass flow `<= 0`, and conserves
    total discharge at every cross-section without mutating input `reaches`.
    """
    by_reach: dict[UUID, list[Millrace]] = {}
    for race in millraces:
        by_reach.setdefault(race.reach_id, []).append(race)

    out: list[MillRiverReach] = []
    for reach in reaches:
        attached = by_reach.get(reach.id)
        if not attached:
            out.append(reach)
        else:
            out.extend(_split_reach_events(reach, attached))
    return tuple(out)


def largest_polygon(geom: Geometry) -> Polygon | None:
    """Return the largest valid `Polygon` inside `geom`, or None if empty."""
    polys = [p for p in polygons(geom) if not p.is_empty and float(p.area) > 0.0]
    if not polys:
        return None
    return max(polys, key=lambda p: float(p.area))
