from collections.abc import Callable, Mapping
from typing import Protocol

def naming_profiles() -> list[str]: ...
def culture_names(
    rows: list[tuple[str, str, str | None, str | None, list[tuple[str, float]]]],
) -> list[str]: ...
def process_seeds(seed: int, area: bytes, streams: list[tuple[str, int]]) -> list[int]: ...
def noise_grid(
    seed: int,
    purpose: str,
    scale: float,
    octaves: int,
    x: memoryview[int] | memoryview[float],
    y: memoryview[int] | memoryview[float],
) -> bytes: ...
def profile_drops(
    distances: memoryview[int] | memoryview[float],
    heights: memoryview[int] | memoryview[float],
    windows: memoryview[int] | memoryview[float],
) -> bytes: ...
def raster_samples(
    length: int, read: Callable[[int, int], bytes], samples: list[tuple[int, int, int]]
) -> list[float]: ...
def geometry_wkb(shapes: list[dict[str, object]]) -> list[bytes]: ...
def contract_types() -> dict[str, list[tuple[str, str, list[str]]]]: ...
def structure_vocabulary() -> str: ...
def check_regions(descriptor: str, state: str) -> None: ...
def put_region(descriptor: str, state: str, region: str) -> str: ...
def region_choices(context: str, query: str) -> str: ...
def draw_region(context: str, drawing: str) -> str: ...
def wrapping_grid(bounds: list[float], width: int) -> tuple[int, int]: ...
def terrain_raster(
    grid: str,
    heights: memoryview[int] | memoryview[float],
    wraps: bool,
    coverage: bytes | None,
    surface: tuple[memoryview[int] | memoryview[float], bytes] | None = None,
) -> tuple[str, bytes]: ...
def field_raster(
    grid: str,
    band: str,
    values: memoryview[int] | memoryview[float],
    wraps: bool = False,
    coverage: bytes | None = None,
) -> tuple[str, bytes]: ...
def vector_catalog(profile: str, magic: str, kinds: str) -> str: ...
def hex_coverage(grid: str, features: str) -> str: ...
def authoring_catalog(profile: str) -> str: ...
def paint_terrain(grid: str, image: bytes, edit: str, land: str) -> tuple[str, bytes, bytes]: ...
def restore_terrain(grid: str, image: bytes, patch: bytes, redo: bool) -> tuple[str, bytes]: ...
def plan_edit(
    descriptor: str,
    command: str,
    query: Callable[[str], str],
    sample: Callable[[str], str],
    external: str,
) -> str: ...
def mark_edit(descriptor: str, record: str, query: Callable[[str], str], replay: bool) -> str: ...
def floor_shell(parent: str, building: str, street: str, reference: str) -> str: ...

class EditRejectedError(ValueError): ...

def catalogue_items() -> str: ...
def catalogue_weights(
    catalogue: str, inputs: str, values: str
) -> list[tuple[str, float, float]]: ...

type _Frame = tuple[bytes, float, float | None, list[float], list[float], bytes, int, str]

class _Packs(Protocol):
    def read(self, key: str, offset: int, length: int, /) -> bytes: ...
    def put(self, key: str, body: bytes, /) -> None: ...
    def exists(self, key: str, /) -> bool: ...
    def delete(self, key: str, /) -> None: ...
    def list_prefix(self, prefix: str, /) -> list[str]: ...

class NativeDraft:
    def __init__(
        self, source: Mapping[str, object], frame: _Frame | None, packs: _Packs
    ) -> None: ...
    @staticmethod
    def estimate(source: Mapping[str, object], frame: _Frame | None, packs: _Packs) -> object: ...
    def adopt(self, rows: list[tuple[bytes, bytes]]) -> None: ...
    def fork(self) -> NativeDraft: ...
    def info(self) -> object: ...
    def compute(self, through: int) -> None: ...
    def rebase(self, parent: Mapping[str, object]) -> str | None: ...
    def instruction_owners(self, edit: Mapping[str, object]) -> list[str]: ...
    def change(self, plan: Mapping[str, object]) -> None: ...
    def restore(self, checkpoint: str) -> None: ...
    def preview(self, full: bool) -> object: ...
    def vectors(
        self, reference: Mapping[str, object], name: str
    ) -> tuple[object, object, bytes]: ...
    def pack(self, reference: Mapping[str, object]) -> None: ...
    def rasters(self, emit: Callable[[str, str, str, object, bytes], None]) -> None: ...
    def commit(self, reference: Mapping[str, object]) -> None: ...
    def climate_at(self, points: memoryview[float]) -> bytes | None: ...
    def river_paths(self) -> tuple[bytes, bytes] | None: ...
    def heights(self, points: memoryview[float], fidelity: float) -> bytes: ...

def conditioned(
    seeds: tuple[int, int],
    lengths: tuple[float, float],
    bearing: float,
    modes: int,
    points: memoryview[float],
    pins: memoryview[float],
) -> bytes: ...
def fractal(
    seed: int,
    points: memoryview[float],
    spectrum: tuple[float, int, float, float],
    mode: str,
    ridge: tuple[float, float],
    pixel_span: float,
) -> bytes: ...
def cellular(seed: int, points: memoryview[float], spacing: float) -> bytes: ...
def gabor(
    seed: int,
    shape: tuple[int, int],
    bounds: tuple[float, float, float, float],
    sigma: float,
    impulses: float,
    controls: memoryview[float],
) -> bytes: ...
def branches(
    seed: int,
    n: int,
    stick: memoryview[float],
    spawn: memoryview[float],
    root: int,
    limits: tuple[int, int],
) -> tuple[bytes, bytes]: ...
def gaussian(shape: tuple[int, int], values: memoryview[float], sigma: float) -> bytes: ...
def incise(
    shape: tuple[int, int],
    heights: memoryview[float],
    hardness: memoryview[float],
    controls: tuple[float, float, float, float, float, float, float, float, float],
    iters: int,
) -> tuple[bytes, bytes]: ...
def spill_paths(
    shape: tuple[int, int], heights: memoryview[float], flags: memoryview[float], wraps: bool
) -> tuple[bytes, bytes, bytes]: ...
def drainage(shape: tuple[int, int], heights: memoryview[float]) -> tuple[bytes, bytes, bytes]: ...
def talus(
    shape: tuple[int, int],
    heights: memoryview[float],
    hardness: memoryview[float],
    controls: tuple[float, float, float],
    iters: int,
) -> bytes: ...
def transport(
    shape: tuple[int, int],
    cells: memoryview[float],
    interfaces: memoryview[float] | None,
    launches: memoryview[float],
    periodic: bool,
    tolerance: float,
) -> bytes: ...
def raster_segments(shape: tuple[int, int], data: memoryview[float]) -> bytes: ...
def project_profile(
    shape: tuple[int, int],
    field: memoryview[float],
    normals: tuple[memoryview[float], memoryview[float]],
    buckets: int,
    controls: tuple[float, float, float, float],
    exponential: bool,
) -> bytes: ...
def ridge(
    shape: tuple[int, int],
    bounds: tuple[float, float, float, float],
    segments: memoryview[float],
    peaks: memoryview[float],
    normals: tuple[memoryview[float], memoryview[float]],
    controls: tuple[float, float, float, float, float],
) -> tuple[bytes, bytes]: ...
def spectrum(seed: int, side: int, beta: float, stream: str = "lab.spectrum") -> bytes: ...
def cascade(
    seed: int, shape: tuple[int, int], mean: memoryview[float], loadings: memoryview[float]
) -> bytes: ...
def events(
    seed: int,
    shape: tuple[int, int],
    bounds: tuple[float, float, float, float],
    intensity: memoryview[float],
) -> bytes: ...
def patch_draw(
    seed: int,
    width: int,
    exemplar: memoryview[float],
    target: memoryview[float],
    mask: memoryview[float],
    settings: tuple[int, int, int, int],
    sigmas: memoryview[float],
) -> bytes: ...

type _Point = tuple[float, float]
type _Lines = list[list[_Point]]
type _Field = memoryview[float]
type _Branch = tuple[tuple[_Point, _Point], _Point, float]

def profile_figures(form: str, lengths: list[float]) -> dict[str, object]: ...
def describe_shore(courses: _Lines, rings: _Lines, rulers: list[float]) -> dict[str, object]: ...
def shape_profiles(
    lines: list[dict[str, object]],
    fences: _Lines,
    scale: tuple[float, float, float],
    draws: tuple[str, list[int]],
    rulers: list[float],
) -> list[dict[str, object]]: ...
def measure_chain(rings: _Lines) -> dict[str, float | None]: ...
def raise_chains(
    profile: tuple[str, float],
    placement: Mapping[str, object],
    draws: tuple[str, str, list[int]],
    measure: bool,
    figures: Mapping[str, object] | None,
) -> list[dict[str, object]]: ...
def unit_draws(seed: int, stream: str, keys: list[str], start: int, count: int) -> bytes: ...
def polygon_overlay(
    land: list[_Lines], pieces: _Lines, add: bool, half: float, precision: float
) -> list[_Lines]: ...
def escape_grid(
    shape: tuple[int, int], x: _Field, y: _Field, iterations: int, coefficients: list[_Field]
) -> bytes: ...
def cascade_grid(
    seed: int,
    stream: str,
    shape: tuple[int, int],
    scale: tuple[float, int],
    fields: tuple[_Field, _Field],
) -> bytes: ...
def noise_schedule(seed: int, stream: str, length: int, window: int, stride: int) -> list[int]: ...
def affine_orbit(
    seed: int, stream: str, branches: list[_Branch], skip: int, count: int
) -> bytes: ...
def harmonic_curve(frequencies: _Point, phases: _Point, times: _Field) -> bytes: ...

type _Curve = tuple[tuple[float, float], ...]
type _Profile = tuple[
    tuple[_Curve, ...],
    tuple[float, ...],
    tuple[_Curve, ...],
    tuple[_Curve, ...],
    tuple[_Curve, ...],
    tuple[float, float],
]
type _Layout = tuple[
    _Profile, bool, tuple[float, float], tuple[float, float, float, float], _Curve, _Curve, float
]

def value_at_length(points: _Curve, metres: float) -> float: ...
def keyed_draws(seed: int, stream: str, keys: list[int], count: int, normal: bool) -> bytes: ...
def shape_courses(
    seed: int,
    streams: tuple[str, str],
    profiles: list[_Profile],
    bands: list[tuple[int, float, float]],
    lines: list[tuple[memoryview[float], bool, list[tuple[float, float, int, int, float | None]]]],
    fixed: list[tuple[memoryview[float], bool]],
) -> tuple[list[bytes], list[tuple[int, bytes]]]: ...
def grow_courses(
    seed: int,
    stream: str,
    plans: list[_Layout],
    specs: list[tuple[int, int, tuple[float, float, float], memoryview[float]]],
) -> list[tuple[bytes, bytes, list[bytes]] | None]: ...
def lay_bodies(
    seed: int,
    stream: str,
    plans: list[_Layout],
    specs: list[tuple[int, int, bool, float, float, memoryview[float]]],
) -> list[bytes]: ...
def grow_skeleton(
    spec: tuple[int, str, tuple[float, float], float],
    plan: tuple[tuple[tuple[float, float], ...], tuple[float, float, float], int],
    grid: tuple[tuple[float, float, float, float], int, bool],
    sites: memoryview[float],
    clearance: memoryview[float],
) -> tuple[bytes, bytes, bytes]: ...
def planar_rings(
    specs: list[
        tuple[
            str, tuple[float, float], tuple[float, float], float, float, tuple[float, float, float]
        ]
    ],
) -> list[bytes]: ...
def noise_fields(
    stream: str, keys: list[int], sites: memoryview[float], wavelength: float, octaves: int
) -> bytes: ...
def frequency_bands(
    sites: memoryview[float], bands: list[tuple[int, float, float]], fidelity: float
) -> bytes: ...
def rough_ovals(
    stream: str,
    specs: list[tuple[int, tuple[float, float], tuple[float, float], float, float]],
    spectrum: tuple[int, int, float],
) -> list[bytes]: ...
def weighted_ranks(
    seed: int, stream: str, rows: list[tuple[int, list[tuple[int, float]]]]
) -> list[list[int]]: ...
def competitive_growth(
    sites: memoryview[float], links: memoryview[float], rates: memoryview[float]
) -> bytes: ...
def front_contest(
    sites: memoryview[float], links: memoryview[float], pace: memoryview[float]
) -> bytes: ...
def claim_ground(
    links: memoryview[float], pace: memoryview[float], seat: int, count: int
) -> list[int]: ...
def patch_ranks(
    sites: memoryview[float], groups: list[tuple[int, float, int]], octaves: int
) -> bytes: ...
def bounded_walks(
    seed: int,
    starts: list[tuple[tuple[float, float, float], int]],
    barriers: memoryview[float],
    fan: list[float],
    gait: tuple[float, float, float, float],
    field: tuple[float, int, float],
) -> list[bytes]: ...
def apply_patches(
    shape: tuple[int, int],
    grid: memoryview[float],
    edits: list[tuple[tuple[int, int], int, str, memoryview[float], memoryview[float]]],
) -> bytes: ...
def grid_prominence(shape: tuple[int, int], grid: memoryview[float], wraps: bool) -> bytes: ...
def grow_street_network(
    seed: int,
    stream: str,
    grid_bounds: tuple[float, float, float, float],
    grid_shape: tuple[int, int],
    heights: memoryview[float],
    major_angle: memoryview[float],
    minor_angle: memoryview[float],
    intensity: memoryview[float],
    drag: memoryview[float],
    allowed_mask: memoryview[int],
    fixed_offsets: memoryview[int],
    fixed_coords: memoryview[float],
    fixed_meta: memoryview[float],
    seeds: memoryview[float],
    params: tuple[
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        float,
        int,
        int,
    ],
    tier_rules: memoryview[float],
    radial_focal: tuple[float, float] | None = None,
) -> tuple[bytes, bytes, bytes, bytes, bytes]: ...
