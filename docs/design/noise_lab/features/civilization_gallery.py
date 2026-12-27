"""Noise Lab galleries for Copperhead M1 (cultures), M2 (settlements) and M3 (ways & realms).

Supports single-world inspection as well as the canonical 1x / 5x / 25x (nested THROUGH vs
direct STRAIGHT) multi-scale validation ladder on identical ground.
"""

from __future__ import annotations

import json
import math
from collections import Counter
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from time import perf_counter
from uuid import UUID

import matplotlib as mpl

mpl.use("Agg")

import numpy as np
import shapely as geo
from matplotlib import patheffects
from matplotlib.axes import Axes
from matplotlib.figure import Figure
from matplotlib.gridspec import SubplotSpec
from matplotlib.lines import Line2D
from matplotlib.patches import Patch, PathPatch
from matplotlib.path import Path as MplPath
from scipy import ndimage as ndi
from shapely.geometry import LineString, MultiLineString, Point, Polygon
from shapely.geometry.base import BaseGeometry

from atlas.generation import checkpoint as store
from atlas.generation.candidates import Saved
from atlas.generation.copperhead.catalogues.realms import PolityForm, WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    ROLES,
    URBAN_POPULATION_GATE,
    SettlementRole,
    SettlementTier,
)
from atlas.generation.copperhead.processes import stages
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.cultures.people import Cultures, Placed
from atlas.generation.copperhead.products.cultures.traits import (
    FaithPosture,
    PresenceRole,
)
from atlas.generation.copperhead.products.realms import Realm, Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.water import Water
from atlas.generation.copperhead.scale import Bounds
from atlas.generation.copperhead.spatial import copies
from atlas.generation.culture_layers import (
    SPHERE_PALETTE,
    dominant_culture_raster,
    dominant_faith_raster,
)
from atlas.maps.layout import SUBDIVISION

from .ecosystem_gallery import ICE, LAKE, SEA, rgb
from .glacier_gallery import AMBER
from .ice import BG, CYAN, WHITE
from .river_gallery import save, sheet

LINEAR_SUBDIVISION = math.sqrt(SUBDIVISION)
METRES_PER_KM = 1000.0
MIN_LINE_POINTS = 2
MIN_RING_POINTS = 3
MIN_CLOSED_RING_POINTS = 4
MIN_GRID_SLICE = 2
MIN_PCA_COUNT = 2
MIN_ZIPF_COUNT = 2
ELEV_MID_THRESHOLD = 0.45
POP_THOUSAND = 1000
FOUR_PANEL_COUNT = 4
TWO_ROWS = 2
DIRECT_PANEL_IDX = 3
MIN_PIE_FRACTION = 0.01
SCATTER_LABEL_LIMIT = 10
BORDER_PROBE_MAX_M = 90_000.0
MIN_REALM_AREA_FRAC = 0.03
MIN_FOCUS_DRY_FRAC = 0.28
FAITH_NAME_MAX_LEN = 20
LABEL_FLIP_X = 0.62
SCATTER_FLIP_X = 0.56
CHART_PAD_MIN = 0.01
CHART_PAD_MAX_X = 0.99
CHART_PAD_MAX_Y = 0.98
SCATTER_PAD_MIN = 0.02
SCATTER_PAD_MAX = 0.96
SCATTER_NAME_MAX_LEN = 15
ACTIVE_CULTURE_MIN_SHARE = 0.08
EDGE = [patheffects.withStroke(linewidth=2.4, foreground="#0b1720")]
EDGE_THIN = [patheffects.withStroke(linewidth=1.8, foreground="#0b1720")]
CARD_BG = "#13222e"
GRID_INK = "#294152"
MUTED = "#9cb4c0"
GOLD = "#ffd45a"

PRESENCE_COLOURS: dict[PresenceRole, str] = {
    PresenceRole.COSMOPOLITAN: "#5fd4ea",
    PresenceRole.DIASPORA: "#ff9a45",
    PresenceRole.REGIONAL: "#7be082",
    PresenceRole.ISOLATIONIST: "#d67be0",
}

POSTURE_COLOURS: dict[FaithPosture, str] = {
    FaithPosture.SYNCRETIC: "#67e3ed",
    FaithPosture.TOLERANT: "#8fd97b",
    FaithPosture.ORTHODOX: "#f3ba54",
    FaithPosture.MILITANT: "#f0685b",
}

ROLE_COLOURS: dict[SettlementRole, str] = {
    SettlementRole.HARBOR: "#4fc3f7",
    SettlementRole.RIVER_HUB: "#52e0b8",
    SettlementRole.MARKET: "#f6c95e",
    SettlementRole.OASIS: "#ff9b54",
    SettlementRole.SPORE_HAVEN: "#cf74f0",
    SettlementRole.MINING: "#b89f86",
    SettlementRole.FORTRESS: "#eb5e65",
    SettlementRole.SANCTUARY: "#fff1a8",
    SettlementRole.ARCANE_PORT: "#7d90ff",
    SettlementRole.FERRY_CROSSING: "#38d9f5",
    SettlementRole.WAYSTATION: "#f4b942",
    SettlementRole.WOODLAND_CAMP: "#6bd475",
    SettlementRole.FARMING_VILLAGE: "#c9e265",
    SettlementRole.BANDIT_TOWN: "#ff4d6d",
    SettlementRole.MONASTERY: "#e6c3ff",
}

ROLE_SHORT_TAGS: dict[SettlementRole, str] = {
    SettlementRole.HARBOR: "harbor",
    SettlementRole.RIVER_HUB: "river",
    SettlementRole.MARKET: "mkt",
    SettlementRole.OASIS: "oasis",
    SettlementRole.SPORE_HAVEN: "spore",
    SettlementRole.MINING: "mine",
    SettlementRole.FORTRESS: "fort",
    SettlementRole.SANCTUARY: "shrine",
    SettlementRole.ARCANE_PORT: "arcane",
    SettlementRole.FERRY_CROSSING: "ferry",
    SettlementRole.WAYSTATION: "way",
    SettlementRole.WOODLAND_CAMP: "woods",
    SettlementRole.FARMING_VILLAGE: "farm",
    SettlementRole.BANDIT_TOWN: "bandit",
    SettlementRole.MONASTERY: "monast",
}

TIER_MARKERS: dict[SettlementTier, str] = {
    SettlementTier.METROPOLIS: "*",
    SettlementTier.CITY: "D",
    SettlementTier.TOWN: "o",
    SettlementTier.OUTPOST: "^",
}

LOCAL_ROLE_MARKERS: dict[SettlementRole, str] = {
    SettlementRole.MONASTERY: "P",
    SettlementRole.BANDIT_TOWN: "X",
    SettlementRole.FERRY_CROSSING: "s",
    SettlementRole.MINING: "^",
    SettlementRole.FORTRESS: "v",
}

WAY_STYLES: dict[WayKind, tuple[str, str, float]] = {
    WayKind.IMPERIAL_HIGHWAY: ("#ffd45a", "-", 2.1),
    WayKind.TRADE_ROAD: ("#f09c5a", "-", 1.4),
    WayKind.CARAVAN_TRACK: ("#c9a679", "--", 1.05),
    WayKind.RIVERWAY: ("#5ad9e8", "-", 1.35),
    WayKind.COASTAL_LANE: ("#78b7f5", ":", 1.15),
    WayKind.OCEAN_LANE: ("#5886d8", "--", 1.1),
    WayKind.VEIL_CROSSING: ("#ea6bff", "-.", 1.5),
}

POLITY_COLOURS: dict[PolityForm, str] = {
    PolityForm.IMPERIAL_BUREAUCRACY: "#f3c155",
    PolityForm.FEUDAL_KINGDOM: "#e6735c",
    PolityForm.MERCHANT_LEAGUE: "#54c9e8",
    PolityForm.THEOCRATIC_DOMAIN: "#d88cf0",
    PolityForm.CITY_STATE: "#7be08a",
    PolityForm.STEPPE_CONFEDERACY: "#d9a266",
    PolityForm.FRONTIER_MARCH: "#9eb3c2",
}

REALM_PALETTE: tuple[str, ...] = (
    "#e06d53",
    "#4da6c9",
    "#7ab86c",
    "#d4a448",
    "#b072bf",
    "#45b39d",
    "#d97ba0",
    "#8e9be0",
    "#c28d57",
    "#63b888",
    "#db6f6f",
    "#5599d6",
    "#a8b552",
    "#c97ec4",
    "#57b8b3",
    "#e09658",
    "#7e8fc4",
    "#96bd77",
    "#c46c86",
    "#6eb5cf",
)

DOMAIN_LABELS: tuple[str, ...] = (
    "grain",
    "roots",
    "herds",
    "fishing",
    "mining",
    "carrying",
    "density",
    "crafts",
    "magic_workers",
    "corporate_kin",
    "inequality",
    "emigration",
    "closure",
    "ranging",
    "trade_open",
    "brokers",
    "tolls",
    "rule_levels",
    "reach_km",
    "labor_share",
    "war_freq",
    "riding",
    "fortification",
    "clergy_hold",
    "pilgrims",
    "jealous",
    "floor_m2",
    "loan_share",
)


@dataclass(frozen=True)
class ScalePyramid:
    """Paths and bounds for a canonical 1x / 5x / 25x (nested & direct) pyramid."""

    world_path: Path
    region_path: Path
    through_path: Path
    straight_path: Path
    focus: tuple[float, float]
    bounds_5x: Bounds
    bounds_25x: Bounds
    timings_s: dict[str, float]
    manifest_path: Path


@dataclass(frozen=True)
class _PolyStyle:
    facecolor: str
    edgecolor: str
    alpha: float = 0.42
    lw: float = 1.2
    zorder: float = 3.0


@dataclass(frozen=True)
class _LineStyle:
    color: str
    lw: float
    ls: str = "-"
    alpha: float = 0.9
    zorder: float = 4.0


@dataclass(frozen=True)
class _PanelSpec:
    title: str
    note: str = ""
    inherited_ids: frozenset[UUID] = frozenset()
    max_labels: int = 22
    show_role_tag: bool = False


@dataclass(frozen=True)
class _RealmsPanelSpec:
    title: str
    note: str
    realm_colours: dict[UUID, str]
    inherited_way_ids: frozenset[UUID] = frozenset()
    inherited_sett_ids: frozenset[UUID] = frozenset()


def load_world(path: Path) -> World:
    """Decode a Copperhead World from either a raw World checkpoint or a published Saved pack."""
    loaded = store.decode(path.read_bytes())
    if isinstance(loaded, Saved):
        return loaded.world
    if isinstance(loaded, World):
        return loaded
    raise TypeError(f"Expected World or Saved checkpoint in {path}, got {type(loaded).__name__}")


def _save_world(world: World, path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(store.encode(world))


def _ensure_stage(world: World, parent: World | None, through: str = "realms") -> World:
    if world.find(Realms) is not None and world.find(Ways) is not None:
        return world
    return stages.advance(world, parent, through=through)


def _clamp_window(
    outer: Bounds, centre: tuple[float, float], width: float, height: float
) -> Bounds:
    west, south, east, north = outer
    hw = min(width, east - west) * 0.5
    hh = min(height, north - south) * 0.5
    cx = min(max(centre[0], west + hw), east - hw)
    cy = min(max(centre[1], south + hh), north - hh)
    return (cx - hw, cy - hh, cx + hw, cy + hh)


def _focus_candidates(world: World) -> list[tuple[float, float]]:
    """Gather candidate focus coordinates from settlements and inter-realm border crossings."""
    settlements = world.find(Settlements)
    if settlements is None or not settlements.places.resolved:
        return []
    resolved = tuple(settlements.places.resolved)
    pts_by_id = {s.id: (float(s.centre.x), float(s.centre.y)) for s in resolved}
    candidates = list(pts_by_id.values())

    realms = world.find(Realms)
    ways = world.find(Ways)
    if realms is None or ways is None:
        return candidates

    realm_by_st = {
        sid: subj.id for subj in realms.polities.resolved for sid in subj.domain.settlement_ids
    }
    for subj in ways.routes.resolved:
        r_a = realm_by_st.get(subj.domain.first)
        r_b = realm_by_st.get(subj.domain.second)
        if r_a is None or r_b is None or r_a == r_b:
            continue
        mid = subj.geometry.interpolate(0.5, normalized=True)
        candidates.append((float(mid.x), float(mid.y)))
    return candidates


def _score_focus_candidate(
    world: World,
    candidate: tuple[float, float],
    win_size: tuple[float, float],
    grid_pts: tuple[np.ndarray, np.ndarray],
) -> float:
    """Score a focal point for multi-realm border, coast/river, major city and wild frontier."""
    w25, h25 = win_size
    win_bounds = _clamp_window(world.scale.bounds, candidate, w25, h25)
    win_box = geo.box(*win_bounds)
    win_area = max(1.0, float(win_box.area))
    probe_r = min(BORDER_PROBE_MAX_M, 0.35 * min(w25, h25))
    centre_pt = Point(candidate)

    gx, gy = grid_pts
    in_win = (
        (gx >= win_bounds[0])
        & (gx <= win_bounds[2])
        & (gy >= win_bounds[1])
        & (gy <= win_bounds[3])
    )
    total_cells = int(in_win.sum())
    if total_cells == 0:
        return -10.0
    marine_frac = float((in_win & world.marine).sum()) / float(total_cells)
    dry_frac = 1.0 - marine_frac
    if dry_frac < MIN_FOCUS_DRY_FRAC:
        return -5.0 + dry_frac

    # Ideal coastal frame has 12%-52% marine water so a visible coastline crosses the crop.
    coast_score = 1.8 * max(0.0, 1.0 - abs(marine_frac - 0.30) / 0.28)
    realms = world.find(Realms)
    border_score, wild_score = _score_realms_in_window(
        realms, centre_pt, win_box, (probe_r, win_area, dry_frac)
    )
    city_score = _score_settlements_in_window(world.find(Settlements), win_box, centre_pt, probe_r)
    return border_score + coast_score + city_score + wild_score


def _score_realms_in_window(
    realms: Realms | None,
    centre_pt: Point,
    win_box: BaseGeometry,
    metrics: tuple[float, float, float],
) -> tuple[float, float]:
    probe_r, win_area, dry_frac = metrics
    if realms is None or not realms.polities.resolved:
        return 0.0, 0.0
    near_border = 0
    in_window = 0
    claimed_area = 0.0
    for subj in realms.polities.resolved:
        if float(centre_pt.distance(subj.geometry)) <= probe_r:
            near_border += 1
        if subj.geometry.intersects(win_box):
            part_area = float(subj.geometry.intersection(win_box).area)
            claimed_area += part_area
            if part_area >= MIN_REALM_AREA_FRAC * win_area:
                in_window += 1
    if near_border >= MIN_LINE_POINTS:
        border_score = 4.2 + min(1.5, 0.75 * (near_border - MIN_LINE_POINTS))
    elif in_window >= MIN_LINE_POINTS:
        border_score = 1.8 + min(1.0, 0.5 * (in_window - MIN_LINE_POINTS))
    else:
        border_score = 0.0
    dry_area = max(1.0, win_area * dry_frac)
    unclaimed_frac = max(0.0, 1.0 - claimed_area / dry_area)
    wild_score = 1.25 * max(0.0, 1.0 - abs(unclaimed_frac - 0.28) / 0.28)
    return border_score, wild_score


def _score_settlements_in_window(
    settlements: Settlements | None,
    win_box: BaseGeometry,
    centre_pt: Point,
    probe_r: float,
) -> float:
    if settlements is None:
        return 0.0
    in_win = [s for s in settlements.places.resolved if s.centre.intersects(win_box)]
    if not in_win:
        return 0.0
    max_pop = max(s.domain.population for s in in_win)
    pop_score = 1.3 * min(1.0, math.log1p(max_pop) / 12.0)
    near_n = sum(1 for s in in_win if float(centre_pt.distance(s.centre)) <= probe_r * 1.8)
    harbor_river = max(
        (max(s.domain.supports.harbor, s.domain.supports.river) for s in in_win),
        default=0.0,
    )
    return pop_score + min(0.8, 0.22 * near_n) + 0.75 * harbor_river


def auto_focus(world: World) -> tuple[float, float]:
    """Choose a focal point putting a multi-realm border, coast/river, city & wilds in 25x frame."""
    candidates = _focus_candidates(world)
    if not candidates:
        x, y = world.terrain.grid.points()
        dry = ~world.marine
        if np.any(dry):
            return float(np.median(x[dry])), float(np.median(y[dry]))
        w, s, e, n = world.scale.bounds
        return 0.5 * (w + e), 0.5 * (s + n)

    w25 = world.scale.width / (LINEAR_SUBDIVISION * LINEAR_SUBDIVISION)
    h25 = world.scale.height / (LINEAR_SUBDIVISION * LINEAR_SUBDIVISION)
    grid_pts = world.terrain.grid.points()
    return max(
        candidates,
        key=lambda pt: _score_focus_candidate(world, pt, (w25, h25), grid_pts),
    )


def prepare_scales(
    world_ckpt: Path,
    out: Path,
    *,
    focus: tuple[float, float] | None = None,
    resume: bool = False,
) -> ScalePyramid:
    """Build or reuse a canonical SUBDIVISION=25 (x5 linear per level) multi-scale pyramid."""
    out.mkdir(parents=True, exist_ok=True)
    world = _ensure_stage(load_world(world_ckpt), None, through="realms")
    chosen = focus if focus is not None else auto_focus(world)

    w5 = world.scale.width / LINEAR_SUBDIVISION
    h5 = world.scale.height / LINEAR_SUBDIVISION
    bounds_5x = _clamp_window(world.scale.bounds, chosen, w5, h5)

    w25 = w5 / LINEAR_SUBDIVISION
    h25 = h5 / LINEAR_SUBDIVISION
    bounds_25x = _clamp_window(bounds_5x, chosen, w25, h25)

    region_path = out / "region_5x.ckpt"
    through_path = out / "finer_through_25x.ckpt"
    straight_path = out / "finer_straight_25x.ckpt"
    timings: dict[str, float] = {}

    def build_or_resume(target: Path, label: str, parent: World, bounds: Bounds) -> World:
        t0 = perf_counter()
        if resume and target.exists():
            loaded = load_world(target)
            if loaded.find(Realms) is None or loaded.find(Ways) is None:
                loaded = stages.advance(loaded, parent, through="realms")
                _save_world(loaded, target)
            timings[label] = round(perf_counter() - t0, 3)
            return loaded
        child = stages.region(parent, bounds, through="realms")
        _save_world(child, target)
        timings[label] = round(perf_counter() - t0, 3)
        return child

    region_5x = build_or_resume(region_path, "region_5x", world, bounds_5x)
    build_or_resume(through_path, "finer_through_25x", region_5x, bounds_25x)
    build_or_resume(straight_path, "finer_straight_25x", world, bounds_25x)

    manifest_path = out / "scales_manifest.json"
    manifest = {
        "worldCheckpoint": str(world_ckpt),
        "subdivisionArea": SUBDIVISION,
        "linearFactor": LINEAR_SUBDIVISION,
        "focusM": [round(chosen[0], 1), round(chosen[1], 1)],
        "bounds": {
            "world": [round(v, 1) for v in world.scale.bounds],
            "region_5x": [round(v, 1) for v in bounds_5x],
            "finer_25x": [round(v, 1) for v in bounds_25x],
        },
        "checkpoints": {
            "world": str(world_ckpt),
            "region_5x": str(region_path),
            "finer_through_25x": str(through_path),
            "finer_straight_25x": str(straight_path),
        },
        "timingsSeconds": timings,
    }
    manifest_path.write_text(json.dumps(manifest, indent=2))
    return ScalePyramid(
        world_path=world_ckpt,
        region_path=region_path,
        through_path=through_path,
        straight_path=straight_path,
        focus=chosen,
        bounds_5x=bounds_5x,
        bounds_25x=bounds_25x,
        timings_s=timings,
        manifest_path=manifest_path,
    )


def _signed_area(pts: np.ndarray) -> float:
    x = pts[:, 0]
    y = pts[:, 1]
    return 0.5 * float(np.sum(x * np.roll(y, -1) - np.roll(x, -1) * y))


def _oriented_ring(coords: np.ndarray, *, ccw: bool) -> np.ndarray:
    pts = np.asarray(coords, dtype=np.float64)[:, :2]
    if len(pts) < MIN_RING_POINTS:
        return pts
    if not np.allclose(pts[0], pts[-1]):
        pts = np.vstack((pts, pts[0]))
    area_val = _signed_area(pts[:-1])
    if (ccw and area_val < 0) or (not ccw and area_val > 0):
        pts = pts[::-1]
    return pts


def polygon_to_path(poly: Polygon) -> MplPath | None:
    """Build a compound Matplotlib Path for a Polygon with properly oriented interior holes."""
    if poly.is_empty:
        return None
    ext = _oriented_ring(np.asarray(poly.exterior.coords), ccw=True)
    if len(ext) < MIN_CLOSED_RING_POINTS:
        return None
    rings = [ext]
    for interior in poly.interiors:
        hole = _oriented_ring(np.asarray(interior.coords), ccw=False)
        if len(hole) >= MIN_CLOSED_RING_POINTS:
            rings.append(hole)
    verts_list: list[np.ndarray] = []
    codes_list: list[np.ndarray] = []
    for ring in rings:
        codes = np.full(len(ring), MplPath.LINETO, dtype=np.uint8)
        codes[0] = MplPath.MOVETO
        codes[-1] = MplPath.CLOSEPOLY
        verts_list.append(ring)
        codes_list.append(codes)
    return MplPath(np.vstack(verts_list), np.concatenate(codes_list))


def draw_polygon_with_holes(
    ax: Axes,
    geom: BaseGeometry,
    world: World,
    style: _PolyStyle,
) -> int:
    """Draw Polygon / MultiPolygon with PathPatch interior holes so inland lakes stay untouched."""
    holes = 0
    for image in copies(geom, world.scale):
        for part in geo.get_parts(image):
            if part.is_empty or not isinstance(part, Polygon):
                continue
            path = polygon_to_path(part)
            if path is None:
                continue
            holes += len(part.interiors)
            patch = PathPatch(
                path,
                facecolor=style.facecolor,
                edgecolor="none",
                alpha=style.alpha,
                zorder=style.zorder,
            )
            ax.add_patch(patch)
            ex = np.asarray(part.exterior.coords)
            ax.plot(
                ex[:, 0],
                ex[:, 1],
                color=style.edgecolor,
                lw=style.lw,
                alpha=0.92,
                zorder=style.zorder + 0.3,
            )
            for hole in part.interiors:
                hx = np.asarray(hole.coords)
                ax.plot(
                    hx[:, 0],
                    hx[:, 1],
                    color=style.edgecolor,
                    lw=max(0.55, style.lw * 0.65),
                    alpha=0.80,
                    zorder=style.zorder + 0.3,
                )
    return holes


def draw_lines(
    ax: Axes,
    geom: BaseGeometry,
    world: World,
    style: _LineStyle,
) -> None:
    """Draw LineString / MultiLineString geometries respecting cylindrical world copies."""
    for image in copies(geom, world.scale):
        for part in geo.get_parts(image):
            if part.is_empty:
                continue
            sub_lines = (
                [part]
                if isinstance(part, LineString)
                else (list(part.geoms) if isinstance(part, MultiLineString) else [])
            )
            for sub in sub_lines:
                coords = np.asarray(sub.coords)
                if len(coords) >= MIN_LINE_POINTS:
                    ax.plot(
                        coords[:, 0],
                        coords[:, 1],
                        color=style.color,
                        lw=style.lw,
                        ls=style.ls,
                        alpha=style.alpha,
                        zorder=style.zorder,
                    )


def terrain_backdrop(
    w: World,
    bounds: Bounds | None = None,
    *,
    grow: int = 2,
    tint_raster: tuple[np.ndarray, tuple[str, ...], dict[str, str]] | None = None,
    tint_alpha: float = 0.55,
) -> tuple[np.ndarray, Bounds]:
    """Render hillshaded terrain + sea + lakes + ice in world-metre coordinates (origin='lower')."""
    grid = w.terrain.grid
    z = w.terrain.heights
    marine = w.marine
    lakes = w.water.submerged() & ~marine
    glaciers = (w.ice.thickness > 1.0) & ~marine

    elev_norm = np.clip(np.maximum(0.0, z) / 2800.0, 0.0, 1.0)
    low = np.array(rgb("#33443c"))
    mid = np.array(rgb("#656c52"))
    high = np.array(rgb("#9c9584"))
    land = np.where(
        (elev_norm < ELEV_MID_THRESHOLD)[..., None],
        low + (elev_norm / ELEV_MID_THRESHOLD)[..., None] * (mid - low),
        mid
        + ((elev_norm - ELEV_MID_THRESHOLD) / (1.0 - ELEV_MID_THRESHOLD))[..., None] * (high - mid),
    )

    image = np.broadcast_to(np.array(rgb(SEA)), (*z.shape, 3)).copy()
    dry = ~marine
    image[dry] = land[dry]
    if tint_raster is not None:
        values, categories, colours = tint_raster
        lut = np.array([rgb(colours.get(cat, "#888888")) for cat in categories])
        idx = np.clip(values.astype(int), 0, len(lut) - 1)
        occupied = dry & (idx > 0)
        image[occupied] = (1.0 - tint_alpha) * image[occupied] + tint_alpha * lut[idx[occupied]]

    image[lakes] = rgb(LAKE)
    image[glaciers] = 0.45 * image[glaciers] + 0.55 * np.array(rgb(ICE))

    if bounds is not None:
        west, south, east, north = bounds
        step = grid.step
        rows = np.flatnonzero((grid.y >= south - step) & (grid.y <= north + step))
        cols = np.flatnonzero((grid.x >= west - step) & (grid.x <= east + step))
        if rows.size >= MIN_GRID_SLICE and cols.size >= MIN_GRID_SLICE:
            r0, r1 = int(rows[0]), int(rows[-1]) + 1
            c0, c1 = int(cols[0]), int(cols[-1]) + 1
            z = z[r0:r1, c0:c1]
            marine = marine[r0:r1, c0:c1]
            image = image[r0:r1, c0:c1]
            xs = grid.x[c0:c1]
            ys = grid.y[r0:r1]
        else:
            xs, ys = grid.x, grid.y
    else:
        xs, ys = grid.x, grid.y

    z_up = ndi.zoom(np.where(marine, 0.0, z), grow, order=1)
    dy, dx = np.gradient(z_up)
    steep = max(float(np.percentile(np.hypot(dx, dy), 96)), 1e-6)
    light = np.clip(1.0 + 0.30 * np.tanh(0.85 * (dx - dy) / steep), 0.65, 1.32)
    img_up = image.repeat(grow, axis=0).repeat(grow, axis=1)
    sea_up = marine.repeat(grow, axis=0).repeat(grow, axis=1)
    shaded = np.clip(img_up * np.where(sea_up, 1.0, light)[..., None], 0.0, 1.0)
    half = grid.step * 0.5
    extent: Bounds = (
        float(xs[0] - half),
        float(ys[0] - half),
        float(xs[-1] + half),
        float(ys[-1] + half),
    )
    return shaded, extent


def _style_chart_ax(ax: Axes, title: str, subtitle: str = "") -> None:
    ax.set_facecolor(CARD_BG)
    ax.set_title(title, color=WHITE, fontsize=12.5, fontweight="bold", loc="left", pad=8)
    if subtitle:
        ax.text(
            1.0,
            1.02,
            subtitle,
            transform=ax.transAxes,
            color=AMBER,
            fontsize=9.5,
            ha="right",
            va="bottom",
        )
    ax.tick_params(colors=MUTED, labelsize=8.5)
    for spine in ax.spines.values():
        spine.set_color(GRID_INK)
        spine.set_linewidth(0.8)
    ax.grid(color=GRID_INK, alpha=0.45, lw=0.6)


def _style_map_ax(ax: Axes, bounds: Bounds, title: str, note: str = "") -> None:
    west, south, east, north = bounds
    ax.set_xlim(west, east)
    ax.set_ylim(south, north)
    ax.set_aspect("equal", adjustable="box")
    ax.set_xticks([])
    ax.set_yticks([])
    for spine in ax.spines.values():
        spine.set_color(GRID_INK)
        spine.set_linewidth(0.9)
    ax.set_title(title, color=WHITE, fontsize=12.5, fontweight="bold", loc="left", pad=7)
    if note:
        ax.text(
            1.0,
            1.015,
            note,
            transform=ax.transAxes,
            color=AMBER,
            fontsize=9.2,
            ha="right",
            va="bottom",
        )


def _ordered_roster(cultures: Cultures) -> list[Placed]:
    out: list[Placed] = []
    seen: set[UUID] = set()
    for item in cultures.roster:
        if item.id not in seen:
            seen.add(item.id)
            out.append(item)
    for subj in cultures.origins.resolved:
        if subj.domain.id not in seen:
            seen.add(subj.domain.id)
            out.append(subj.domain)
    return out


def _culture_colours(cultures: Cultures) -> dict[UUID, str]:
    roster = _ordered_roster(cultures)
    return {p.id: SPHERE_PALETTE[i % len(SPHERE_PALETTE)] for i, p in enumerate(roster)}


def _faith_colours(cultures: Cultures) -> dict[UUID, str]:
    return {
        f.id: REALM_PALETTE[(i + 5) % len(REALM_PALETTE)] for i, f in enumerate(cultures.faiths)
    }


def _realm_colours(realms: Realms | None) -> dict[UUID, str]:
    if realms is None:
        return {}
    ordered = sorted(realms.polities.resolved, key=lambda s: (-s.domain.population, str(s.id)))
    return {s.id: REALM_PALETTE[i % len(REALM_PALETTE)] for i, s in enumerate(ordered)}


def _place_labels(
    ax: Axes,
    entries: list[tuple[float, float, str, str, float]],
    bounds: Bounds,
    *,
    max_labels: int = 24,
) -> None:
    """Place readable, collision-free labels inside bounds."""
    west, south, east, north = bounds
    span_x = max(1.0, east - west)
    span_y = max(1.0, north - south)
    min_dx = span_x * 0.075
    min_dy = span_y * 0.045
    placed: list[tuple[float, float]] = []
    for x, y, text, color, size in entries:
        if len(placed) >= max_labels:
            break
        if not (west <= x <= east and south <= y <= north):
            continue
        if any(abs(x - px) < min_dx and abs(y - py) < min_dy for px, py in placed):
            continue
        placed.append((x, y))
        near_top = y > north - span_y * 0.065
        ax.text(
            x,
            y - span_y * 0.015 if near_top else y + span_y * 0.012,
            text,
            color=color,
            fontsize=size,
            fontweight="bold",
            ha="center",
            va="top" if near_top else "bottom",
            path_effects=EDGE_THIN,
            zorder=9.0,
        )


# ---------------------------------------------------------------------------
# M1: Cultures sheets
# ---------------------------------------------------------------------------


def _plot_cultures_pca(ax: Axes, roster: list[Placed]) -> None:
    if len(roster) < MIN_PCA_COUNT:
        _style_chart_ax(ax, "Cultural domain space (28-dim PCA)", "Too few peoples for PCA")
        return
    mat = np.array([p.people.domain_vector() for p in roster], dtype=np.float64)
    centered = mat - mat.mean(axis=0, keepdims=True)
    _, s_vals, vt = np.linalg.svd(centered, full_matrices=False)
    coords = centered @ vt[:2].T
    var = (s_vals**2) / max(float(np.sum(s_vals**2)), 1e-12)
    pc1_var = 100.0 * float(var[0]) if len(var) > 0 else 0.0
    pc2_var = 100.0 * float(var[1]) if len(var) > 1 else 0.0
    top_x = DOMAIN_LABELS[int(np.argmax(np.abs(vt[0])))] if vt.shape[0] > 0 else "PC1"
    top_y = DOMAIN_LABELS[int(np.argmax(np.abs(vt[1])))] if vt.shape[0] > 1 else "PC2"

    _style_chart_ax(
        ax,
        "28-dim Cultural Domain Space (PCA)",
        f"{len(roster)} peoples   /   PC1+PC2 = {pc1_var + pc2_var:.0f}% var",
    )
    for idx, placed in enumerate(roster):
        col = PRESENCE_COLOURS[placed.role]
        size = 45.0 + 18.0 * math.log1p(placed.livelihood_density_km2)
        ax.scatter(
            coords[idx, 0],
            coords[idx, 1],
            s=size,
            color=col,
            edgecolors="#0b1720",
            linewidths=0.9,
            zorder=4,
        )
        ax.annotate(
            placed.name,
            (coords[idx, 0], coords[idx, 1]),
            xytext=(4, 3),
            textcoords="offset points",
            color=WHITE,
            fontsize=7.6,
            path_effects=EDGE_THIN,
        )
    ax.set_xlabel(f"PC1 ({pc1_var:.1f}% — top: {top_x})", color=MUTED, fontsize=9)
    ax.set_ylabel(f"PC2 ({pc2_var:.1f}% — top: {top_y})", color=MUTED, fontsize=9)
    handles = [
        Line2D(
            [0],
            [0],
            marker="o",
            color="none",
            markerfacecolor=col,
            markeredgecolor="#0b1720",
            markersize=7,
            label=role.value,
        )
        for role, col in PRESENCE_COLOURS.items()
    ]
    ax.legend(
        handles=handles,
        frameon=False,
        labelcolor=WHITE,
        fontsize=8,
        loc="best",
        ncol=2,
    )


def _cell_jitter(pos: int, total: int) -> tuple[float, float]:
    """Deterministic 2D spread inside one discrete (Authority, Livelihood) cell."""
    if total <= 1:
        return 0.0, 0.0
    cols = max(2, math.ceil(math.sqrt(total)))
    rows = max(1, math.ceil(total / cols))
    r, c = divmod(pos, cols)
    jx = ((c + 0.5) / cols - 0.5) * 0.62
    jy = ((r + 0.5) / rows - 0.5) * 0.56
    return jx, jy


def _place_chart_annotations(
    ax: Axes,
    items: list[tuple[float, float, str, str]],
    xlim: tuple[float, float],
    ylim: tuple[float, float],
    *,
    fontsize: float = 7.1,
) -> None:
    """Place non-overlapping chart labels with automatic side-flip near the right edge."""
    x0, x1 = xlim
    y0, y1 = ylim
    span_x = max(1e-6, x1 - x0)
    span_y = max(1e-6, y1 - y0)
    placed: list[tuple[float, float, float, float]] = []
    offsets_right = ((5, 3), (5, -8), (-5, 3), (-5, -8), (0, 8), (0, -10))
    offsets_left = ((-5, 3), (-5, -8), (5, 3), (5, -8), (0, 8), (0, -10))

    for px, py, text, color in items:
        nx = (px - x0) / span_x
        ny = (py - y0) / span_y
        bw = min(0.32, 0.0115 * len(text) + 0.02)
        bh = 0.048
        candidates = offsets_left if nx > LABEL_FLIP_X else offsets_right
        chosen: tuple[int, int, str, str] | None = None
        for dx_pt, dy_pt in candidates:
            ha = "right" if dx_pt < 0 else ("center" if dx_pt == 0 else "left")
            va = "top" if dy_pt < 0 else "bottom"
            bx0 = nx + (0.012 if dx_pt > 0 else (-bw - 0.012 if dx_pt < 0 else -0.5 * bw))
            by0 = ny + (0.010 if dy_pt > 0 else (-bh - 0.010))
            bx1, by1 = bx0 + bw, by0 + bh
            if (
                bx0 < CHART_PAD_MIN
                or bx1 > CHART_PAD_MAX_X
                or by0 < CHART_PAD_MIN
                or by1 > CHART_PAD_MAX_Y
            ):
                continue
            if not any(
                not (bx1 < ax0 or bx0 > ax1 or by1 < ay0 or by0 > ay1)
                for ax0, ay0, ax1, ay1 in placed
            ):
                placed.append((bx0, by0, bx1, by1))
                chosen = (dx_pt, dy_pt, ha, va)
                break
        if chosen is not None:
            dx_pt, dy_pt, ha, va = chosen
            ax.annotate(
                text,
                (px, py),
                xytext=(dx_pt, dy_pt),
                textcoords="offset points",
                color=color,
                fontsize=fontsize,
                ha=ha,
                va=va,
                clip_on=True,
                path_effects=EDGE_THIN,
                zorder=6,
            )


def _plot_livelihood_authority_magic(ax: Axes, roster: list[Placed]) -> None:
    _style_chart_ax(
        ax,
        "Livelihood x Authority x Magic",
        "Size = density   /   Tags = practised magic",
    )
    if not roster:
        return
    livelihoods = sorted({p.people.livelihood.dominant for p in roster})
    liv_y = {name: i for i, name in enumerate(livelihoods)}
    gov_order = ["council", "chiefs", "lords", "officers"]
    gov_x = {g: i for i, g in enumerate(gov_order)}

    by_cell: dict[tuple[int, int], list[Placed]] = {}
    for placed in roster:
        cell = (
            gov_x.get(placed.people.authority.form.value, 1),
            liv_y[placed.people.livelihood.dominant],
        )
        by_cell.setdefault(cell, []).append(placed)

    label_items: list[tuple[float, float, str, str]] = []
    for (cx, cy), members in sorted(by_cell.items()):
        ordered = sorted(
            members,
            key=lambda pl: (
                not bool(pl.people.active_crafts),
                -pl.people.livelihood.density_km2,
                pl.name,
            ),
        )
        for pos, placed in enumerate(ordered):
            p = placed.people
            jx, jy = _cell_jitter(pos, len(ordered))
            gx, gy = cx + jx, cy + jy
            crafts = [c.value[:3] for c in p.active_crafts]
            has_magic = bool(crafts)
            col = GOLD if p.magic.pervasive else ("#67e3ed" if has_magic else "#7b91a0")
            size = 52.0 + 20.0 * math.log1p(p.livelihood.density_km2)
            ax.scatter(
                gx,
                gy,
                s=size,
                color=col,
                edgecolors=PRESENCE_COLOURS[placed.role],
                linewidths=1.4,
                zorder=4,
            )
            tag = f"{placed.name[:10]}" + (f" [{','.join(crafts[:2])}]" if crafts else "")
            label_items.append((gx, gy, tag, WHITE if has_magic else MUTED))

    for x_sep in range(len(gov_order) - 1):
        ax.axvline(x_sep + 0.5, color=GRID_INK, lw=0.7, ls=":", alpha=0.65, zorder=1)
    for y_sep in range(len(livelihoods) - 1):
        ax.axhline(y_sep + 0.5, color=GRID_INK, lw=0.7, ls=":", alpha=0.65, zorder=1)

    xlim = (-0.52, len(gov_order) - 0.42)
    ylim = (-0.55, max(0.55, len(livelihoods) - 0.45))
    ax.set_xticks(range(len(gov_order)))
    ax.set_xticklabels([g.title() for g in gov_order], color=WHITE, fontsize=9)
    ax.set_yticks(range(len(livelihoods)))
    ax.set_yticklabels([lv.title() for lv in livelihoods], color=WHITE, fontsize=9)
    ax.set_xlim(*xlim)
    ax.set_ylim(*ylim)
    _place_chart_annotations(ax, label_items, xlim, ylim, fontsize=7.0)
    handles = [
        Patch(facecolor=GOLD, label="Pervasive city craft"),
        Patch(facecolor="#67e3ed", label="Practised magic"),
        Patch(facecolor="#7b91a0", label="Mundane"),
    ]
    ax.legend(
        handles=handles,
        frameon=True,
        facecolor=CARD_BG,
        edgecolor=GRID_INK,
        labelcolor=WHITE,
        fontsize=7.8,
        loc="lower right",
    )


def _short_faith_label(name: str, worship: str, admission: str) -> str:
    clipped = name if len(name) <= FAITH_NAME_MAX_LEN else f"{name[: FAITH_NAME_MAX_LEN - 1]}."
    return f"{clipped} ({worship[:5]}/{admission[:4]})"


def _plot_faith_presence(ax: Axes, cultures: Cultures, roster: list[Placed]) -> None:
    role_counts = Counter(p.role for p in roster)
    role_text = "  |  ".join(f"{r.value[:4]}:{role_counts[r]}" for r in PresenceRole)
    _style_chart_ax(ax, "Faith Traditions & Presence Roles", role_text)
    if not cultures.faiths:
        ax.text(0.5, 0.5, "No faiths recorded", color=MUTED, ha="center", va="center")
        return
    faith_shares: dict[UUID, float] = Counter()
    for placed in roster:
        for fid, sh in placed.faith_shares:
            faith_shares[fid] = faith_shares.get(fid, 0.0) + sh
    ordered = sorted(cultures.faiths, key=lambda f: (-faith_shares.get(f.id, 0.0), f.name))[:12]
    y_pos = np.arange(len(ordered))
    vals = [faith_shares.get(f.id, 0.0) for f in ordered]
    cols = [POSTURE_COLOURS[f.posture] for f in ordered]
    ax.barh(y_pos, vals, color=cols, edgecolor="#0b1720", linewidth=0.7)
    ax.set_yticks(y_pos)
    ax.set_yticklabels(
        [_short_faith_label(f.name, f.worship.value, f.admission.value) for f in ordered],
        color=WHITE,
        fontsize=8.0,
    )
    ax.invert_yaxis()
    ax.set_xlabel("Weighted roster share across peoples", color=MUTED, fontsize=9)
    handles = [
        Patch(facecolor=col, label=posture.value) for posture, col in POSTURE_COLOURS.items()
    ]
    ax.legend(handles=handles, frameon=False, labelcolor=WHITE, fontsize=8, loc="lower right")


def _plot_cultures_origin_map(
    ax: Axes,
    world: World,
    bounds: Bounds,
    spec: _PanelSpec,
) -> None:
    cultures = world.read(Cultures)
    sphere = dominant_culture_raster(world)
    img, ext = terrain_backdrop(world, bounds, grow=2, tint_raster=sphere, tint_alpha=0.52)
    ax.imshow(
        img,
        origin="lower",
        extent=(ext[0], ext[2], ext[1], ext[3]),
        interpolation="nearest",
    )
    _style_map_ax(ax, bounds, spec.title, spec.note)

    origin_pts: dict[UUID, tuple[float, float]] = {}
    for subj in cultures.origins.resolved:
        pt = subj.geometry.representative_point()
        origin_pts[subj.id] = (float(pt.x), float(pt.y))

    for tie in cultures.ties:
        a = origin_pts.get(tie.first)
        b = origin_pts.get(tie.second)
        if a is None or b is None:
            continue
        if world.wraps and abs(a[0] - b[0]) > world.scale.width * 0.5:
            continue
        ax.plot(
            [a[0], b[0]],
            [a[1], b[1]],
            color=WHITE,
            lw=0.65 + 0.9 * tie.strength,
            alpha=0.32,
            zorder=3,
        )

    labels: list[tuple[float, float, str, str, float]] = []
    for subj in cultures.origins.resolved:
        placed = subj.domain
        px, py = origin_pts[subj.id]
        col = PRESENCE_COLOURS[placed.role]
        is_branch = placed.people.birth.split_cause.startswith("regional_")
        is_inherited = bool(spec.inherited_ids) and subj.id in spec.inherited_ids
        ax.scatter(
            px,
            py,
            s=85 if placed.major else 48,
            color=col,
            marker="D" if is_branch else "o",
            edgecolors=GOLD if is_inherited else "#0b1720",
            linewidths=1.8 if is_inherited else 1.0,
            zorder=5,
        )
        labels.append((px, py, placed.name, WHITE if placed.major else CYAN, 7.8))

    anchors = dict(origin_pts)
    if settlements := world.find(Settlements):
        for subj in settlements.places.resolved:
            anchors[subj.id] = (float(subj.centre.x), float(subj.centre.y))
    for faith in cultures.faiths:
        seat = anchors.get(faith.seat)
        if seat is None:
            continue
        ax.scatter(
            seat[0],
            seat[1],
            s=42,
            marker="^",
            color=GOLD,
            edgecolors="#0b1720",
            linewidths=0.8,
            zorder=6,
        )
    _place_labels(ax, labels, bounds, max_labels=18)


def _unified_culture_colours(
    levels: list[tuple[str, World]],
) -> tuple[dict[UUID, str], dict[UUID, str]]:
    """Build a consistent culture-ID -> colour and culture-ID -> name map across all scale levels."""
    colours: dict[UUID, str] = {}
    names: dict[UUID, str] = {}
    for _, w in levels:
        for placed in _ordered_roster(w.read(Cultures)):
            if placed.id not in colours:
                colours[placed.id] = SPHERE_PALETTE[len(colours) % len(SPHERE_PALETTE)]
                names[placed.id] = placed.name
    return colours, names


def _remap_sphere_colours(
    sphere: tuple[np.ndarray, tuple[str, ...], dict[str, str]] | None,
    cultures: Cultures,
    colour_by_id: dict[UUID, str],
) -> tuple[np.ndarray, tuple[str, ...], dict[str, str]] | None:
    if sphere is None:
        return None
    field, categories, base_colours = sphere
    by_name = {
        p.name: colour_by_id[p.id] for p in _ordered_roster(cultures) if p.id in colour_by_id
    }
    remapped = {cat: by_name.get(cat, col) for cat, col in base_colours.items()}
    return field, categories, remapped


def _draw_pie_disc(
    ax: Axes,
    centre: tuple[float, float],
    radius: float,
    shares: tuple[tuple[UUID, float], ...],
    colour_map: dict[UUID, str],
) -> None:
    cx, cy = centre
    total = sum(v for _, v in shares) or 1.0
    angle = 0.0
    for uid, val in shares:
        frac = val / total
        if frac <= MIN_PIE_FRACTION:
            continue
        theta = np.linspace(angle, angle + 2.0 * math.pi * frac, max(8, int(36 * frac)))
        xs = np.concatenate(([cx], cx + radius * np.cos(theta), [cx]))
        ys = np.concatenate(([cy], cy + radius * np.sin(theta), [cy]))
        ax.fill(
            xs,
            ys,
            color=colour_map.get(uid, "#b0b8c0"),
            edgecolor="#0b1720",
            linewidth=0.55,
            zorder=7.2,
        )
        angle += 2.0 * math.pi * frac


def _draw_settlement_culture_pies(
    ax: Axes,
    world: World,
    bounds: Bounds,
    colour_by_id: dict[UUID, str],
    inherited_ids: frozenset[UUID],
) -> list[tuple[float, float, str, str, float]]:
    """Draw settlement cultural-mix pies inside bounds and return candidate labels."""
    settlements = world.find(Settlements)
    if settlements is None:
        return []
    realms = world.find(Realms)
    frame_box = geo.box(*bounds)
    west, south, east, north = bounds
    base_r = min(east - west, north - south) * 0.028
    visible = sorted(
        (s for s in settlements.places.resolved if s.centre.intersects(frame_box)),
        key=lambda s: -s.domain.population,
    )
    placed_pies: list[tuple[float, float, float]] = []
    labels: list[tuple[float, float, str, str, float]] = []
    for subj in visible:
        st = subj.domain
        shares = (
            realms.local_cultures_of(st.id) if realms is not None else ()
        ) or st.culture_shares
        if not shares:
            continue
        cx, cy = float(subj.centre.x), float(subj.centre.y)
        r_scale = min(1.55, max(0.65, math.log1p(st.population) / 9.2))
        rad = base_r * r_scale
        if any(math.hypot(cx - px, cy - py) < (rad + pr) * 0.95 for px, py, pr in placed_pies):
            continue
        placed_pies.append((cx, cy, rad))
        _draw_pie_disc(ax, (cx, cy), rad, shares, colour_by_id)
        if inherited_ids and subj.id in inherited_ids:
            ring_theta = np.linspace(0.0, 2.0 * math.pi, 36)
            ax.plot(
                cx + rad * 1.12 * np.cos(ring_theta),
                cy + rad * 1.12 * np.sin(ring_theta),
                color=GOLD,
                lw=1.1,
                zorder=7.6,
            )
        labels.append((cx, cy + rad * 0.8, st.name, WHITE, 7.2))
    return labels


def _collect_frame_cultures(world: World, frame_box: BaseGeometry) -> set[UUID]:
    """Collect culture IDs prominently present in settlements inside frame_box."""
    settlements = world.find(Settlements)
    if settlements is None:
        return set()
    realms = world.find(Realms)
    active: set[UUID] = set()
    for subj in settlements.places.resolved:
        if not subj.centre.intersects(frame_box):
            continue
        shares = (
            realms.local_cultures_of(subj.id) if realms is not None else ()
        ) or subj.domain.culture_shares
        active.update(cid for cid, sh in shares if sh >= ACTIVE_CULTURE_MIN_SHARE)
    return active


def _draw_scale_origins(
    ax: Axes,
    cultures: Cultures,
    frame_box: BaseGeometry,
    colour_by_id: dict[UUID, str],
) -> tuple[set[UUID], list[tuple[float, float, str, str, float]]]:
    active: set[UUID] = set()
    labels: list[tuple[float, float, str, str, float]] = []
    for subj in cultures.origins.resolved:
        pt = subj.geometry.representative_point()
        if not pt.intersects(frame_box):
            continue
        placed = subj.domain
        active.add(placed.id)
        px, py = float(pt.x), float(pt.y)
        is_branch = placed.people.birth.split_cause.startswith("regional_")
        col = colour_by_id.get(placed.id, PRESENCE_COLOURS[placed.role])
        ax.scatter(
            px,
            py,
            s=115 if is_branch else 80,
            color=col,
            marker="D" if is_branch else "o",
            edgecolors=CYAN if is_branch else GOLD,
            linewidths=1.8,
            zorder=8.2,
        )
        labels.append((px, py, placed.name, CYAN if is_branch else GOLD, 8.0))
    return active, labels


def _plot_cultures_scale_panel(
    ax: Axes,
    world: World,
    bounds: Bounds,
    spec: _PanelSpec,
    colour_by_id: dict[UUID, str],
) -> set[UUID]:
    """Render sphere tint, realm borders, settlement culture pies & regional folk diamonds."""
    cultures = world.read(Cultures)
    sphere = _remap_sphere_colours(dominant_culture_raster(world), cultures, colour_by_id)
    img, ext = terrain_backdrop(world, bounds, grow=2, tint_raster=sphere, tint_alpha=0.55)
    ax.imshow(
        img,
        origin="lower",
        extent=(ext[0], ext[2], ext[1], ext[3]),
        interpolation="nearest",
    )
    _style_map_ax(ax, bounds, spec.title, spec.note)

    frame_box = geo.box(*bounds)
    active_ids = _collect_frame_cultures(world, frame_box)
    if realms := world.find(Realms):
        border_style = _PolyStyle(facecolor="none", edgecolor=WHITE, alpha=0.0, lw=0.85, zorder=4.0)
        for subj in realms.polities.resolved:
            if subj.geometry.intersects(frame_box):
                draw_polygon_with_holes(ax, subj.geometry, world, border_style)
                if subj.domain.primary_culture is not None:
                    active_ids.add(subj.domain.primary_culture)

    sett_labels = _draw_settlement_culture_pies(ax, world, bounds, colour_by_id, spec.inherited_ids)
    origin_ids, origin_labels = _draw_scale_origins(ax, cultures, frame_box, colour_by_id)
    active_ids.update(origin_ids)
    _place_labels(ax, [*origin_labels, *sett_labels], bounds, max_labels=14)
    return active_ids


def render_cultures_domain(path: Path, world: World) -> Path:
    """Render `cultures_domain.png`: 28-dim PCA, livelihood x authority x magic, faiths & origins."""
    cultures = world.read(Cultures)
    roster = _ordered_roster(cultures)
    fig = sheet(
        "M1 Cultures - Domain Space, Faiths & Origins",
        f"{len(roster)} peoples   /   {len(cultures.faiths)} faiths   /   {len(cultures.ties)} ties   /   {len(cultures.gone)} extinct",
        world.seed,
        height=13.8,
        width=19.8,
    )
    gs = fig.add_gridspec(
        2, 2, left=0.145, right=0.968, top=0.88, bottom=0.06, wspace=0.26, hspace=0.28
    )
    _plot_cultures_pca(fig.add_subplot(gs[0, 0]), roster)
    _plot_livelihood_authority_magic(fig.add_subplot(gs[0, 1]), roster)
    _plot_faith_presence(fig.add_subplot(gs[1, 0]), cultures, roster)
    _plot_cultures_origin_map(
        fig.add_subplot(gs[1, 1]),
        world,
        world.scale.bounds,
        _PanelSpec(
            title="Origins, Contact Ties & Faith Seats",
            note="Triangles = holy seats   /   Sphere tint = dominant culture",
        ),
    )
    save(fig, path)
    return path


def _render_cultures_scales_table(ax_tbl: Axes, rows_summary: list[list[str]]) -> None:
    ax_tbl.set_facecolor(CARD_BG)
    ax_tbl.axis("off")
    ax_tbl.set_title(
        "Cross-Scale Roster, Folk Branches & Faith Sects",
        color=WHITE,
        fontsize=12,
        fontweight="bold",
        loc="left",
        pad=8,
    )
    headers = [
        "Level",
        "Roster",
        "World Kept",
        "Folk Branches",
        "Faiths",
        "Local Sects",
        "Origins in Frame",
    ]
    table = ax_tbl.table(
        cellText=rows_summary,
        colLabels=headers,
        loc="center",
        cellLoc="center",
    )
    table.auto_set_font_size(value=False)
    table.set_fontsize(9.5)
    table.scale(1.0, 1.7)
    for (r, _c), cell in table.get_celld().items():
        cell.set_edgecolor(GRID_INK)
        if r == 0:
            cell.set_facecolor("#1e3647")
            cell.set_text_props(color=AMBER, fontweight="bold")
        else:
            cell.set_facecolor(CARD_BG if r % 2 else "#172a38")
            cell.set_text_props(color=WHITE)


def render_cultures_scales(path: Path, levels: list[tuple[str, World]]) -> Path:
    """Render `cultures_scales.png`: cross-scale culture/folk/sect map & comparison table."""
    finest_bounds = levels[-1][1].scale.bounds
    world_ids = frozenset(p.id for p in _ordered_roster(levels[0][1].read(Cultures)))
    world_sett_ids = (
        frozenset(s.id for s in levels[0][1].read(Settlements).places.resolved)
        if levels[0][1].find(Settlements) is not None
        else frozenset()
    )
    colour_by_id, name_by_id = _unified_culture_colours(levels)
    n_cols = len(levels)
    fig = sheet(
        "M1 Cultures Across Scales - World, Region & Finer Comparison",
        "Sphere tint + settlement cultural-mix pies + regional folk branch diamonds   /   Gold ring = world hub",
        levels[0][1].seed,
        height=12.0,
        width=max(16.4, 5.2 * n_cols),
    )
    gs = fig.add_gridspec(
        2,
        n_cols,
        left=0.035,
        right=0.97,
        top=0.87,
        bottom=0.09,
        height_ratios=(1.6, 1.0),
        wspace=0.10,
        hspace=0.24,
    )
    rows_summary: list[list[str]] = []
    frame_box = geo.box(*finest_bounds)
    active_ids: set[UUID] = set()
    for col, (label, w) in enumerate(levels):
        cultures = w.read(Cultures)
        roster = _ordered_roster(cultures)
        branches = [p for p in roster if p.people.birth.split_cause.startswith("regional_")]
        sects = [f for f in cultures.faiths if f.schism_cause == "regional_folk_tradition"]
        in_frame = [s for s in cultures.origins.resolved if s.geometry.intersects(frame_box)]
        kept = sum(1 for p in roster if p.id in world_ids)
        active_ids.update(
            _plot_cultures_scale_panel(
                fig.add_subplot(gs[0, col]),
                w,
                finest_bounds,
                _PanelSpec(
                    title=label,
                    note=f"{w.terrain.grid.step / METRES_PER_KM:.2f} km/cell   /   {len(branches)} folk",
                    inherited_ids=world_sett_ids if col > 0 else frozenset(),
                ),
                colour_by_id,
            )
        )
        rows_summary.append(
            [
                label,
                str(len(roster)),
                f"{kept}/{len(world_ids)}",
                str(len(branches)),
                str(len(cultures.faiths)),
                str(len(sects)),
                str(len(in_frame)),
            ]
        )

    _render_cultures_scales_table(fig.add_subplot(gs[1, : max(1, n_cols - 1)]), rows_summary)
    ax_bar = fig.add_subplot(gs[1, -1])
    _style_chart_ax(ax_bar, "Roster & Branches by Scale")
    x = np.arange(len(levels))
    world_counts = [
        sum(1 for p in _ordered_roster(w.read(Cultures)) if p.id in world_ids) for _, w in levels
    ]
    branch_counts = [
        sum(
            1
            for p in _ordered_roster(w.read(Cultures))
            if p.people.birth.split_cause.startswith("regional_")
        )
        for _, w in levels
    ]
    ax_bar.bar(x, world_counts, color="#54c9e8", label="Inherited world")
    ax_bar.bar(x, branch_counts, bottom=world_counts, color="#ff9a45", label="Regional folk")
    ax_bar.set_xticks(x)
    ax_bar.set_xticklabels(
        [lbl.split("(")[0].strip() for lbl, _ in levels], color=WHITE, fontsize=8.2
    )
    ax_bar.legend(frameon=False, labelcolor=WHITE, fontsize=8)

    if active_ids:
        legend_ids = sorted(active_ids, key=lambda uid: name_by_id.get(uid, ""))[:10]
        handles = [
            Patch(facecolor=colour_by_id[uid], edgecolor="#0b1720", label=name_by_id[uid])
            for uid in legend_ids
            if uid in colour_by_id
        ]
        fig.legend(
            handles=handles,
            loc="lower center",
            bbox_to_anchor=(0.5, 0.015),
            ncol=min(5, max(1, len(handles))),
            frameon=False,
            labelcolor=WHITE,
            fontsize=8.2,
        )
    save(fig, path)
    return path


# ---------------------------------------------------------------------------
# M2: Settlements sheets
# ---------------------------------------------------------------------------


def _draw_local_geography(ax: Axes, world: World, frame_box: BaseGeometry) -> None:
    """Draw rivers, realm borders and major overland roads underneath local settlement maps."""
    water = world.find(Water)
    if water is not None:
        fine_step_m = 600.0
        min_len = 6_000.0 if world.terrain.grid.step < fine_step_m else 0.0
        riv_style = _LineStyle("#4db8e8", 0.80, "-", 0.56, 2.2)
        for riv in water.rivers.resolved:
            if riv.geometry.intersects(frame_box) and float(riv.geometry.length) >= min_len:
                draw_lines(ax, riv.geometry, world, riv_style)
    realms = world.find(Realms)
    if realms is not None:
        border_style = _PolyStyle("none", "#d6e6ef", alpha=0.0, lw=0.85, zorder=2.4)
        for pol in realms.polities.resolved:
            if pol.geometry.intersects(frame_box):
                draw_polygon_with_holes(ax, pol.geometry, world, border_style)
    ways = world.find(Ways)
    if ways is not None:
        major_roads = (WayKind.IMPERIAL_HIGHWAY, WayKind.TRADE_ROAD)
        for way_subj in ways.routes.resolved:
            kind = way_subj.domain.kind
            if kind in major_roads and way_subj.geometry.intersects(frame_box):
                col, ls, base_w = WAY_STYLES[kind]
                style = _LineStyle(col, base_w * 0.78, ls, 0.78, 2.6)
                draw_lines(ax, way_subj.geometry, world, style)


def _draw_settlement_context(
    ax: Axes,
    world: World,
    frame_box: BaseGeometry,
    *,
    local_detail: bool,
) -> None:
    """Draw rivers, realm borders and overland roads underneath settlements so siting reads visually."""
    if local_detail:
        _draw_local_geography(ax, world, frame_box)
        return
    settlements = world.read(Settlements)
    by_id = {s.id: s for s in settlements.places.resolved}
    for link in settlements.corridors:
        a = by_id.get(link.first)
        b = by_id.get(link.second)
        if a is None or b is None:
            continue
        if world.wraps and abs(a.centre.x - b.centre.x) > world.scale.width * 0.5:
            continue
        ax.plot(
            [a.centre.x, b.centre.x],
            [a.centre.y, b.centre.y],
            color="#a9c5d1",
            lw=0.55,
            alpha=0.28,
            zorder=2.5,
        )


def _clark_evans_r(points: list[tuple[float, float]], area_m2: float) -> float:
    """Nearest-neighbor clustering ratio (<1.0 = clustered, ~1.0 = random, >1.3 = uniform grid)."""
    if len(points) < MIN_RING_POINTS or area_m2 <= 0.0:
        return 1.0
    arr = np.asarray(points, dtype=np.float64)
    dists = np.hypot(arr[:, None, 0] - arr[None, :, 0], arr[:, None, 1] - arr[None, :, 1])
    np.fill_diagonal(dists, np.inf)
    mean_nn = float(dists.min(axis=1).mean())
    csr_nn = 0.5 / math.sqrt(len(points) / area_m2)
    return mean_nn / max(1e-6, csr_nn)


def _draw_settlements_panel(
    ax: Axes,
    world: World,
    bounds: Bounds,
    spec: _PanelSpec,
) -> None:
    settlements = world.read(Settlements)
    img, ext = terrain_backdrop(world, bounds, grow=2)
    ax.imshow(
        img,
        origin="lower",
        extent=(ext[0], ext[2], ext[1], ext[3]),
        interpolation="nearest",
    )
    _style_map_ax(ax, bounds, spec.title, spec.note)

    frame_box = geo.box(*bounds)
    _draw_settlement_context(ax, world, frame_box, local_detail=spec.show_role_tag)

    visible = [s for s in settlements.places.resolved if s.centre.intersects(frame_box)]
    visible.sort(key=lambda s: -s.domain.population)
    labels: list[tuple[float, float, str, str, float]] = []
    for subj in visible:
        st = subj.domain
        px, py = float(subj.centre.x), float(subj.centre.y)
        col = ROLE_COLOURS.get(st.role, WHITE)
        is_inherited = bool(spec.inherited_ids) and subj.id in spec.inherited_ids
        if spec.show_role_tag and st.tier is SettlementTier.OUTPOST:
            marker = LOCAL_ROLE_MARKERS.get(st.role, "o")
            size = 16.0 + 78.0 * min(1.0, (math.log1p(st.population) / 8.2) ** 2.4)
        else:
            marker = TIER_MARKERS.get(st.tier, "o")
            size = 24.0 + 26.0 * (math.log1p(st.population) / 4.0) ** 1.45
            if st.tier is SettlementTier.METROPOLIS:
                size *= 1.55
        if is_inherited:
            ax.scatter(
                px,
                py,
                s=size * 1.9,
                facecolors="none",
                edgecolors=GOLD,
                linewidths=1.8,
                zorder=5.5,
            )
        ax.scatter(
            px,
            py,
            s=size,
            color=col,
            marker=marker,
            edgecolors="#0b1720",
            linewidths=0.9,
            zorder=6.0,
        )
        pop_tag = (
            f"{st.population / POP_THOUSAND:.1f}k"
            if st.population >= POP_THOUSAND
            else str(st.population)
        )
        role_suffix = (
            f" {ROLE_SHORT_TAGS.get(st.role, st.role.value)}"
            if spec.show_role_tag and not is_inherited
            else ""
        )
        labels.append(
            (
                px,
                py,
                f"{st.name} ({pop_tag}{role_suffix})",
                GOLD if is_inherited else WHITE,
                8.3 if st.tier in (SettlementTier.METROPOLIS, SettlementTier.CITY) else 6.8,
            )
        )
    _place_labels(ax, labels, bounds, max_labels=spec.max_labels)


def render_settlements_world(path: Path, world: World) -> Path:
    """Render `settlements_world.png`: terrain + Zipf settlements map + Zipf/role/tier diagnostics."""
    settlements = world.read(Settlements)
    resolved = tuple(settlements.places.resolved)
    pops = sorted((s.domain.population for s in resolved), reverse=True)
    total_pop = sum(pops)
    urban_count = sum(1 for s in resolved if s.domain.urban_capable)

    fig = sheet(
        "M2 Settlements - World Distribution, Roles & Zipf Hierarchy",
        f"{len(resolved)} settlements   /   {urban_count} urban-capable (>= {URBAN_POPULATION_GATE:,})   /   total urban pop {total_pop:,}",
        world.seed,
        height=14.4,
        width=19.2,
    )
    gs = fig.add_gridspec(
        2,
        3,
        left=0.045,
        right=0.965,
        top=0.89,
        bottom=0.06,
        height_ratios=(1.65, 1.0),
        wspace=0.22,
        hspace=0.24,
    )

    ax_map = fig.add_subplot(gs[0, :])
    _draw_settlements_panel(
        ax_map,
        world,
        world.scale.bounds,
        _PanelSpec(
            title="World Settlements by Role & Tier",
            note="Star=Metropolis  Diamond=City  Circle=Town  Triangle=Outpost",
            max_labels=26,
        ),
    )
    world_roles = [spec.key for spec in ROLES if spec.world_eligible]
    role_handles = [
        Line2D(
            [0],
            [0],
            marker="o",
            color="none",
            markerfacecolor=ROLE_COLOURS[role],
            markeredgecolor="#0b1720",
            markersize=7,
            label=role.value,
        )
        for role in world_roles
    ]
    ax_map.legend(
        handles=role_handles,
        loc="lower center",
        bbox_to_anchor=(0.5, -0.02),
        ncol=9,
        frameon=True,
        facecolor=BG,
        edgecolor=GRID_INK,
        labelcolor=WHITE,
        fontsize=8.0,
    )

    ax_zipf = fig.add_subplot(gs[1, 0])
    slope = 0.0
    if len(pops) >= MIN_ZIPF_COUNT:
        ranks = np.arange(1, len(pops) + 1, dtype=np.float64)
        slope = float(-np.polyfit(np.log10(ranks), np.log10(np.maximum(pops, 1)), 1)[0])
        ax_zipf.loglog(ranks, pops, "o", color=CYAN, ms=4.5, alpha=0.85)
        fit = pops[0] * (ranks ** (-slope))
        ax_zipf.loglog(ranks, fit, "--", color=AMBER, lw=1.4, label=f"Zipf slope alpha={slope:.2f}")
        ax_zipf.axhline(
            URBAN_POPULATION_GATE,
            color="#eb5e65",
            ls=":",
            lw=1.1,
            label=f"Urban gate ({URBAN_POPULATION_GATE:,})",
        )
        ax_zipf.legend(frameon=False, labelcolor=WHITE, fontsize=8.2)
    _style_chart_ax(ax_zipf, "Rank-Size (Zipf) Distribution", f"alpha = {slope:.2f}")
    ax_zipf.set_xlabel("Rank (log)", color=MUTED, fontsize=9)
    ax_zipf.set_ylabel("Population (log)", color=MUTED, fontsize=9)

    ax_role = fig.add_subplot(gs[1, 1])
    role_counts = Counter(s.domain.role for s in resolved)
    ordered_roles = sorted(world_roles, key=lambda r: (-role_counts[r], r.value))
    y_r = np.arange(len(ordered_roles))
    ax_role.barh(
        y_r,
        [role_counts[r] for r in ordered_roles],
        color=[ROLE_COLOURS[r] for r in ordered_roles],
        edgecolor="#0b1720",
    )
    ax_role.set_yticks(y_r)
    ax_role.set_yticklabels([r.value for r in ordered_roles], color=WHITE, fontsize=8.5)
    ax_role.invert_yaxis()
    _style_chart_ax(
        ax_role,
        "Settlement Roles",
        f"{sum(1 for r in world_roles if role_counts[r] > 0)}/{len(world_roles)} active",
    )
    ax_role.set_xlabel("Count", color=MUTED, fontsize=9)

    ax_tier = fig.add_subplot(gs[1, 2])
    tier_order = [
        SettlementTier.METROPOLIS,
        SettlementTier.CITY,
        SettlementTier.TOWN,
        SettlementTier.OUTPOST,
    ]
    tier_counts = Counter(s.domain.tier for s in resolved)
    tier_pops = {
        t: sum(s.domain.population for s in resolved if s.domain.tier is t) for t in tier_order
    }
    x_t = np.arange(len(tier_order))
    bars = ax_tier.bar(
        x_t,
        [tier_counts[t] for t in tier_order],
        color=["#ffd45a", "#54c9e8", "#7be082", "#c98b63"],
        edgecolor="#0b1720",
    )
    for bar, tier in zip(bars, tier_order, strict=True):
        ax_tier.text(
            bar.get_x() + bar.get_width() * 0.5,
            bar.get_height() + 0.4,
            f"{tier_counts[tier]}\n({tier_pops[tier] / POP_THOUSAND:.0f}k)",
            color=WHITE,
            fontsize=8.0,
            ha="center",
            va="bottom",
        )
    ax_tier.set_xticks(x_t)
    ax_tier.set_xticklabels([t.value.title() for t in tier_order], color=WHITE, fontsize=8.5)
    max_tier_n = max((tier_counts[t] for t in tier_order), default=1)
    ax_tier.set_ylim(0.0, max_tier_n * 1.24)
    _style_chart_ax(ax_tier, "Tier Distribution", "Count & total pop")
    ax_tier.set_ylabel("Settlements", color=MUTED, fontsize=9)

    save(fig, path)
    return path


def render_settlements_scales(path: Path, levels: list[tuple[str, World]]) -> Path:
    """Render `settlements_scales.png`: 1x / 5x / 25x Nested / 25x Direct on identical ground."""
    finest_bounds = levels[-1][1].scale.bounds
    frame_box = geo.box(*finest_bounds)
    area_10k_km2 = max(1e-6, frame_box.area / (METRES_PER_KM**2 * 10_000.0))

    world_setts = levels[0][1].read(Settlements)
    world_all_ids = frozenset(s.id for s in world_setts.places.resolved)
    world_in_crop = frozenset(
        s.id for s in world_setts.places.resolved if s.centre.intersects(frame_box)
    )

    n = len(levels)
    rows, cols = (TWO_ROWS, TWO_ROWS) if n == FOUR_PANEL_COUNT else (1, n)
    fig = sheet(
        "M2 Settlements Across Scales - Dynamic Local Niches & Development",
        "Exact same ground at every scale   /   Gold ring = inherited parent hub   /   Color = primary role",
        levels[0][1].seed,
        height=14.0 if rows == TWO_ROWS else 9.0,
        width=19.2,
    )
    gs = fig.add_gridspec(
        rows,
        cols,
        left=0.035,
        right=0.965,
        top=0.88,
        bottom=0.115,
        wspace=0.08,
        hspace=0.18,
    )
    prior_ids: frozenset[UUID] = world_all_ids
    seen_roles: set[SettlementRole] = set()
    for idx, (label, w) in enumerate(levels):
        ax = fig.add_subplot(gs[idx // cols, idx % cols])
        st_prod = w.read(Settlements)
        in_frame = [s for s in st_prod.places.resolved if s.centre.intersects(frame_box)]
        seen_roles.update(s.domain.role for s in in_frame)
        kept_world = sum(1 for s in in_frame if s.id in world_in_crop)
        inherited = sum(1 for s in in_frame if s.id in prior_ids) if idx > 0 else len(in_frame)
        fresh = len(in_frame) - inherited
        dens = len(in_frame) / area_10k_km2
        if idx == 0:
            note = f"{len(in_frame)} hubs   /   {dens:.1f} per 10k km²"
            ring_ids: frozenset[UUID] = frozenset()
        else:
            pres_txt = f"world {kept_world}/{len(world_in_crop)}" if world_in_crop else "world 0/0"
            note = f"{len(in_frame)} ({inherited} inh, {fresh} new)  /  {pres_txt}  /  {dens:.1f}/10k km²"
            ring_ids = prior_ids if idx != DIRECT_PANEL_IDX else world_all_ids
        _draw_settlements_panel(
            ax,
            w,
            finest_bounds,
            _PanelSpec(
                title=f"{label}  ({w.terrain.grid.step / METRES_PER_KM:.2f} km/cell)",
                note=note,
                inherited_ids=ring_ids,
                max_labels=20 if idx >= TWO_ROWS else 16,
                show_role_tag=idx > 0,
            ),
        )
        if idx == 1:
            prior_ids = frozenset(s.id for s in st_prod.places.resolved)

    ordered_seen = [role for role in ROLE_COLOURS if role in seen_roles]
    if ordered_seen:
        role_handles = [
            Line2D(
                [0],
                [0],
                marker="o",
                color="none",
                markerfacecolor=ROLE_COLOURS[role],
                markeredgecolor="#0b1720",
                markersize=6.8,
                label=role.value,
            )
            for role in ordered_seen
        ]
        fig.legend(
            handles=role_handles,
            loc="lower center",
            bbox_to_anchor=(0.5, 0.048),
            ncol=min(8, max(1, len(role_handles))),
            frameon=True,
            facecolor=BG,
            edgecolor=GRID_INK,
            labelcolor=WHITE,
            fontsize=8.0,
        )

    if len(levels) == FOUR_PANEL_COUNT:
        nested_in = [
            s
            for s in levels[2][1].read(Settlements).places.resolved
            if s.centre.intersects(frame_box)
        ]
        ce_r = _clark_evans_r(
            [(float(s.centre.x), float(s.centre.y)) for s in nested_in],
            frame_box.area,
        )
        role_summary = Counter(s.domain.role.value for s in nested_in)
        top_roles = ", ".join(f"{k}={v}" for k, v in role_summary.most_common(8))
        fig.text(
            0.5,
            0.016,
            f"25x Nested ({len(nested_in)} sites, Clark-Evans R={ce_r:.2f}):  {top_roles}",
            color=AMBER,
            fontsize=10.2,
            ha="center",
            weight="bold",
        )
    save(fig, path)
    return path


# ---------------------------------------------------------------------------
# M3: Realms & Ways sheets
# ---------------------------------------------------------------------------


def _draw_ways_layer(
    ax: Axes,
    world: World,
    frame_box: BaseGeometry,
    inherited_way_ids: frozenset[UUID],
) -> tuple[int, int]:
    ways = world.read(Ways)
    traffics = [s.domain.traffic for s in ways.routes.resolved]
    t_ref = max(float(np.percentile(traffics, 85)) if traffics else 1.0, 1e-6)
    trunk_n = 0
    feeder_n = 0
    for subj in ways.routes.resolved:
        if not subj.geometry.intersects(frame_box):
            continue
        w_dom = subj.domain
        color, ls, base_w = WAY_STYLES.get(w_dom.kind, (WHITE, "-", 1.1))
        width = base_w * (0.65 + 0.75 * min(1.5, w_dom.traffic / t_ref))
        if inherited_way_ids and subj.id not in inherited_way_ids:
            feeder_n += 1
            style = _LineStyle(color, max(0.75, width * 0.65), "--", 0.75, 4.6)
        else:
            trunk_n += 1
            scale = 1.15 if inherited_way_ids else 1.0
            alpha = 0.95 if inherited_way_ids else 0.88
            zorder = 5.0 if inherited_way_ids else 4.8
            style = _LineStyle(color, width * scale, ls, alpha, zorder)
        draw_lines(ax, subj.geometry, world, style)
    return trunk_n, feeder_n


def _draw_realms_ways_panel(
    ax: Axes,
    world: World,
    bounds: Bounds,
    spec: _RealmsPanelSpec,
) -> dict[str, int]:
    realms = world.read(Realms)
    settlements = world.read(Settlements)
    img, ext = terrain_backdrop(world, bounds, grow=2)
    ax.imshow(
        img,
        origin="lower",
        extent=(ext[0], ext[2], ext[1], ext[3]),
        interpolation="nearest",
    )
    _style_map_ax(ax, bounds, spec.title, spec.note)

    frame_box = geo.box(*bounds)
    holes_total = 0
    realms_visible = 0
    realm_labels: list[tuple[float, float, str, str, float]] = []

    for subj in realms.polities.resolved:
        if not subj.geometry.intersects(frame_box):
            continue
        realms_visible += 1
        col = spec.realm_colours.get(subj.id, REALM_PALETTE[0])
        holes_total += draw_polygon_with_holes(
            ax,
            subj.geometry,
            world,
            _PolyStyle(facecolor=col, edgecolor=col, alpha=0.38, lw=1.35, zorder=3.0),
        )
        clipped = subj.geometry.intersection(frame_box)
        if not clipped.is_empty:
            pt = clipped.representative_point()
            realm_labels.append((float(pt.x), float(pt.y), subj.domain.name, WHITE, 8.2))

    trunk_n, feeder_n = _draw_ways_layer(ax, world, frame_box, spec.inherited_way_ids)
    capitals = {s.domain.capital_id for s in realms.polities.resolved}
    for subj in settlements.places.resolved:
        if not subj.centre.intersects(frame_box):
            continue
        px, py = float(subj.centre.x), float(subj.centre.y)
        is_cap = subj.id in capitals
        is_inh = bool(spec.inherited_sett_ids) and subj.id in spec.inherited_sett_ids
        ax.scatter(
            px,
            py,
            s=85 if is_cap else (36 if is_inh else 18),
            marker="*" if is_cap else "o",
            color=GOLD if is_cap else (WHITE if is_inh else "#c4dce6"),
            edgecolors="#0b1720",
            linewidths=0.9,
            zorder=7.0 if is_cap else 6.2,
        )

    _place_labels(ax, realm_labels, bounds, max_labels=16)
    return {
        "realms": realms_visible,
        "holes": holes_total,
        "trunk_ways": trunk_n,
        "feeder_ways": feeder_n,
    }


def _draw_share_pies(
    ax: Axes,
    world: World,
    bounds: Bounds,
    shares_fn: Callable[[Realm], tuple[tuple[UUID, float], ...]],
    colour_map: dict[UUID, str],
) -> None:
    """Draw small demographic pie charts over realm centers in world-metre coordinates."""
    realms = world.read(Realms)
    west, south, east, north = bounds
    radius = min(east - west, north - south) * 0.036
    top_realms = sorted(realms.polities.resolved, key=lambda s: -s.domain.population)[:10]
    placed: list[tuple[float, float]] = []
    for subj in top_realms:
        shares = shares_fn(subj.domain)
        if not shares:
            continue
        pt = subj.geometry.representative_point()
        cx, cy = float(pt.x), float(pt.y)
        if any(math.hypot(cx - px, cy - py) < radius * 2.2 for px, py in placed):
            continue
        placed.append((cx, cy))
        _draw_pie_disc(ax, (cx, cy), radius, shares, colour_map)


def _plot_trade_wealth_panel(fig: Figure, slot: SubplotSpec, world: World) -> None:
    sub_gs = slot.subgridspec(1, 2, wspace=0.48, width_ratios=(1.12, 1.0))
    realms = world.read(Realms)
    ways = world.read(Ways)

    ax_sc = fig.add_subplot(sub_gs[0, 0])
    _style_chart_ax(ax_sc, "Wealth vs Population", "by PolityForm")
    polities = [subj.domain for subj in realms.polities.resolved]
    xs_k: list[float] = []
    ys_w: list[float] = []
    for r in polities:
        col = POLITY_COLOURS.get(r.form, WHITE)
        xk = max(1, r.population) / float(POP_THOUSAND)
        xs_k.append(xk)
        ys_w.append(r.wealth)
        ax_sc.scatter(
            xk,
            r.wealth,
            s=40.0 + 9.0 * len(r.settlement_ids),
            color=col,
            edgecolors="#0b1720",
            linewidths=0.8,
            zorder=4,
        )
    ax_sc.set_xscale("log")
    if xs_k and ys_w:
        x_lo = max(0.5, min(xs_k) * 0.65)
        x_hi = max(xs_k) * 2.1
        y_max = max(1.0, *ys_w)
        y_lo = min(0.0, *ys_w) - 0.06 * y_max
        y_hi = y_max * 1.16
        ax_sc.set_xlim(x_lo, x_hi)
        ax_sc.set_ylim(y_lo, y_hi)

        by_pop = sorted(polities, key=lambda r: (-r.population, r.name))[:8]
        by_wealth = sorted(polities, key=lambda r: (-r.wealth, r.name))[:6]
        seen_ids: set[UUID] = set()
        top_realms: list[Realm] = []
        for r in (*by_pop, *by_wealth):
            if r.id not in seen_ids:
                seen_ids.add(r.id)
                top_realms.append(r)
            if len(top_realms) >= SCATTER_LABEL_LIMIT:
                break

        log_lim = (math.log10(x_lo), math.log10(x_hi))
        _place_log_scatter_labels(ax_sc, top_realms, log_lim, (y_lo, y_hi))

    ax_sc.set_xlabel("Population (thousands, log)", color=MUTED, fontsize=8.5)
    ax_sc.set_ylabel("Realm wealth", color=MUTED, fontsize=8.5)
    form_handles = [
        Line2D(
            [0],
            [0],
            marker="o",
            color="none",
            markerfacecolor=col,
            markeredgecolor="#0b1720",
            markersize=6,
            label=form.value.replace("-", " "),
        )
        for form, col in POLITY_COLOURS.items()
    ]
    ax_sc.legend(
        handles=form_handles,
        frameon=True,
        facecolor=CARD_BG,
        edgecolor=GRID_INK,
        labelcolor=WHITE,
        fontsize=6.8,
        loc="upper left",
    )

    ax_way = fig.add_subplot(sub_gs[0, 1])
    traffic_by_kind: dict[WayKind, float] = Counter()
    count_by_kind: dict[WayKind, int] = Counter()
    for subj in ways.routes.resolved:
        traffic_by_kind[subj.domain.kind] = (
            traffic_by_kind.get(subj.domain.kind, 0.0) + subj.domain.traffic
        )
        count_by_kind[subj.domain.kind] += 1
    ordered_kinds = sorted(WayKind, key=lambda k: (-traffic_by_kind.get(k, 0.0), k.value))
    y_k = np.arange(len(ordered_kinds))
    ax_way.barh(
        y_k,
        [traffic_by_kind.get(k, 0.0) for k in ordered_kinds],
        color=[WAY_STYLES[k][0] for k in ordered_kinds],
        edgecolor="#0b1720",
    )
    ax_way.set_yticks(y_k)
    ax_way.set_yticklabels(
        [f"{k.value} ({count_by_kind[k]})" for k in ordered_kinds],
        color=WHITE,
        fontsize=7.8,
    )
    ax_way.invert_yaxis()
    _style_chart_ax(
        ax_way,
        "Trade Flows by Corridor",
        f"{len(ways.routes.resolved)} ways",
    )
    ax_way.set_xlabel("Aggregate traffic", color=MUTED, fontsize=8.5)


def _place_log_scatter_labels(
    ax: Axes,
    realms: list[Realm],
    log_xlim: tuple[float, float],
    ylim: tuple[float, float],
) -> None:
    """Place clipped, non-overlapping realm labels inside the log-x wealth scatter plot."""
    lx0, lx1 = log_xlim
    y0, y1 = ylim
    span_x = max(1e-6, lx1 - lx0)
    span_y = max(1e-6, y1 - y0)
    placed: list[tuple[float, float, float, float]] = []
    offsets_right = ((5, 3), (5, -8), (-5, 3), (-5, -8), (0, 8), (0, -10))
    offsets_left = ((-5, 3), (-5, -8), (0, 8), (0, -10), (5, 3))

    for r in realms:
        xk = max(1, r.population) / float(POP_THOUSAND)
        nx = (math.log10(xk) - lx0) / span_x
        ny = (r.wealth - y0) / span_y
        text = (
            r.name
            if len(r.name) <= SCATTER_NAME_MAX_LEN
            else f"{r.name[: SCATTER_NAME_MAX_LEN - 1]}."
        )
        bw = min(0.34, 0.015 * len(text) + 0.03)
        bh = 0.055
        cands = offsets_left if nx > SCATTER_FLIP_X else offsets_right
        for dx_pt, dy_pt in cands:
            ha = "right" if dx_pt < 0 else ("center" if dx_pt == 0 else "left")
            va = "top" if dy_pt < 0 else "bottom"
            bx0 = nx + (0.015 if dx_pt > 0 else (-bw - 0.015 if dx_pt < 0 else -0.5 * bw))
            by0 = ny + (0.012 if dy_pt > 0 else (-bh - 0.012))
            bx1, by1 = bx0 + bw, by0 + bh
            if (
                bx0 < SCATTER_PAD_MIN
                or bx1 > SCATTER_PAD_MAX
                or by0 < SCATTER_PAD_MIN
                or by1 > SCATTER_PAD_MAX
            ):
                continue
            if not any(
                not (bx1 < ax0 or bx0 > ax1 or by1 < ay0 or by0 > ay1)
                for ax0, ay0, ax1, ay1 in placed
            ):
                placed.append((bx0, by0, bx1, by1))
                ax.annotate(
                    text,
                    (xk, r.wealth),
                    xytext=(dx_pt, dy_pt),
                    textcoords="offset points",
                    color=WHITE,
                    fontsize=6.9,
                    ha=ha,
                    va=va,
                    clip_on=True,
                    path_effects=EDGE_THIN,
                    zorder=6,
                )
                break


def render_realms_atlas(path: Path, world: World) -> Path:
    """Render `realms_atlas.png`: 4-panel Realms & Ways, Cultural Mix, Faith Mix, Trade & Wealth."""
    realms = world.read(Realms)
    ways = world.read(Ways)
    cultures = world.read(Cultures)
    bounds = world.scale.bounds
    r_cols = _realm_colours(realms)
    c_cols = _culture_colours(cultures)
    f_cols = _faith_colours(cultures)

    fig = sheet(
        "M3 Civilization Atlas - Realms, Ways, Culture & Faith Mix",
        f"{len(realms.polities.resolved)} realms   /   {len(ways.routes.resolved)} ways   /   "
        f"{len(realms.unclaimed_ids)} unclaimed seats",
        world.seed,
        height=14.6,
        width=20.4,
    )
    gs = fig.add_gridspec(
        2, 2, left=0.038, right=0.968, top=0.89, bottom=0.055, wspace=0.14, hspace=0.22
    )

    ax_rw = fig.add_subplot(gs[0, 0])
    stats = _draw_realms_ways_panel(
        ax_rw,
        world,
        bounds,
        _RealmsPanelSpec(
            title="Realms & Multimodal Ways",
            note="",
            realm_colours=r_cols,
        ),
    )
    ax_rw.text(
        1.0,
        1.015,
        f"{stats['realms']} realms ({stats['holes']} lake holes)   /   {len(ways.routes.resolved)} ways",
        transform=ax_rw.transAxes,
        color=AMBER,
        fontsize=9.2,
        ha="right",
        va="bottom",
    )

    border_outline = _PolyStyle(facecolor="none", edgecolor=WHITE, alpha=0.0, lw=0.75, zorder=4.0)

    ax_cm = fig.add_subplot(gs[0, 1])
    c_sphere = dominant_culture_raster(world)
    img_c, ext_c = terrain_backdrop(world, bounds, grow=2, tint_raster=c_sphere, tint_alpha=0.62)
    ax_cm.imshow(
        img_c,
        origin="lower",
        extent=(ext_c[0], ext_c[2], ext_c[1], ext_c[3]),
        interpolation="nearest",
    )
    _style_map_ax(
        ax_cm,
        bounds,
        "Cultural Mix",
        "Dominant sphere + per-realm demographic pies",
    )
    for subj in realms.polities.resolved:
        draw_polygon_with_holes(ax_cm, subj.geometry, world, border_outline)
    _draw_share_pies(ax_cm, world, bounds, lambda r: r.culture_shares, c_cols)

    ax_fm = fig.add_subplot(gs[1, 0])
    f_sphere = dominant_faith_raster(world)
    img_f, ext_f = terrain_backdrop(world, bounds, grow=2, tint_raster=f_sphere, tint_alpha=0.62)
    ax_fm.imshow(
        img_f,
        origin="lower",
        extent=(ext_f[0], ext_f[2], ext_f[1], ext_f[3]),
        interpolation="nearest",
    )
    _style_map_ax(
        ax_fm,
        bounds,
        "Faith Mix",
        "Dominant faith sphere + per-realm faith pies",
    )
    for subj in realms.polities.resolved:
        draw_polygon_with_holes(ax_fm, subj.geometry, world, border_outline)
    _draw_share_pies(ax_fm, world, bounds, lambda r: r.faith_shares, f_cols)

    _plot_trade_wealth_panel(fig, gs[1, 1], world)
    save(fig, path)
    return path


def render_realms_scales(path: Path, levels: list[tuple[str, World]]) -> Path:
    """Render `realms_scales.png`: 1x / 5x / 25x Nested / 25x Direct on identical ground."""
    finest_bounds = levels[-1][1].scale.bounds
    world_realms = levels[0][1].read(Realms)
    realm_colours = _realm_colours(world_realms)
    for _, w in levels[1:]:
        for subj in w.read(Realms).polities.resolved:
            realm_colours.setdefault(
                subj.id, REALM_PALETTE[len(realm_colours) % len(REALM_PALETTE)]
            )

    world_way_ids = frozenset(s.id for s in levels[0][1].read(Ways).routes.resolved)
    world_sett_ids = frozenset(s.id for s in levels[0][1].read(Settlements).places.resolved)
    parent_way_ids = world_way_ids
    parent_sett_ids = world_sett_ids

    n = len(levels)
    rows, cols = (TWO_ROWS, TWO_ROWS) if n == FOUR_PANEL_COUNT else (1, n)
    fig = sheet(
        "M3 Realms & Ways Across Scales - Borders, Holes & Feeder Networks",
        "Exact same ground at every scale   /   Solid ways = inherited trunk   /   Dashed = local feeders",
        levels[0][1].seed,
        height=13.8 if rows == TWO_ROWS else 8.8,
        width=19.8,
    )
    gs = fig.add_gridspec(
        rows,
        cols,
        left=0.035,
        right=0.965,
        top=0.88,
        bottom=0.075,
        wspace=0.08,
        hspace=0.18,
    )
    for idx, (label, w) in enumerate(levels):
        ax = fig.add_subplot(gs[idx // cols, idx % cols])
        inh_ways = (
            frozenset()
            if idx == 0
            else (world_way_ids if idx == DIRECT_PANEL_IDX else parent_way_ids)
        )
        inh_setts = (
            frozenset()
            if idx == 0
            else (world_sett_ids if idx == DIRECT_PANEL_IDX else parent_sett_ids)
        )
        stats = _draw_realms_ways_panel(
            ax,
            w,
            finest_bounds,
            _RealmsPanelSpec(
                title=f"{label}  ({w.terrain.grid.step / METRES_PER_KM:.2f} km/cell)",
                note="",
                realm_colours=realm_colours,
                inherited_way_ids=inh_ways,
                inherited_sett_ids=inh_setts,
            ),
        )
        note = (
            f"{stats['realms']} realms ({stats['holes']} holes)  /  "
            f"{stats['trunk_ways']} trunk + {stats['feeder_ways']} feeder ways"
        )
        ax.text(
            1.0,
            1.015,
            note,
            transform=ax.transAxes,
            color=AMBER,
            fontsize=9.0,
            ha="right",
            va="bottom",
        )
        if idx == 1:
            parent_way_ids = frozenset(s.id for s in w.read(Ways).routes.resolved)
            parent_sett_ids = frozenset(s.id for s in w.read(Settlements).places.resolved)

    way_handles = [
        Line2D([0], [0], color=col, lw=2.0, ls=ls, label=kind.value)
        for kind, (col, ls, _) in WAY_STYLES.items()
    ]
    fig.legend(
        handles=way_handles,
        loc="lower center",
        bbox_to_anchor=(0.5, 0.015),
        ncol=7,
        frameon=False,
        labelcolor=WHITE,
        fontsize=8.5,
    )
    save(fig, path)
    return path


# ---------------------------------------------------------------------------
# Quantitative cross-scale JSON report
# ---------------------------------------------------------------------------


def _water_leak_fraction(world: World, frame_box: BaseGeometry) -> float:
    """Measure fraction of realm-covered cells that fall on marine or lake water inside frame."""
    realms = world.read(Realms)
    polys = [
        s.geometry.intersection(frame_box)
        for s in realms.polities.resolved
        if s.geometry.intersects(frame_box)
    ]
    polys = [p for p in polys if not p.is_empty]
    if not polys:
        return 0.0
    union_geom = geo.unary_union(polys)
    x, y = world.terrain.grid.points()
    in_frame = geo.intersects_xy(frame_box, x, y)
    in_realm = in_frame & geo.contains_xy(union_geom, x, y)
    total = int(in_realm.sum())
    if total == 0:
        return 0.0
    water_mask = world.marine | world.water.submerged()
    return round(float((in_realm & water_mask).sum()) / float(total), 4)


def write_scales_summary(path: Path, levels: list[tuple[str, World]]) -> Path:
    """Write `civilization_scales.json` with quantitative M1-M3 cross-scale consistency metrics."""
    finest_bounds = levels[-1][1].scale.bounds
    frame_box = geo.box(*finest_bounds)
    window_km2 = frame_box.area / (METRES_PER_KM**2)

    world_cultures = levels[0][1].read(Cultures)
    world_culture_ids = {p.id for p in _ordered_roster(world_cultures)}
    world_sett_in_frame = {
        s.id
        for s in levels[0][1].read(Settlements).places.resolved
        if s.centre.intersects(frame_box)
    }
    world_realms_in_frame = {
        s.id
        for s in levels[0][1].read(Realms).polities.resolved
        if s.geometry.intersects(frame_box)
    }
    world_ways_in_frame = {
        s.id for s in levels[0][1].read(Ways).routes.resolved if s.geometry.intersects(frame_box)
    }

    per_level: dict[str, object] = {}
    for label, w in levels:
        cultures = w.read(Cultures)
        roster = _ordered_roster(cultures)
        setts = w.read(Settlements)
        ways = w.read(Ways)
        realms = w.read(Realms)

        st_in = [s for s in setts.places.resolved if s.centre.intersects(frame_box)]
        st_ids = {s.id for s in st_in}
        way_in = [s for s in ways.routes.resolved if s.geometry.intersects(frame_box)]
        way_ids = {s.id for s in way_in}
        realm_in = [s for s in realms.polities.resolved if s.geometry.intersects(frame_box)]
        realm_ids = {s.id for s in realm_in}
        clipped_area_km2 = sum(
            s.geometry.intersection(frame_box).area / (METRES_PER_KM**2) for s in realm_in
        )
        hole_count = sum(
            len(part.interiors)
            for s in realm_in
            for part in geo.get_parts(s.geometry)
            if isinstance(part, Polygon)
        )
        per_level[label] = {
            "boundsM": [round(v, 1) for v in w.scale.bounds],
            "gridStepKm": round(w.terrain.grid.step / METRES_PER_KM, 3),
            "cultures": {
                "rosterCount": len(roster),
                "worldRosterPreserved": sum(1 for p in roster if p.id in world_culture_ids),
                "worldRosterTotal": len(world_culture_ids),
                "regionalBranches": sum(
                    1 for p in roster if p.people.birth.split_cause.startswith("regional_")
                ),
                "faithCount": len(cultures.faiths),
                "originsInFrame": sum(
                    1 for s in cultures.origins.resolved if s.geometry.intersects(frame_box)
                ),
            },
            "settlements": {
                "countInFrame": len(st_in),
                "worldHubsInFrame": len(world_sett_in_frame),
                "worldHubsPreserved": len(st_ids & world_sett_in_frame),
                "densityPer10kKm2": round(len(st_in) / max(1e-6, window_km2 / 10_000.0), 2),
                "totalPopulationInFrame": sum(s.domain.population for s in st_in),
                "tiers": dict(Counter(s.domain.tier.value for s in st_in)),
            },
            "ways": {
                "countInFrame": len(way_in),
                "worldWaysPreserved": len(way_ids & world_ways_in_frame),
                "byKind": dict(Counter(s.domain.kind.value for s in way_in)),
            },
            "realms": {
                "countInFrame": len(realm_in),
                "worldRealmsInFrame": len(world_realms_in_frame),
                "worldRealmsPreserved": len(realm_ids & world_realms_in_frame),
                "territoryAreaKm2": round(clipped_area_km2, 1),
                "interiorHoleCount": hole_count,
                "waterLeakFraction": _water_leak_fraction(w, frame_box),
            },
        }

    nested_vs_direct: dict[str, object] | None = None
    if len(levels) == FOUR_PANEL_COUNT:
        w_through = levels[2][1]
        w_straight = levels[DIRECT_PANEL_IDX][1]
        st_t = {
            s.id
            for s in w_through.read(Settlements).places.resolved
            if s.centre.intersects(frame_box)
        }
        st_s = {
            s.id
            for s in w_straight.read(Settlements).places.resolved
            if s.centre.intersects(frame_box)
        }
        rl_t = [
            s.geometry.intersection(frame_box)
            for s in w_through.read(Realms).polities.resolved
            if s.geometry.intersects(frame_box)
        ]
        rl_s = [
            s.geometry.intersection(frame_box)
            for s in w_straight.read(Realms).polities.resolved
            if s.geometry.intersects(frame_box)
        ]
        u_t = geo.unary_union(rl_t) if rl_t else Polygon()
        u_s = geo.unary_union(rl_s) if rl_s else Polygon()
        union_area = u_t.union(u_s).area if not (u_t.is_empty and u_s.is_empty) else 0.0
        iou = (u_t.intersection(u_s).area / union_area) if union_area > 0 else 1.0
        nested_vs_direct = {
            "settlementCountNested": len(st_t),
            "settlementCountDirect": len(st_s),
            "sharedSettlementIds": len(st_t & st_s),
            "densityRatioNestedOverDirect": round(len(st_t) / max(1, len(st_s)), 3),
            "realmUnionIoU": round(float(iou), 4),
        }

    report = {
        "seed": levels[0][1].seed,
        "finestWindowBoundsM": [round(v, 1) for v in finest_bounds],
        "finestWindowAreaKm2": round(window_km2, 1),
        "levels": per_level,
        "nestedVsDirect": nested_vs_direct,
    }
    path.write_text(json.dumps(report, indent=2))
    return path


# ---------------------------------------------------------------------------
# Public CLI entrypoints
# ---------------------------------------------------------------------------


def _load_levels(
    checkpoint: Path,
    region: Path | None,
    finer: tuple[Path, Path] | None,
) -> list[tuple[str, World]]:
    world = load_world(checkpoint)
    levels: list[tuple[str, World]] = [("1x World", world)]
    if region is not None:
        levels.append(("5x Region", load_world(region)))
    if finer is not None:
        through_path, straight_path = finer
        levels.append(("25x Nested (1x->5x->25x)", load_world(through_path)))
        levels.append(("25x Direct (1x->25x)", load_world(straight_path)))
    return levels


def render_cultures(
    out: Path,
    checkpoint: Path,
    region: Path | None = None,
    finer: tuple[Path, Path] | None = None,
) -> list[Path]:
    """Render M1 Cultures overview sheet and optional multi-scale comparison."""
    out.mkdir(parents=True, exist_ok=True)
    levels = _load_levels(checkpoint, region, finer)
    paths = [render_cultures_domain(out / "cultures_domain.png", levels[0][1])]
    if len(levels) > 1:
        paths.append(render_cultures_scales(out / "cultures_scales.png", levels))
    return paths


def render_settlements(
    out: Path,
    checkpoint: Path,
    region: Path | None = None,
    finer: tuple[Path, Path] | None = None,
) -> list[Path]:
    """Render M2 Settlements world sheet and optional multi-scale comparison."""
    out.mkdir(parents=True, exist_ok=True)
    levels = _load_levels(checkpoint, region, finer)
    paths = [render_settlements_world(out / "settlements_world.png", levels[0][1])]
    if len(levels) > 1:
        paths.append(render_settlements_scales(out / "settlements_scales.png", levels))
    return paths


def render_realms(
    out: Path,
    checkpoint: Path,
    region: Path | None = None,
    finer: tuple[Path, Path] | None = None,
    **scale_opts: object,
) -> list[Path]:
    """Render M3 Realms atlas sheet and optional multi-scale comparison + JSON metrics."""
    out.mkdir(parents=True, exist_ok=True)
    raw_dir = scale_opts.get("prepare_scales_dir")
    raw_focus = scale_opts.get("focus")
    raw_resume = scale_opts.get("resume", False)
    prepare_scales_dir = raw_dir if isinstance(raw_dir, Path) else None
    focus = (
        (float(raw_focus[0]), float(raw_focus[1]))
        if isinstance(raw_focus, tuple) and len(raw_focus) == MIN_LINE_POINTS
        else None
    )
    resume = bool(raw_resume)
    if prepare_scales_dir is not None and region is None and finer is None:
        pyramid = prepare_scales(checkpoint, prepare_scales_dir, focus=focus, resume=resume)
        region = pyramid.region_path
        finer = (pyramid.through_path, pyramid.straight_path)
    levels = _load_levels(checkpoint, region, finer)
    paths = [render_realms_atlas(out / "realms_atlas.png", levels[0][1])]
    if len(levels) > 1:
        paths.append(render_realms_scales(out / "realms_scales.png", levels))
        paths.append(write_scales_summary(out / "civilization_scales.json", levels))
    return paths


def run_scales(
    out: Path,
    checkpoint: Path,
    *,
    focus: tuple[float, float] | None = None,
    resume: bool = False,
) -> list[Path]:
    """Build or resume a canonical 1x / 5x / 25x (nested & direct) civilization pyramid."""
    pyramid = prepare_scales(checkpoint, out, focus=focus, resume=resume)
    return [
        pyramid.region_path,
        pyramid.through_path,
        pyramid.straight_path,
        pyramid.manifest_path,
    ]
