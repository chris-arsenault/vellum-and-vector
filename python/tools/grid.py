"""Run after make check-python. Compare with native/examples/grid.rs."""

from array import array
from time import perf_counter

from atlas_native import noise_grid

axis = memoryview(array("d", range(512)))
start = perf_counter()
for _ in range(20):
    noise_grid(45, "terrain", 56.0, 4, axis, axis)
print(f"Python binding {(perf_counter() - start) * 50:.2f} ms/grid")
