"""Ground for the ecosystem studies, built by hand or read from a generated world."""

from dataclasses import dataclass, field, replace

import numpy as np
from atlas.generation.copperhead.arrays import Field, Mask, identity, key
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.catalogues.water import YEAR
from atlas.generation.copperhead.chance import keyed
from atlas.generation.materials.rock import ROCKS, Rock
from scipy import ndimage as ndi
from shapely import contains_xy

from .ecosystem_parts import COPING, DOMINANTS, Assembly
from .ecosystems import Country, Ground
from .river_work import ramp, sample

# Loose ground over ordinary bedded rock in a warm, wet climate, in metres.
MANTLE_M = 1.5
# Slope that strips a mantle to a third of its depth.
STRIPPING = 0.035
# Ground over which slopes and the hollows between them share one soil.
SLOPE_REACH_M = 4_000.0
# Distance over which half the dust falls out of the wind.
DUST_M = 260_000.0
# How far one landmass leans towards a dominant or a way of coping.
FEATURED = {"dominants": 0.24, "coping": 0.12}
# How far, and over what distance, luck varies within a landmass.
FORTUNE, FORTUNE_M = 0.30, 900_000.0
# Reach of the mixing where two landmasses touch.
MIXING_M = 90_000.0


def facts(name: str) -> Field:
    return np.array([getattr(ROCKS[k], name) for k in ROCK_KEYS])


def weathered(yields: Field, mean_c: Field, rain_m: Field, slope: Field) -> Field:
    """Warm rain rots rock. Steep ground sheds what forms."""
    pace = 0.3 + 0.7 * ramp(rain_m / 1.3) * np.clip(2 ** ((mean_c - 14) / 14), 0.2, 1.6)
    return MANTLE_M * yields * pace * np.exp(-slope / STRIPPING)


def dust(
    source: Field, east: Field, north: Field, step: float, *, wraps: bool, half_m: float = DUST_M
) -> Field:
    """Follow the wind back to every place that could have supplied this one."""
    rows, cols = np.indices(source.shape).astype(float)
    speed = np.maximum(np.hypot(east, north), 1e-9)
    u, v = east / speed, north / speed
    stride = max(1.0, half_m / step / 10)
    total = np.zeros_like(source)
    mode = "grid-wrap" if wraps else "constant"
    for k in range(30):
        at = (rows, cols)
        rows = rows - stride * ndi.map_coordinates(v, at, order=1, mode="nearest")
        cols = cols - stride * ndi.map_coordinates(u, at, order=1, mode="nearest")
        fallen = 0.5 ** ((k + 1) * stride * step / half_m)
        total += fallen * ndi.map_coordinates(source, (rows, cols), order=1, mode=mode)
    return total * stride * step / half_m


@dataclass(frozen=True)
class Site:
    """Ground for the exposed cells, with the fields a study draws around it."""

    ground: Ground
    country: Country
    height: Field
    # Sea, lakes and ice hold no ecosystem here.
    water: Mask
    ice: Mask
    silt_m: Field
    river_m: Field
    land: Field
    # Eastward and northward wind over the whole map, and what is unusual about each cell.
    wind: tuple[Field, Field] = ()
    signs: dict[str, Field] = field(default_factory=dict)

    @property
    def shape(self) -> tuple[int, int]:
        return self.country.shape


@dataclass(frozen=True)
class Weather:
    name: str
    mean_c: float
    rain_m: float
    contrast: float = 0.3
    swing_c: float = 16.0

    def demand(self, mean_c: Field) -> Field:
        return np.maximum(0.2, 0.5 + 0.033 * mean_c)


COLD = Weather("Cold", -3, 0.45, swing_c=22)
COOL = Weather("Cool and wet", 6, 1.15, swing_c=16)
TEMPERATE = Weather("Temperate", 12, 0.75, swing_c=17)
SEASONAL = Weather("Hot with a dry season", 24, 0.85, 0.75, 8)
ARID = Weather("Hot and dry", 23, 0.17, 0.45, 14)
TROPICAL = Weather("Hot and wet", 25, 2.3, 0.25, 5)
WEATHERS = (COLD, COOL, TEMPERATE, SEASONAL, ARID, TROPICAL)


@dataclass(frozen=True)
class Basin:
    """One 360 km landscape. A range feeds a river, and an older river has died beside it."""

    seed: int
    width_m: float = 360_000.0
    depth_m: float = 240_000.0
    step: float = 1500.0

    def axes(self) -> tuple[Field, Field]:
        x = (np.arange(round(self.width_m / self.step)) + 0.5) * self.step
        y = (np.arange(round(self.depth_m / self.step)) + 0.5) * self.step
        return np.meshgrid(x, y)

    def noise(self, name: str, wavelength: float, octaves: int = 6) -> Field:
        x, y = self.axes()
        return sample(self.seed, "basin/" + name, x, y, wavelength, self.step, octaves)

    def course(self, name: str, start: float, end: float, bend: float) -> Field:
        """Distance to a wandering course that runs from the range to the foot of the map."""
        _, y = self.axes()
        s = np.arange(0, self.depth_m, self.step / 6)
        swing = sample(self.seed, "course/" + name, s, 0, 130_000, self.step, 6, 0.85)
        line = start + (end - start) * s / self.depth_m + bend * swing
        open_ = np.ones(y.shape, dtype=bool)
        rows = np.minimum((s / self.step).astype(int), y.shape[0] - 1)
        cols = np.clip((line / self.step).astype(int), 0, y.shape[1] - 1)
        open_[rows, cols] = False
        return ndi.distance_transform_edt(open_) * self.step

    def relief(self) -> tuple[Field, Field]:
        """Height, and the share of each cell that is mountain."""
        x, y = self.axes()
        foot = 0.30 + 0.22 * (x / self.width_m - 0.5) + 0.30 * self.noise("foot", 150_000)
        range_ = ramp((foot - y / self.depth_m) / 0.24 + 0.35)
        peaks = 0.55 + 1.0 * np.abs(self.noise("peaks", 46_000, 5))
        height = 60 + 0.00055 * (self.depth_m - y) + 1900 * range_ * peaks
        return height + 24 * self.noise("swells", 60_000), range_

    def under(self, w: Weather) -> Site:
        x, y = self.axes()
        height, range_ = self.relief()
        river = self.course("living", 235_000, 262_000, 60_000)
        dead = self.course("dead", 165_000, 88_000, 60_000)
        open_ = 1 - range_
        width = 4600 * np.exp(0.7 * self.noise("floodplain", 50_000))
        flood = np.exp(-((river / width) ** 2)) * open_
        bed = np.exp(-((dead / (1.2 * width)) ** 2)) * open_
        height = height - 16 * flood - 9 * bed
        # A cell holds both slopes and hollows, so its soil answers to their average.
        slope = np.hypot(*np.gradient(height, self.step))
        slope = ndi.gaussian_filter(slope, SLOPE_REACH_M / self.step) + 0.0006
        # Limestone in the west, clay in the middle and sand between them.
        lime = ramp((0.30 - x / self.width_m) / 0.16 + 1.5 * self.noise("lime", 110_000) + 0.5)
        clay = ramp((0.17 - np.abs(x / self.width_m - 0.60)) / 0.16
                    + 1.8 * self.noise("clay", 100_000) + 0.4)
        share = {
            Rock.GRANITE: range_,
            Rock.LIMESTONE: open_ * lime,
            Rock.SHALE: open_ * (1 - lime) * clay,
            Rock.SANDSTONE: open_ * (1 - lime) * (1 - clay),
        }

        def rock(name: str) -> Field:
            return sum(part * getattr(ROCKS[k], name) for k, part in share.items())

        mean = w.mean_c - 0.0062 * np.maximum(height - 90, 0)
        rain = w.rain_m * (1 + 0.55 * range_ + 0.10 * self.noise("rain", 170_000))
        demand = w.demand(mean)
        dry = np.clip(1 - rain / demand, 0, 1)
        silt = 1.7 * ramp((x / self.width_m - 0.80) / 0.14 + 1.6 * self.noise("silt", 95_000) + 0.4)
        silt = silt * open_ * (1 - flood)
        alluvium = 3.0 * flood + 1.4 * bed
        fresh = np.minimum(silt + alluvium, 1.5) / 1.5
        mantle = weathered(rock("soil_yield"), mean, rain, slope) + silt + alluvium
        # A closed hollow. Rain has no way out of it but the air.
        pan = np.exp(-(((x - 148_000) / 27_000) ** 2 + ((y - 186_000) / 19_000) ** 2))
        pan = ramp((pan + 0.28 * self.noise("pan", 28_000) - 0.35) / 0.3) * open_ * (1 - bed)
        salt = pan * ramp((dry - 0.35) / 0.3)
        damp = ramp((rain / demand - 0.45) / 0.6)
        wet = np.maximum(0.78 * flood, 0.70 * bed * damp)
        g = Ground(
            summer_c=mean + w.swing_c / 2,
            winter_c=mean - w.swing_c / 2,
            rain_m=rain,
            demand_m=demand,
            contrast=np.full_like(rain, w.contrast),
            seep_m=0.7 * flood * demand,
            deep=0.55 * bed,
            wet=wet,
            mantle_m=mantle,
            sand=(rock("weathered_texture") * (1 - fresh) + 0.22 * fresh) * (1 - 0.7 * pan),
            bases=rock("bases") * (1 - fresh) + 0.62 * fresh,
            salt=salt,
            slope=slope * (1 - pan),
            porous=rock("permeability") * (1 - 0.6 * fresh) * (1 - pan),
            debris_m=0.16 * np.maximum(flood, bed * damp),
        )
        flat = Ground(**{k: v.ravel() for k, v in vars(g).items()})
        toll = np.exp(1.1 * self.noise("travel", 42_000)) * (1 + 60 * slope)
        blank = np.zeros(x.shape, dtype=bool)
        cells = np.arange(x.size)
        country = Country(cells, x.shape, self.step, toll.ravel())
        return Site(flat, country, height, blank, blank, silt.ravel(), alluvium.ravel(),
                    np.zeros(x.size, dtype=int))


@dataclass(frozen=True)
class Character:
    """How a landmass leans, part by part. One is no lean at all."""

    lean: dict[str, float]

    @classmethod
    def drawn(cls, seed: int, name: str) -> "Character":
        parts = [("dominants", p) for p in DOMINANTS] + [("coping", p) for p in COPING]
        source = key(identity(seed, "ecosystem character"), name)
        z = keyed(source, "lean", list(range(len(parts))), normal=True).ravel()
        return cls({p: float(np.exp(FEATURED[kind] * v)) for (kind, p), v in zip(parts, z, strict=True)})

    def favouring(self, part: str, amount: float) -> "Character":
        return replace(self, lean={**self.lean, part: self.lean.get(part, 1.0) * amount})

    @property
    def strongest(self) -> tuple[str, float]:
        return max(self.lean.items(), key=lambda item: item[1])


PLAIN = Character({})


def landmasses(lands, x: Field, y: Field) -> Field:
    """Number the landmasses from the largest. Ground outside them joins the nearest."""
    result = np.zeros(x.shape, dtype=int)
    order = sorted(lands, key=lambda land: -land.geometry.area)
    for i, land in enumerate(order, 1):
        west, low, east, high = land.geometry.bounds
        near = (x >= west) & (x <= east) & (y >= low) & (y <= high) & (result == 0)
        result[near] = np.where(contains_xy(land.geometry, x[near], y[near]), i, 0)
    nearest = ndi.distance_transform_edt(result == 0, return_distances=False, return_indices=True)
    return result[tuple(nearest)]


def world_site(w) -> Site:
    """Read the finished world on its terrain grid. Nothing here changes it."""
    grid = w.terrain.grid
    x, y = grid.points()
    water = w.water
    height, step, shape = w.terrain.heights, grid.step, x.shape
    mode = ("nearest", "wrap" if w.wraps else "nearest")
    blur = lambda v, cells: ndi.gaussian_filter(v, cells, mode=mode)  # noqa: E731
    air = w.snow_temperature()
    mean, swing = air.mean_c, air.seasonal_range_c
    rain = w.rainfall(x, y).annual_mm / 1000
    demand = np.maximum(w.moisture.read(w.moisture.demand_mm, x, y) / 1000, 0.05)
    dry = np.clip(1 - rain / demand, 0, 1)
    marine, lake, ice = w.marine, water.submerged() & ~w.marine, w.ice.thickness > 1
    exposed = ~(marine | lake | ice)
    rock = w.dislocation.kinds(w.substrate.rock).reshape(shape)
    ground = np.where(marine, 0.0, height)
    slope = blur(np.hypot(*np.gradient(ground, step)), SLOPE_REACH_M / step) + 0.0004
    # Rivers and springs feed the ground beside them.
    flow = np.where(exposed, water.drainage.discharge.reshape(shape), 0.0)
    feed = 1 - np.exp(-np.sqrt(flow / 60))
    seep = np.minimum(flow * YEAR / step**2, 0.7 * demand) * feed
    old = (water.history.former | water.history.intermittent).astype(float)
    forming = np.where(exposed, water.drainage.forming.reshape(shape), 0.0)
    lost = np.maximum(forming - flow, 0)
    pores = facts("permeability")[rock]
    under = water.drainage.groundwater.discharge.reshape(shape)
    buried = 0.9 * (1 - np.exp(-np.sqrt((lost + 3 * under) / 12))) * (0.35 + pores) + 0.6 * old
    green = w.greenwood.sample(grid, "vitality")
    deep = np.maximum(np.maximum(buried, blur(buried, 1.0) * 1.6), 0.8 * np.tanh(2 * green))
    # Ice left fresh, ground-up rock where it lay.
    scoured = np.tanh(w.ice.relict / 500) * ~ice
    bare_ground = ramp((dry - 0.70) / 0.2) * (0.3 + 0.7 * facts("weathered_texture")[rock])
    breeze = w.wind(x, y)
    source = (0.7 * bare_ground + 0.55 * scoured * ramp((mean + 4) / 8)) * exposed
    silt = 2.0 * dust(source, breeze.east, breeze.north, step, wraps=w.wraps)
    silt *= exposed * ramp((0.80 - dry) / 0.2) * np.exp(-slope / 0.012)
    river = np.clip(water.deposits, 0, 6) + 2.5 * feed * np.exp(-slope / 0.004)
    laid = np.clip(w.ice.deposits_m, 0, 6) + river + silt
    fresh = np.minimum(laid, 1.5) / 1.5
    mantle = weathered(facts("soil_yield")[rock], mean, rain, slope) * (1 - 0.45 * scoured) + laid
    salt = np.maximum(water.shores.salinity * np.exp(-slope / 0.004), 0.0)
    salt = np.maximum(salt * np.where(dry > 0, 1.0, 0.8), facts("salt")[rock] * dry)
    salt = np.maximum(salt, np.tanh(3 * w.salt.sample(grid, "deposit")))
    wet = np.clip(water.shores.wetland, 0, 1)
    fields = Ground(
        summer_c=mean + swing / 2,
        winter_c=mean - swing / 2,
        rain_m=rain,
        demand_m=demand,
        contrast=np.clip(w.moisture.read(w.moisture.seasonal_contrast, x, y), 0, 1),
        seep_m=seep,
        deep=np.clip(deep, 0, 1),
        wet=wet,
        mantle_m=mantle,
        sand=facts("weathered_texture")[rock] * (1 - fresh) + 0.22 * fresh,
        bases=np.clip(facts("bases")[rock] * (1 - fresh) + 0.62 * fresh + 0.08 * scoured, 0, 1),
        salt=np.clip(salt, 0, 1),
        slope=slope,
        porous=pores * (1 - 0.6 * fresh),
        debris_m=0.16 * np.maximum(wet, np.tanh(3 * green)),
    )
    cells = np.flatnonzero(exposed)
    toll = np.exp(1.1 * sample(w.seed, "ecosystem travel", x, y, 260_000, step))
    toll = toll * (1 + 60 * slope) * (1 + 2.5 * feed)
    country = Country(cells, shape, step, toll.ravel()[cells], wraps=w.wraps)
    lands = landmasses(w.land.land, x, y)
    flat = Ground(**{k: v.ravel()[cells] for k, v in vars(fields).items()})
    signs = world_signs(w, fields, exposed, rock, silt, river, lake, old, blur)
    return Site(flat, country, height, marine | lake, ice & ~marine, silt.ravel()[cells],
                river.ravel()[cells], lands.ravel()[cells], (breeze.east, breeze.north),
                {k: np.asarray(v, dtype=float).ravel()[cells] for k, v in signs.items()})


def world_signs(w, g: Ground, exposed, rock, silt, river, lake, old, blur) -> dict[str, Field]:
    """How strongly each cell shows something a traveller would remark on, from nought to one."""
    grid = w.terrain.grid
    x, y = grid.points()
    cells = lambda metres: metres / grid.step  # noqa: E731
    is_rock = lambda *names: np.isin(rock, [ROCK_KEYS.index(n) for n in names])  # noqa: E731
    ratio = g.rain_m / g.demand_m
    weight = np.maximum(blur(exposed.astype(float), cells(280_000)), 1e-3)
    around = lambda v: blur(np.where(exposed, v, 0), cells(280_000)) / weight  # noqa: E731
    height = np.where(w.marine, 0, w.terrain.heights)
    # Magic sites are small. The country within a day or two of one still shows it.
    lit = lambda v: ramp(1.6 - ndi.distance_transform_edt(v < 0.05) / cells(40_000)) * (v.max() > 0.05)  # noqa: E731
    # Ground lying well below the country around it, with that country close by.
    walled = ramp((blur(height, cells(110_000)) - height - 120) / 300)
    return {
        "black earth": ramp((silt - 0.5) / 0.6) * ramp((g.bases - 0.45) / 0.2),
        "white lime": is_rock(Rock.LIMESTONE, Rock.MARBLE) * ramp((1.6 - g.mantle_m) / 0.8),
        "black basalt": is_rock(Rock.BASALT),
        "old ash": is_rock(Rock.TUFF),
        "salt ground": ramp((g.salt - 0.12) / 0.2),
        "ice-scoured": ramp((w.ice.relict - 500) / 500),
        "dead rivers": blur(old, 1.5) > 0.12,
        "buried water": ramp((g.deep - 0.35) / 0.25),
        "great river": ramp((river - 1.6) / 1.2),
        "drowned": ramp((blur(g.wet, 1.5) - 0.12) / 0.2),
        "many lakes": ramp((blur(lake.astype(float), cells(35_000)) - 0.06) / 0.12),
        "sea fog": ramp((w.moisture.read(w.moisture.fog, x, y) - 0.16) / 0.18),
        "storm-beaten": ramp((w.moisture.read(w.storminess, x, y) - 0.2) / 0.35),
        "rain shadow": ramp((0.55 - ratio / np.maximum(around(ratio), 0.05)) / 0.3),
        "rain island": ramp((ratio / np.maximum(around(ratio), 0.05) - 1.35) / 0.5),
        "deep frost": ramp((-9 - g.winter_c) / 8),
        "high plateau": ramp((height - 700) / 500) * ramp((0.016 - g.slope) / 0.008),
        "mountain-walled": walled,
        "aurora-lit": ramp((w.aurora.incident - 0.25) / 0.35),
        "Greenwood roots": lit(w.greenwood.sample(grid, "vitality")),
        "Salt crystal": lit(w.salt.sample(grid, "deposit")),
        "captured Fire": lit(w.fire.sample(grid, "energy")),
        "Hallowed": lit(w.hallowed.sample(grid, "sanctity")),
    }


@dataclass(frozen=True)
class Favour:
    """How each part of an ecosystem fares across a site. Good luck goes to the exceptional."""

    site: Site
    seed: int

    def fortune(self, part: str) -> Field:
        """Old fires, pests and storms help a part in one region and set it back in the next."""
        c = self.site.country
        row, col = np.divmod(c.cells, c.shape[1])
        run = sample(self.seed, f"ecosystem fortune/{part}", col * c.step, row * c.step,
                     FORTUNE_M, c.step)
        return np.exp(FORTUNE * run)

    def blend(self, lean: Field) -> Field:
        """Growth crosses freely where two landmasses touch, so their characters mix there."""
        c = self.site.country
        mode = ("nearest", "wrap" if c.wraps else "nearest")
        reach = MIXING_M / c.step
        ground = ndi.gaussian_filter(c.grid(np.ones(len(lean)), 0.0), reach, mode=mode)
        mixed = ndi.gaussian_filter(c.grid(np.log(lean), 0.0), reach, mode=mode)
        return np.exp((mixed / np.maximum(ground, 1e-9)).ravel()[c.cells])

    def over(self, a: Assembly, characters: dict[int, Character]) -> Field:
        numbers = np.array(sorted(characters))
        at = np.searchsorted(numbers, self.site.land)
        result = np.ones((len(a), len(self.site.ground)))
        for part in (*DOMINANTS, *COPING):
            lean = np.array([characters[n].lean.get(part, 1.0) for n in numbers])
            rows = a.led_by(part)
            result[rows] *= self.blend(lean[at]) * self.fortune(part)
        result[a.ordinary] = np.minimum(result[a.ordinary], 1.0)
        return result


def characters(site: Site, seed: int, wishes: dict[int, tuple[str, float]] | None = None):
    """Each landmass draws its own character. An author can add a wish for one of them."""
    drawn = {n: Character.drawn(seed, f"land {n}") for n in np.unique(site.land).tolist()}
    for land, wish in (wishes or {}).items():
        drawn[land] = drawn[land].favouring(*wish)
    return drawn
