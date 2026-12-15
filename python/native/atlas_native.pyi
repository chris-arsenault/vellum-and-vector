from collections.abc import Callable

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
def structure_vocabulary() -> str: ...
