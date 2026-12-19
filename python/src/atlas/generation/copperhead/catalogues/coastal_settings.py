"""The seaboards which coupled coast systems form on, and the shape each system takes there."""

from __future__ import annotations

from dataclasses import dataclass
from typing import override

import numpy as np

from atlas.generation.copperhead.arrays import XY, Field
from atlas.generation.copperhead.grid import Spectrum, Stripes, lerp, smoothstep

from .coastal_ground import Bedrock, Ellipse, Polyline, band, bump, emerge, repeated
from .coastal_systems import (
    ArcForm,
    Basin,
    BayForm,
    Carving,
    Frontage,
    Gate,
    Seaboard,
    Setting,
    Sound,
    SoundForm,
)
from .margins import VMIN

SAND_WAVES = Stripes(0.055, bearing=0.15 * np.pi, wavelength=0.034)


@dataclass(frozen=True)
class Mainland:
    """A profile rising from the shore, over a shelf which deepens away from it."""

    height: XY
    breadth: float
    curve: float
    edge: float
    shelf: XY
    limit: float = 1.3

    def rise(self, inland: Field, relief: float, texture: Field) -> Field:
        low, gain = self.height
        slope = np.clip(inland / self.breadth, 0.0, self.limit) ** self.curve
        sea = lerp(VMIN, self.edge, smoothstep(*self.shelf, inland))
        return np.where(inland > 0.0, (low + gain * relief) * slope * texture, sea)


@dataclass(frozen=True)
class LongIsle:
    """An island lying along the shore: its spine, half width and extent alongshore."""

    axis: Field
    half_width: Field
    extent: Field

    def potential(self, across: Field, narrowest: float, beyond: float) -> Field:
        """One on the spine, zero at the shore and below it past either end."""
        inside = 1.0 - np.abs(across - self.axis) / np.maximum(self.half_width, narrowest)
        return inside * self.extent - (1.0 - self.extent) * beyond

    def strait(self, across: Field, mainland: Field, flank: XY) -> Field:
        """Water between the landward flank and the mainland shore."""
        near, far = flank
        return smoothstep(
            self.axis + self.half_width * near, self.axis + self.half_width * far, across
        ) * (1.0 - smoothstep(mainland - 0.04, mainland + 0.01, across))


@dataclass(frozen=True)
class FaultTrough(BayForm):
    """Two unequal lobes of a fault trough, fed by a river through a delta strait."""

    delta: Polyline

    @override
    def flood(self, rock: Bedrock, gate: Gate) -> Basin:
        along, inland = gate.along, gate.inland
        axis = 0.21 + 0.032 * np.sin(3.4 * along + 0.5) + 0.024 * rock.wander.x
        lobes = (0.082 + 0.036 * np.cos(2.0 * np.pi * (along - 0.03) / 0.34)) * (
            1.0 - smoothstep(0.28, 0.43, np.abs(along))
        )
        water = bump(inland - axis, np.maximum(lobes, 0.024)) * (
            1.0 - smoothstep(0.31, 0.42, np.abs(along))
        )
        return Basin(water, self.delta.channel(along, inland, 0.026))


@dataclass(frozen=True)
class Fork:
    """One arm of a branching trough, reaching inland from the gate or from another arm."""

    course: Polyline
    width: float

    def water(self, along: Field, inland: Field, hills: Field) -> Field:
        distance, progress = self.course.measure(along, inland)
        width = self.width * (1.05 - 0.35 * progress) * (0.85 + 0.3 * hills)
        return bump(distance, np.maximum(width, 0.014))


@dataclass(frozen=True)
class FloodedTroughs(BayForm):
    """Flooded glacial troughs which branch behind the sill."""

    secondary_arms: tuple[Fork, ...]

    @override
    def flood(self, rock: Bedrock, gate: Gate) -> Basin:
        mouth = gate.centre, 0.12
        arms = (
            Fork(Polyline((mouth, (0.06, 0.22), (0.18, 0.32), (0.26, 0.41))), 0.046),
            Fork(Polyline((mouth, (-0.08, 0.23), (-0.22, 0.31), (-0.30, 0.24))), 0.046),
            *self.secondary_arms,
        )
        water = np.zeros_like(gate.along)
        for arm in arms:
            water = np.maximum(water, arm.water(gate.along, gate.inland, rock.hills))
        return Basin(water, np.zeros_like(water))


@dataclass(frozen=True)
class SpitGatedBay(BayForm):
    """A broad round bay behind two converging spits."""

    tributary: Polyline

    @override
    def flood(self, rock: Bedrock, gate: Gate) -> Basin:
        radius = np.hypot((gate.along - gate.centre + 0.02) / 0.28, (gate.inland - 0.23) / 0.14)
        water = np.clip(1.25 - radius + 0.18 * rock.wander.x, 0.0, 1.0) ** 1.4
        return Basin(water, self.tributary.channel(gate.along, gate.inland, 0.025))


@dataclass(frozen=True)
class CordilleranIsle(SoundForm):
    """A mountainous island, an inner strait strewn with islets and fjords on both shores."""

    mainland: Mainland
    fjord_threshold: float = 0.01

    @override
    def lay(self, board: Seaboard, front: Frontage) -> Sound:
        rock, along = board.rock, front.along
        shore = 0.17 + 0.05 * np.sin(3.8 * along + 0.4) + 0.045 * rock.wander.x
        across = board.past(shore, front.across)
        inland = across - shore
        heights = self.mainland.rise(inland, rock.relief, 0.45 + 0.65 * rock.ridges)
        fjords = repeated(2.0 * np.pi * along / 0.19 + 1.8 * rock.wander.y, (0.72, 0.94)) * bump(
            inland - 0.08, 0.09
        )
        heights = lerp(heights, -0.22, np.clip(1.1 * fjords, 0.0, 1.0))

        isle = LongIsle(
            -0.04 + 0.03 * np.sin(4.2 * along - 0.3) + 0.02 * rock.wander.x,
            0.082
            * (1.0 - 0.25 * smoothstep(0.18, 0.38, np.abs(along + 0.02)))
            * (0.82 + 0.36 * rock.hills),
            band(along, (-0.38, -0.28), (0.26, 0.36)),
        )
        strait = isle.strait(across, shore, (0.75, 1.15))
        heights = lerp(heights, -0.18 + 0.03 * rock.roughness, 0.85 * strait)
        heights = self.mountain_isle(rock, isle, front, across, heights)
        heights = self.archipelago(rock, isle, front, across, heights)
        return Sound(heights, (0.12, 0.03))

    def mountain_isle(
        self, rock: Bedrock, isle: LongIsle, front: Frontage, across: Field, heights: Field
    ) -> Field:
        potential = isle.potential(across, 0.02, 0.7)
        mountains = (
            (0.22 + 0.56 * rock.relief)
            * (np.clip(potential, 0.0, 1.1) ** 0.72)
            * (0.42 + 0.72 * rock.ridges)
        )
        heights = emerge(heights, potential > 0.0, 0.015 + mountains)
        # Fjords only cut the ocean flank.
        inlets = (
            repeated(2.0 * np.pi * front.along / 0.14 + 2.2 * rock.wander.x, (0.74, 0.94))
            * (isle.axis > across)
            * isle.extent
        )
        cut = np.clip(1.05 * inlets * band(potential, (-0.25, 0.05), (0.55, 0.85)), 0.0, 1.0)
        return np.where(
            cut > self.fjord_threshold, lerp(heights, np.minimum(heights, -0.15), cut), heights
        )

    def archipelago(
        self, rock: Bedrock, isle: LongIsle, front: Frontage, across: Field, heights: Field
    ) -> Field:
        """Bedrock islets clustered along the landward shore of the island."""
        rows: list[list[float]] = front.rolls[:66].reshape(11, 6).tolist()
        for place, off, length, width, turn, height in rows:
            islet = Ellipse(
                (
                    lerp(-0.12, 0.34, place),
                    isle.axis + isle.half_width + lerp(0.025, 0.095, off),
                ),
                (lerp(0.014, 0.034, length), lerp(0.008, 0.018, width)),
                lerp(-0.35, 0.35, turn),
            )
            radius = islet.radius(front.along, across)
            dome = (
                lerp(0.09, 0.24, height)
                * (np.clip(1.0 - radius, 0.0, 1.0) ** 1.2)
                * (0.6 + 0.5 * rock.ridges)
            )
            heights = emerge(heights, radius < 1.0, dome - 0.01)
        return heights


@dataclass(frozen=True)
class ForkedMoraine(SoundForm):
    """A moraine island with forked tail and barrier beach, off a drowned river mouth."""

    mainland: Mainland
    estuary: Polyline
    narrows: Polyline
    # Position along and off the moraine, length, width and height of each trailing islet.
    trailing: tuple[tuple[XY, XY, float], ...]
    bay_limit: float = 0.55
    bay_floor: float = -0.15
    barrier_threshold: float = 0.28

    @override
    def lay(self, board: Seaboard, front: Frontage) -> Sound:
        rock, along = board.rock, front.along
        shore = (
            0.14 * smoothstep(-0.38, -0.02, along)
            - 0.04 * (1.0 - smoothstep(-0.44, -0.16, along))
            + 0.038 * rock.wander.x
        )
        across = board.past(shore, front.across)
        texture = 0.45 + 0.65 * (0.5 * rock.ridges + 0.5 * rock.hills)
        heights = self.mainland.rise(across - shore, rock.relief, texture)
        distance, progress = self.estuary.measure(along, across)
        river = bump(distance, 0.026 * (1.15 - 0.45 * progress))
        heights = lerp(heights, -0.14, np.clip(1.18 * river, 0.0, 1.0))

        isle = LongIsle(
            -0.045 + 0.028 * along + 0.016 * np.sin(5.2 * along),
            0.058 * (1.0 - 0.22 * smoothstep(0.08, 0.30, along)) * (0.84 + 0.32 * rock.hills),
            band(along, (-0.29, -0.24), (0.24, 0.31)),
        )
        sheltered = (
            isle.strait(across, shore, (0.8, 1.25))
            * smoothstep(-0.29, -0.16, along)
            * (1.0 - smoothstep(0.22, 0.38, along))
        )
        heights = lerp(heights, -0.095 + 0.020 * rock.roughness, 0.86 * sheltered)
        heights = self.forked_isle(rock, isle, along, across, heights)
        heights = self.barrier_beach(rock, isle, along, across, heights)
        for (place, off), radii, height in self.trailing:
            radius = Ellipse((place, isle.axis + off), radii).radius(along, across)
            dome = (
                (0.06 + 0.26 * rock.relief)
                * height
                * (np.clip(1.0 - radius, 0.0, 1.0) ** 1.25)
                * (0.6 + 0.5 * rock.hills)
            )
            heights = emerge(heights, radius < 1.0, dome)
        # Tidal narrows part the head of the island from the mainland.
        narrows = self.narrows.channel(along, across, 0.013)
        heights = lerp(heights, -0.11, np.clip(1.25 * narrows, 0.0, 1.0))
        return Sound(heights, (0.08, -0.045 + 0.028 * 0.08 - 0.035))

    def forked_isle(
        self, rock: Bedrock, isle: LongIsle, along: Field, across: Field, heights: Field
    ) -> Field:
        """Two moraine ridges which part around a bay in the island's tail."""
        potential = isle.potential(across, 0.015, 0.8)
        bay_width = np.maximum(0.025 * smoothstep(0.05, 0.22, along), 0.004)
        bay = (1.0 - smoothstep(0.45, 1.05, np.abs(across - isle.axis) / bay_width)) * smoothstep(
            0.05, 0.11, along
        )
        inner = bump(across - (isle.axis + 0.022), 0.015) * isle.extent
        outer = bump(across - (isle.axis - 0.005), 0.017) * isle.extent * (1.0 - bay)
        crown = (
            (0.11 + 0.42 * rock.relief)
            * (0.42 * np.clip(potential, 0.0, 1.0) + 0.68 * inner + 0.44 * outer)
            * (0.55 + 0.55 * rock.ridges)
        )
        dry = (potential > 0.0) & (bay < self.bay_limit)
        heights = emerge(heights, dry, 0.010 + crown)
        floor = -0.052 + 0.014 * rock.roughness
        return lerp(heights, floor, 0.86 * bay * (potential > self.bay_floor))

    def barrier_beach(
        self, rock: Bedrock, isle: LongIsle, along: Field, across: Field, heights: Field
    ) -> Field:
        """A thin bar off the ocean shore, broken by inlets, with a lagoon behind it."""
        fine = rock.roughness
        bar = isle.axis - isle.half_width - 0.025 + 0.007 * fine
        ribbon = (
            bump(across - bar, 0.0085)
            * smoothstep(-0.21, -0.14, along)
            * (1.0 - smoothstep(0.09, 0.17, along))
        )
        flank = isle.axis - isle.half_width * 0.95, isle.axis - isle.half_width * 0.70
        lagoon = (
            smoothstep(bar + 0.006, bar + 0.015, across)
            * (1.0 - smoothstep(*flank, across))
            * smoothstep(-0.21, -0.13, along)
            * (1.0 - smoothstep(0.09, 0.17, along))
        )
        heights = lerp(heights, -0.030 + 0.009 * fine, 0.88 * lagoon)
        inlets = repeated(2.0 * np.pi * along / 0.12 + 2.0 * rock.wander.y, (0.84, 0.96))
        sand = (0.025 + 0.018 * rock.hills) * ribbon * (
            1.0 - 1.6 * inlets
        ) - 0.048 * inlets * ribbon
        return emerge(heights, ribbon > self.barrier_threshold, sand)


@dataclass(frozen=True)
class CuspateBanks(SoundForm):
    """A drowned river plain behind a cusped chain of sand banks."""

    mainland: Mainland
    estuaries: tuple[Polyline, ...]
    # The bar comes to a point at two cusps.
    banks: Polyline
    lagoon_ceiling: float = 0.005
    barrier_body: float = 0.26

    @override
    def lay(self, board: Seaboard, front: Frontage) -> Sound:
        rock, along = board.rock, front.along
        fine = rock.roughness
        shore = 0.08 + 0.05 * np.sin(3.0 * along) + 0.045 * rock.wander.x
        across = board.past(shore, front.across)
        heights = self.mainland.rise(across - shore, rock.relief, 0.50 + 0.55 * rock.hills)
        for river in self.estuaries:
            distance, progress = river.measure(along, across)
            width = 0.052 * (1.1 - 0.55 * progress) * (0.82 + 0.36 * rock.hills)
            valley = bump(distance, np.maximum(width, 0.016))
            heights = lerp(heights, -0.075 + 0.016 * fine, valley)
        bank = self.banks.across(along)
        lagoon = (
            smoothstep(bank + 0.01, bank + 0.05, across)
            * (1.0 - smoothstep(shore - 0.02, shore + 0.03, across))
            * smoothstep(-0.38, -0.28, along)
            * (1.0 - smoothstep(0.32, 0.40, along))
        )
        filled = lerp(heights, -0.058 + 0.016 * fine, 0.88 * lagoon)
        heights = np.where(heights < self.lagoon_ceiling, filled, heights)
        return Sound(self.outer_banks(rock, along, across, heights), (-0.04, -0.20))

    def outer_banks(self, rock: Bedrock, along: Field, across: Field, heights: Field) -> Field:
        """Slender sand banks, widest at their cusps, with tidal fans inside each inlet."""
        distance, progress = self.banks.measure(along, across)
        width = 0.011 + 0.009 * bump(progress - 0.38, 0.05) + 0.010 * bump(progress - 0.70, 0.05)
        body = bump(distance, width)
        inlets = repeated(2.0 * np.pi * progress * 5.5 + 1.6 * rock.wander.y, (0.86, 0.97))
        sand = (0.026 + 0.022 * rock.hills) * body * (1.0 - 1.7 * inlets) - 0.052 * inlets * body
        fans = inlets * bump(distance - 0.022, 0.018) * (self.banks.across(along) < across)
        return emerge(heights, body > self.barrier_body, sand) + 0.028 * fans


@dataclass(frozen=True)
class PeakChain(ArcForm):
    """A mountainous peninsula continued by peaks which fault straits separate."""

    peninsula: Polyline
    fault_arc: Polyline
    peaks: tuple[tuple[Ellipse, float], ...]

    @override
    def lay(self, board: Seaboard) -> Carving:
        rock, x, y = board.rock, board.x, board.y
        offshore, progress = self.peninsula.measure(x, y)
        width = lerp(0.18, 0.075, progress) * (0.80 + 0.42 * rock.hills)
        potential = 1.0 - offshore / np.maximum(width, 0.025)
        # A trench lies on one side of the arc and a shallower sea behind it.
        trench = smoothstep(-0.08, 0.22, (x - 0.02) * 0.65 - (y + 0.06) * 0.76)
        heights = lerp(-0.18 + 0.04 * rock.hills, VMIN, trench)
        nearest = np.minimum(offshore, self.fault_arc.distance(x, y))
        heights = np.maximum(heights, lerp(-0.05, VMIN, smoothstep(0.04, 0.24, nearest)))
        mountains = (
            (0.24 + 0.66 * rock.relief)
            * (np.clip(potential, 0.0, 1.2) ** 0.74)
            * (0.42 + 0.72 * rock.ridges)
        )
        heights = emerge(heights, potential > 0.0, 0.012 + mountains)
        heights = board.joined(heights, 0.42 + 0.72 * rock.ridges)
        for peak, height in self.peaks:
            radius = peak.radius(x, y) * (0.82 + 0.36 * rock.hills)
            summit = (
                height
                * (0.22 + 0.52 * rock.relief)
                * (np.clip(1.0 - radius, 0.0, 1.0) ** 1.15)
                * (0.45 + 0.70 * rock.ridges)
            )
            heights = emerge(heights, radius < 1.0, 0.010 + summit)
        return Carving(heights, 0.25 * np.pi, (-0.10, -0.13))


@dataclass(frozen=True)
class MoraineIsle:
    """A low island on a bent moraine ridge, scaled from the larger of a pair."""

    course: Polyline
    width: float
    scale: float = 1.0


@dataclass(frozen=True)
class HookedCape(ArcForm):
    """A hooked outwash cape with a trailing spit, beside moraine islands on wide shoals."""

    mainland: Mainland
    cape: Polyline
    spit: Polyline
    moraines: tuple[MoraineIsle, ...]
    spit_half_width: float = 0.011
    shoals: XY = (-0.075, -0.006)

    @override
    def lay(self, board: Seaboard) -> Carving:
        rock, x, y = board.rock, board.x, board.y
        bend = 0.04 * rock.wander.x
        inland = (
            (-x * 0.72 + y * 0.69) - 0.16 + bend
            if board.waterline is None
            else board.waterline + bend
        )
        heights = self.mainland.rise(inland, rock.relief, 0.48 + 0.60 * rock.hills)
        platform = np.clip(1.2 - Ellipse((0.04, -0.02), (0.36, 0.34)).radius(x, y), 0.0, 1.0)
        shoaled = lerp(heights, -0.055 + 0.020 * rock.roughness, platform)
        heights = np.where(heights < 0.0, shoaled, heights)
        heights = self.hooked_cape(board, heights)
        heights = self.moraine_isles(board, heights)
        # Tides comb the shoals into sand waves.
        waves = SAND_WAVES.draw(rock.plot.seed + 771, rock.plot.shape, (-0.58, -0.58, 0.58, 0.58))
        low, high = self.shoals
        heights = np.where((heights < high) & (heights > low), heights + 0.014 * waves, heights)
        return Carving(heights, 0.22 * np.pi, (0.14, 0.23))

    def hooked_cape(self, board: Seaboard, heights: Field) -> Field:
        rock = board.rock
        distance, progress = self.cape.measure(board.x, board.y)
        width = lerp(0.052, 0.016, smoothstep(0.15, 0.92, progress)) * (0.86 + 0.28 * rock.hills)
        potential = 1.0 - distance / np.maximum(width, 0.010)
        arm = (
            (0.07 + 0.24 * rock.relief)
            * (np.clip(potential, 0.0, 1.0) ** 0.78)
            * (0.55 + 0.55 * rock.ridges)
        )
        heights = emerge(heights, potential > 0.0, 0.008 + arm)
        spit = self.spit.distance(board.x, board.y)
        sand = 0.022 * (1.0 - spit / self.spit_half_width)
        return emerge(heights, spit < self.spit_half_width, sand)

    def moraine_isles(self, board: Seaboard, heights: Field) -> Field:
        rock = board.rock
        for isle in self.moraines:
            distance = isle.course.distance(board.x, board.y)
            potential = 1.0 - distance / (isle.width * (0.85 + 0.30 * rock.hills))
            ridge = (
                isle.scale
                * (0.07 + 0.22 * rock.relief)
                * (np.clip(potential, 0.0, 1.0) ** 0.80)
                * (0.55 + 0.55 * rock.ridges)
            )
            heights = emerge(heights, potential > 0.0, 0.008 + ridge)
        # A string of small islets continues the moraine off the root of the cape.
        for k in range(4):
            islet = Ellipse((-0.13 - k * 0.036, -0.08 - k * 0.022), (0.016, 0.008))
            radius = islet.radius(board.x, board.y)
            heights = emerge(heights, radius < 1.0, 0.045 * (1.0 - radius))
        return heights


@dataclass(frozen=True)
class ReefArc:
    """Positions relative to a chain of keys: distance, progress along it and seaward offset."""

    distance: Field
    progress: Field
    seaward: Field

    def reach(self, rise: XY, fall: XY) -> Field:
        return band(self.progress, rise, fall)


@dataclass(frozen=True)
class ReefKeys(ArcForm):
    """A low peninsula, a bay of mudbanks and a reef arc of keys beside deep water."""

    peninsula: Polyline
    keys: Polyline
    end_ring: Ellipse
    key_threshold: float = 0.22
    reef_threshold: float = 0.25

    @override
    def lay(self, board: Seaboard) -> Carving:
        rock, x, y = board.rock, board.x, board.y
        distance, progress = self.keys.measure(x, y)
        chain = ReefArc(distance, progress, np.where(y < self.keys.across(x), distance, -distance))
        straits = lerp(-0.028, VMIN, smoothstep(0.032, 0.20, chain.seaward))
        heights = lerp(self.back_platform(board), straits, smoothstep(-0.025, 0.025, chain.seaward))
        heights = self.peninsula_marsh(board, heights)
        heights = board.joined(heights, 0.06 + 0.14 * rock.hills)
        heights = self.key_chain(board, chain, heights)
        heights = self.outer_reef(rock, chain, heights)
        return Carving(heights, 0.32 * np.pi, (-0.15, -0.24))

    def back_platform(self, board: Seaboard) -> Field:
        """Shallow lime mud behind the keys, deepening into the open gulf."""
        rock, x, y = board.rock, board.x, board.y
        bay = (
            band(x, (-0.36, -0.18), (0.26, 0.36))
            * smoothstep(-0.26, -0.18, y)
            * (1.0 - smoothstep(0.18, 0.32, y))
        )
        spectrum = Spectrum(wavelength=0.11, octaves=5, hurst=0.82, mode="ridged")
        bent = rock.wander.bend(rock.plot.scaled(2.4), 0.03)
        mudbanks = smoothstep(0.66, 0.93, rock.plot.texture(862, spectrum, bent))
        floor = -0.034 - 0.020 * (1.0 - rock.hills) + 0.028 * mudbanks
        gulf = lerp(-0.14, -0.035, smoothstep(-0.44, -0.05, x))
        return lerp(gulf, floor, 0.90 * bay)

    def peninsula_marsh(self, board: Seaboard, heights: Field) -> Field:
        """Low land drained by sloughs, with mangrove bays along its rim."""
        rock = board.rock
        distance, progress = self.peninsula.measure(board.x, board.y)
        width = lerp(0.24, 0.14, progress) * (0.88 + 0.24 * rock.hills)
        potential = 1.0 - distance / np.maximum(width, 0.04)
        spectrum = Spectrum(wavelength=0.072, octaves=5, hurst=0.8, mode="ridged")
        slough = smoothstep(0.74, 0.95, rock.plot.texture(851, spectrum, rock.plot.scaled(3.4)))
        mangrove = smoothstep(0.62, 0.88, rock.hills) * smoothstep(0.15, 0.0, potential)
        land = (
            (0.042 + 0.14 * rock.relief)
            * (np.clip(potential, 0.0, 1.2) ** 0.72)
            * (0.55 + 0.55 * rock.hills)
            - 0.026 * slough
            - 0.035 * mangrove
        )
        return emerge(heights, potential > 0.0, land)

    def key_chain(self, board: Seaboard, chain: ReefArc, heights: Field) -> Field:
        """Long ribbons, then islands between scoured passes, then bars across the arc."""
        rock, distance, progress = board.rock, chain.distance, chain.progress
        creeks = repeated(2.0 * np.pi * progress * 16.0 + 1.4 * rock.wander.y, (0.90, 0.98))
        ribbons = (
            bump(distance, 0.011 * (0.85 + 0.30 * rock.hills))
            * chain.reach((0.02, 0.06), (0.41, 0.46))
            * (1.0 - 1.5 * creeks)
        )
        middle = chain.reach((0.46, 0.49), (0.62, 0.66))
        steps = np.sin(2.0 * np.pi * (progress - 0.47) * 19.0 + 0.8 * rock.wander.x)
        standing = smoothstep(0.35, 0.65, steps)
        islands = bump(distance, 0.009) * middle * standing
        passes = bump(distance, 0.018) * middle * (1.0 - standing)
        ring = bump(self.end_ring.radius(board.x, board.y) - 0.85, 0.24) * smoothstep(
            0.35, 0.75, rock.hills
        )
        body = np.maximum(np.maximum(ribbons, islands), np.maximum(self.oolite_bars(board), ring))
        above = body > self.key_threshold
        heights = emerge(heights, above, 0.006 + 0.036 * body * (0.65 + 0.45 * rock.hills))
        return heights - 0.042 * passes * ~above

    def oolite_bars(self, board: Seaboard) -> Field:
        """Tidal sand bars cemented across the line of the lower keys."""
        bars = np.zeros_like(board.x)
        rows: list[list[float]] = board.rolls[:45].reshape(9, 5).tolist()
        for i, (east, north, turn, length, width) in enumerate(rows):
            x, y = self.keys.at(np.linspace(0.68, 0.88, len(rows)).item(i))
            bar = Ellipse(
                (x + lerp(-0.005, 0.005, east), y + lerp(-0.005, 0.005, north)),
                (lerp(0.016, 0.028, length), lerp(0.0045, 0.0075, width)),
                0.66 * np.pi + lerp(-0.10, 0.10, turn),
            )
            radius = bar.radius(board.x, board.y) * (0.85 + 0.30 * board.rock.hills)
            bars = np.maximum(bars, np.clip(1.0 - radius, 0.0, 1.0))
        return bars

    def outer_reef(self, rock: Bedrock, chain: ReefArc, heights: Field) -> Field:
        """A broken reef crest seaward of the keys, across a narrow channel."""
        crest = (
            bump(chain.seaward - 0.028, 0.008)
            * smoothstep(0.01, 0.06, chain.progress)
            * (1.0 - smoothstep(0.90, 0.98, chain.progress))
        )
        breaks = repeated(2.0 * np.pi * chain.progress * 22.0 + 2.0 * rock.wander.y, (0.76, 0.94))
        reef = -0.009 + 0.011 * rock.hills * crest - 0.022 * breaks
        return emerge(heights, crest > self.reef_threshold, reef)


TECTONIC_HIGH = Setting(
    relief=1.0,
    ridge_width=0.068,
    bay=FaultTrough(
        throat=0.019,
        sill=0.0,
        delta=Polyline(((0.14, 0.19), (0.19, 0.27), (0.15, 0.35), (0.22, 0.46))),
    ),
    sound=CordilleranIsle(
        mainland=Mainland((0.20, 0.65), 0.36, 0.78, -0.05, (-0.46, 0.0)),
    ),
    arc=PeakChain(
        peninsula=Polyline(((0.36, 0.46), (0.25, 0.24), (0.14, 0.06))),
        fault_arc=Polyline(((0.12, 0.04), (-0.02, -0.09), (-0.18, -0.18), (-0.36, -0.22))),
        peaks=(
            (Ellipse((0.02, -0.05), (0.058, 0.030), 0.62), 0.85),
            (Ellipse((-0.10, -0.13), (0.044, 0.026), 0.45), 0.74),
            (Ellipse((-0.21, -0.19), (0.062, 0.034), 0.25), 0.92),
            (Ellipse((-0.32, -0.22), (0.036, 0.020), 0.15), 0.58),
            (Ellipse((-0.41, -0.23), (0.024, 0.016), 0.10), 0.44),
        ),
    ),
)
GLACIAL_HILLY = Setting(
    relief=0.50,
    ridge_width=0.082,
    bay=FloodedTroughs(
        throat=0.022,
        sill=0.09,
        secondary_arms=(
            Fork(Polyline(((0.04, 0.21), (-0.03, 0.34), (0.02, 0.44))), 0.028),
            Fork(Polyline(((-0.10, 0.22), (-0.16, 0.38))), 0.028),
        ),
    ),
    sound=ForkedMoraine(
        mainland=Mainland((0.12, 0.48), 0.40, 0.82, -0.03, (-0.44, 0.0)),
        estuary=Polyline(
            ((-0.30, -0.10), (-0.33, 0.04), (-0.28, 0.18), (-0.34, 0.33), (-0.29, 0.48))
        ),
        narrows=Polyline(((-0.27, -0.09), (-0.25, -0.01), (-0.22, 0.05))),
        trailing=(
            ((0.32, 0.036), (0.023, 0.010), 0.22),
            ((0.38, -0.020), (0.028, 0.019), 0.34),
            ((0.46, 0.022), (0.040, 0.024), 0.42),
        ),
    ),
    arc=HookedCape(
        mainland=Mainland((0.10, 0.36), 0.36, 0.82, -0.05, (-0.48, 0.04), limit=1.2),
        cape=Polyline(
            (
                (-0.24, 0.02),
                (-0.10, -0.05),
                (0.06, -0.06),
                (0.18, 0.00),
                (0.21, 0.14),
                (0.15, 0.25),
                (0.06, 0.24),
                (0.04, 0.18),
            )
        ),
        spit=Polyline(((0.17, -0.02), (0.16, -0.10), (0.14, -0.16))),
        moraines=(
            MoraineIsle(
                Polyline(((-0.18, -0.19), (-0.08, -0.14), (-0.03, -0.21), (-0.18, -0.21))), 0.036
            ),
            MoraineIsle(
                Polyline(((0.09, -0.25), (0.22, -0.23), (0.20, -0.16), (0.16, -0.24))), 0.028, 0.78
            ),
        ),
    ),
)
CARBONATE_PLAIN = Setting(
    relief=0.17,
    ridge_width=0.044,
    bay=SpitGatedBay(
        throat=0.021,
        sill=0.0,
        tributary=Polyline(((0.08, 0.30), (0.16, 0.40), (0.13, 0.50))),
    ),
    sound=CuspateBanks(
        mainland=Mainland((0.05, 0.22), 0.44, 0.85, -0.035, (-0.46, 0.0)),
        estuaries=(
            Polyline(((-0.08, 0.04), (-0.16, 0.17), (-0.28, 0.27), (-0.38, 0.36))),
            Polyline(((0.10, 0.05), (0.06, 0.20), (-0.02, 0.34), (-0.08, 0.46))),
            Polyline(((0.06, 0.20), (0.18, 0.31), (0.25, 0.42))),
        ),
        banks=Polyline(
            (
                (-0.38, -0.06),
                (-0.20, -0.13),
                (-0.04, -0.21),
                (0.10, -0.14),
                (0.24, -0.18),
                (0.34, -0.02),
                (0.39, 0.14),
            )
        ),
    ),
    arc=ReefKeys(
        peninsula=Polyline(((0.28, 0.52), (0.25, 0.34), (0.21, 0.18))),
        keys=Polyline(
            (
                (0.34, 0.14),
                (0.27, -0.01),
                (0.14, -0.13),
                (-0.02, -0.21),
                (-0.19, -0.25),
                (-0.31, -0.26),
                (-0.41, -0.26),
            )
        ),
        end_ring=Ellipse((-0.41, -0.26), (0.024, 0.020)),
    ),
)
