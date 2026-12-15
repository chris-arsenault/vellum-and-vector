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
