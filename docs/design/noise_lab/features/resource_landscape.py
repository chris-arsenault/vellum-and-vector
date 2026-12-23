"""Hold each candidate occurrence fixed while changing the supporting landscape."""

from pathlib import Path

import numpy as np
from atlas.generation import checkpoint
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.catalogues.resources.forms import (
    COPPER,
    HARDWOOD,
    SHELLS,
    Ground,
    Habitat,
    Window,
    unit,
)
from atlas.generation.copperhead.processes.stages import World
from atlas.generation.copperhead.products.provinces import Structure, Substrate
from atlas.generation.materials.rock import ROCKS
from scipy import ndimage as ndi

from .resource_gallery import (
    COLD,
    GREEN,
    WARM,
    composition,
    mix,
    page,
    panel,
    save,
    terrain,
)


def centre(weight, radius):
    # Select windows on incoming terrain alone, before drawing any occurrence.
    scores = ndi.uniform_filter(weight.astype(float), 2 * radius)
    inner = scores[radius:-radius, radius:-radius]
    y, x = np.unravel_index(inner.argmax(), inner.shape)
    return int(y + radius), int(x + radius)


def landscape(world: World, at, w, radius):
    y, x = at
    grid = world.living.grid
    points = (y + radius * w.y, x + radius * w.x)

    def read(field):
        return ndi.map_coordinates(field.astype(float), points, order=1)

    h = read(world.terrain.heights)
    sea = read(world.marine) > 0.5
    on_land = read(world.living.exposed) > 0.5
    living = world.living
    wet = read(living.earth.wet)
    fertile = read(living.earth.fertility)
    # Lakes and ice are unavailable to either study population.
    habitat = Habitat(
        np.where(on_land | sea, h, np.inf),
        sea,
        wet,
        fertile,
        unit(read(living.stand_years) / 180),
    )
    joints = np.array([ROCKS[k].jointing for k in ROCK_KEYS] + [0.0])
    strike = world.read(Structure).grain(np.array([[grid.x[x], grid.y[y]]])).item()
    ground = Ground(
        h - np.median(h[on_land]), read(joints[world.read(Substrate).rock]), strike
    )
    return ground, habitat, on_land, terrain(h, sea)


def traces(water, at, radius, exposed):
    """Carry a fading trace of exposed material along the world's actual drainage."""
    y, x = at
    shape = water.drainage.depth.shape
    crop = np.s_[y - radius : y + radius, x - radius : x + radius]
    source = np.zeros(shape)
    n = 2 * radius
    source[crop] = exposed.reshape(n, 4, n, 4).mean(axis=(1, 3))
    cells = np.flatnonzero(source)
    strength = source.ravel()[cells]
    trail = np.zeros(source.size)
    # Restrict this diagnostic to the distance covered by one quarter of the window.
    for _ in range(radius // 2):
        target = water.below(cells)
        flowing = (target != cells) & (water.drainage.discharge[cells] > 0)
        cells = target[flowing]
        strength = strength[flowing] * 0.87
        np.maximum.at(trail, cells, strength)
    return trail.reshape(shape)[crop].repeat(4, 0).repeat(4, 1)


def comparisons(out: Path, seed: int, path: Path):
    world: World = checkpoint.decode(path.read_bytes())
    radius = 48
    w = Window.at(seed, radius * 8)
    km = round(2 * radius * world.living.grid.step / 1000)
    h = world.terrain.heights
    land = world.living.exposed
    quiet = (world.living.presence < 0.02) & land
    coast = world.marine & (h > -35)
    sites = [
        ("Quiet interior", centre(quiet, radius)),
        ("High ground", centre(land * np.log1p(np.maximum(h, 0)), radius)),
        ("Shallow coast", centre(coast * 1.0 + land * 0.52, radius)),
    ]
    fig, axes = page(
        3,
        4,
        f"05    Three landscapes   /   Copperhead seed {world.seed}",
        f"Same candidate per row, {km} km across. Orange shows exposure. Blue follows the original drainage grid. Green and pink show living yields.",
    )
    for (title, at), row in zip(sites, axes, strict=True):
        ground, habitat, on_land, base = landscape(world, at, w, radius)
        d = COPPER.body.draw(w, ground, 1.0)
        a, b = COPPER.compose(w, ground, d)
        shows = d.exposed(ground) & on_land
        trace = traces(world.water, at, radius, shows)
        panel(row[0], f"{title}   /   x{at[1]} y{at[0]}", base)
        panel(
            row[1],
            f"Copper and silver   /   {np.degrees(ground.strike) % 180:.0f}° grain",
            composition(a, b),
        )
        panel(
            row[2],
            "Cuts and downstream traces",
            mix(mix(base, shows, WARM), unit(trace**0.35), COLD),
        )
        wood = HARDWOOD.draw(w, habitat, 1.0).yield_field * on_land
        shells = SHELLS.draw(Window(w.x, w.y, seed + 1), habitat, 1.0).yield_field
        panel(
            row[3],
            "Hardwood • green    Shell • pink",
            mix(mix(base, np.sqrt(wood), GREEN), np.sqrt(shells), "#ff8c92"),
        )
    return [save(fig, out / "landscapes.png")]
