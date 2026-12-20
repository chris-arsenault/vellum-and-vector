"""Construction rules for a site on the accepted rock and tectonic network."""

from dataclasses import dataclass
from math import log, pi, sqrt
from math import pow as power
from typing import Annotated
from uuid import UUID

from atlas.generation.copperhead.catalogues.selection import BEHAVIOUR, Entry, unit
from atlas.generation.copperhead.catalogues.tectonics import Role
from atlas.generation.copperhead.chance import Stream
from atlas.generation.copperhead.controls import Landforms as Controls
from atlas.generation.copperhead.shapes import Span
from atlas.generation.materials.crust import CRUSTS, Crust
from atlas.generation.materials.rock import ROCKS, Rock

from . import profiles
from .definition import Formation, Group, ReliefForm
from .impacts import INFILLED, ImpactStyle
from .mountains import MountainStyle
from .plans import Folds, Massif, Spine
from .plateaus import FRIABLE, MASSIVE, STEPPED, Cuesta, Hogback, PlateauStyle, Tableland
from .profiles import Edifice, Platform, Scar, Target, Upland, Vent
from .volcanics import (
    CALDERA,
    INTACT,
    SHIELD,
    STRATOCONE,
    Build,
    Collapse,
    VolcanicStyle,
)

FRIABLE_COMPETENCE = 0.3
STEPPED_BEDDING = 0.55
INFILL_PRESERVATION = 0.4
HOLOCENE_YEARS = 11_700
RECENT_YEARS = 100_000


@dataclass(frozen=True)
class Tectonics:
    role: Role | None
    station: float
    compression: float
    extension: float
    junction: float

    def age(self, rng: Stream) -> float:
        return self.station if self.role == Role.TRACK else rng.unit()

    def preservation(self, initial: float) -> float:
        return initial * (1 - 0.45 * max(self.compression, self.extension))


@dataclass(frozen=True)
class Bedrock:
    crust: Crust
    rock: Rock
    bedding: float
    contact: float

    @property
    def marine(self) -> bool:
        return CRUSTS[self.crust].marine


@dataclass(frozen=True)
class Ground:
    source: UUID
    area: float
    bearing: float
    cold: float
    tectonics: Tectonics
    bed: Bedrock

    def dimensions(self, ratio: float, coverage: float = 1.0) -> tuple[float, float]:
        width = sqrt(4 * self.area * coverage / (pi * ratio))
        return ratio * width, width


def pick[T](rng: Stream, options: list[tuple[T, float]]) -> T:
    total = sum(w for _, w in options)
    if total <= 0:
        raise ValueError("No suitable landform")
    t = rng.unit() * total
    for item, w in options:
        t -= w
        if t < 0:
            return item
    return options[-1][0]


def world_relief_scale(span: float) -> float:
    return power(span / (span + 240_000), 0.38)


def uplift(width: float, wall: float, controls: Controls) -> float:
    return (
        4.35 * power(width / 2, 0.58) * (0.62 + 1.06 * wall**2) * sqrt(controls.prominence / 2200)
    )


def orogen(g: Ground, c: Controls, rng: Stream) -> Formation:
    a, b, d = g.tectonics.compression, g.bed.bedding, g.tectonics.extension
    great = g.area / (g.area + 18e6)
    kind, plan, ratio, wall, gain, possible = pick(
        rng,
        [
            (
                (
                    ReliefForm.CORDILLERA,
                    Spine.branching(c.branching),
                    5.2,
                    0.78,
                    1.18,
                    (profiles.ALPINE, profiles.CORDILLERAN),
                ),
                great * (0.35 + 1.25 * a) * (1.15 - 0.55 * b),
            ),
            (
                (
                    ReliefForm.FOLD_BELT,
                    Folds(),
                    4.6,
                    0.68,
                    0.92,
                    (profiles.ALPINE, profiles.FOLD_THRUST),
                ),
                great * (0.20 + 1.15 * a) * (0.35 + 1.10 * b),
            ),
            (
                (
                    ReliefForm.FAULT_BLOCK,
                    Spine.branching(c.branching),
                    4.4,
                    0.82,
                    0.98,
                    (profiles.ALPINE, profiles.FAULT_BLOCK),
                ),
                great * (0.20 + 1.35 * d) * (1.05 - 0.3 * a),
            ),
            (
                (
                    ReliefForm.UPLAND_DOME,
                    Massif(),
                    1.28,
                    0.48,
                    0.58,
                    (profiles.ALPINE, profiles.WORN),
                ),
                great * (1 - 0.65 * a) * (1 - 0.65 * d) * (1.1 - 0.7 * b),
            ),
            (
                (
                    ReliefForm.SPUR,
                    Spine.branching(c.branching),
                    2.2,
                    0.58,
                    0.72,
                    (profiles.CORDILLERAN, profiles.WORN),
                ),
                (1 - great) * (0.65 + 0.55 * (a + d)),
            ),
        ],
    )
    ratio *= plan.elongation(rng.unit())
    length, width = g.dimensions(1 + (ratio - 1) * 0.64 / (0.32 + c.width))
    relief = uplift(width, wall, c) * gain
    upland = Upland(relief, a, d, b, g.cold - 0.0055 * relief)
    profile = pick(rng, [(p, p.weight(upland)) for p in possible])
    style = MountainStyle(
        unit(c.asymmetry * (0.4 + d)),
        unit(1 - wall + 0.24 * (1 - ROCKS[g.bed.rock].hardness)),
        plan,
    )
    return Formation(
        Group.OROGEN,
        kind.value,
        g.source,
        g.bed.rock,
        g.bearing,
        length,
        width,
        relief,
        style,
        profile,
        flanks=kind.flanks,
    )


def platform(g: Ground, c: Controls, rng: Stream) -> Formation:
    rock = ROCKS[g.bed.rock]
    great = unit((log(g.area / 1e6) + 9.5) / 12.7)
    b, f = g.bed.bedding, g.tectonics.extension
    kind, attitude, retreat, ratio, wall, gain = pick(
        rng,
        [
            (
                (ReliefForm.TABLELAND, Tableland(0.04), 0.15, 1.45, 0.78, 0.86),
                great**3 * (0.35 + 1.15 * b) * (1 - 0.35 * f),
            ),
            (
                (ReliefForm.RIM_SCARP, Hogback(0.75), 0.42, 3.1, 0.88, 0.96),
                great**2 * (0.25 + 1.25 * g.bed.contact + 1.15 * f + 0.45 * b),
            ),
            (
                (ReliefForm.MESA, Tableland(0.08), 0.88, 1.45, 0.88, 0.92),
                max(0.0, great - 0.14)
                * 4.2
                * (1 - 0.65 * great)
                * (0.4 + 0.95 * b + 0.55 * rock.competence),
            ),
            (
                (ReliefForm.OUTCROP, Hogback(0.6), 0.96, 1.75, 0.84, 0.78),
                max(0.0, 1 - 5.4 * great) * 2.2 * (0.45 + 0.95 * rock.competence),
            ),
            ((ReliefForm.CUESTA, Cuesta(0.35), 0.3, 3.1, 0.88, 0.96), great * b * (1 - f)),
            (
                (ReliefForm.BASIN, Tableland(0.0), 0.0, 1.6, 0.45, 0.55),
                great**3 * {Crust.SEDIMENTARY: 0.4, Crust.SHIELD: 0.15}.get(g.bed.crust, 0.0),
            ),
            (
                (ReliefForm.LAVA_PLATEAU, Tableland(0.0), 0.18, 1.9, 0.78, 0.86),
                great**3 * (0.58 if g.bed.crust == Crust.VOLCANIC else 0.0),
            ),
        ],
    )
    length, width = g.dimensions(ratio, 0.68 + c.width)
    relief = uplift(width, wall, c) * gain
    platform = Platform(kind.margin, relief)
    profile = pick(rng, [(p, p.weight(platform)) for p in profiles.RIMS])
    beds = (
        FRIABLE
        if rock.competence < FRIABLE_COMPETENCE
        else STEPPED
        if b > STEPPED_BEDDING
        else MASSIVE
    )
    style = PlateauStyle(attitude, unit(retreat + 0.15 * rock.jointing), beds)
    return Formation(
        Group.PLATFORM,
        kind.value,
        g.source,
        g.bed.rock,
        g.bearing,
        length,
        width,
        -relief if kind.section else relief,
        kind.section or style,
        profile,
        flanks=kind.flanks,
    )


@dataclass(frozen=True)
class Survival:
    """How many craters a crust keeps for its area, and how fresh they stay."""

    abundance: float
    least: float
    most: float


SURVIVAL = {
    Crust.SHIELD: Survival(1.55, 0.35, 0.96),
    Crust.SEDIMENTARY: Survival(0.58, 0.4, 0.88),
    Crust.METAMORPHIC: Survival(0.44, 0.24, 0.72),
    Crust.SHELF_SEDIMENT: Survival(0.22, 0.22, 0.65),
    Crust.VOLCANIC: Survival(0.12, 0.55, 0.95),
}


def impact(g: Ground, c: Controls, rng: Stream) -> Formation:
    kept = SURVIVAL[g.bed.crust]
    preservation = g.tectonics.preservation(rng.uniform(kept.least, kept.most))
    diameter = sqrt(4 * g.area / pi)
    scar = Scar(Target.WET if g.bed.marine else Target.DRY, diameter, preservation)
    profile = pick(rng, [(p, p.weight(scar)) for p in profiles.CRATERS])
    form = profile.cavity(diameter)
    buried = g.bed.marine or preservation < INFILL_PRESERVATION
    rim = INFILLED if buried else form.rim
    style = ImpactStyle(rim, 1 - preservation, form)
    length, width = g.dimensions(rng.uniform(1.0, rim.elongation))
    depth = (
        18.5
        * power(diameter / 2, 0.38)
        * sqrt(c.prominence / 2200)
        * profile.depth_scale
        * (0.55 + 0.55 * preservation)
    )
    return Formation(
        Group.IMPACT,
        form.key,
        g.source,
        g.bed.rock,
        rng.uniform(0, pi),
        length,
        width,
        depth,
        style,
        profile,
        marine=g.bed.marine,
    )


@dataclass(frozen=True, kw_only=True)
class Volcano(Entry):
    """One kind of volcano."""

    vent: Vent
    """The setting its foot is chosen for."""
    build: Annotated[Build, BEHAVIOUR]
    collapse: Annotated[Collapse, BEHAVIOUR]
    elongation: float
    """Length of its foot as a multiple of the breadth, away from a rift."""
    relief: float
    """Height as a multiple of what its breadth alone would give."""
    ages: Span
    """Years since it last erupted."""
    heat: float
    """Heat at its vent while it is active."""
    reach: float
    """How far that heat is felt, in half-widths of its foot."""


CONE = Volcano(
    key="stratocone",
    name="Stratovolcano",
    about="A steep central cone of ash and lava, at home where fractures meet and along an arc.",
    vent=Vent.STRATOCONE,
    build=STRATOCONE,
    collapse=INTACT,
    elongation=1.15,
    relief=1.15,
    ages=Span(200.0, 4000.0),
    heat=0.85,
    reach=2.4,
)
DOME = Volcano(
    key="shield",
    name="Shield volcano",
    about="A broad low dome of fluid lava, at home on a rift or a hot spot's track.",
    vent=Vent.SHIELD,
    build=SHIELD,
    collapse=INTACT,
    elongation=1.3,
    relief=0.6,
    ages=Span(200.0, 6000.0),
    heat=0.78,
    reach=2.4,
)
RING = Volcano(
    key="caldera",
    name="Caldera",
    about="A great centre collapsed into its emptied chamber, ringed by its rim and often holding a new cone.",
    vent=Vent.CALDERA,
    build=STRATOCONE,
    collapse=CALDERA,
    elongation=1.12,
    relief=0.7,
    ages=Span(300.0, 12000.0),
    heat=1.0,
    reach=2.8,
)
SCORIA = Volcano(
    key="scoria_cone",
    name="Cinder cone",
    about="A small steep cone of scoria over one vent, on an open fracture or a greater centre's flank.",
    vent=Vent.SCORIA_CONE,
    build=STRATOCONE,
    collapse=INTACT,
    elongation=1.38,
    relief=0.85,
    ages=Span(500.0, 9000.0),
    heat=0.55,
    reach=1.8,
)
SEAMOUNT = Volcano(
    key="seamount",
    name="Seamount",
    about="A submerged volcanic cone built over an oceanic hot spot track or seafloor fracture.",
    vent=Vent.SHIELD,
    build=SHIELD,
    collapse=INTACT,
    elongation=1.15,
    relief=0.95,
    ages=Span(800.0, 50000.0),
    heat=0.45,
    reach=1.6,
)
VOLCANOES = (CONE, DOME, RING, SCORIA, SEAMOUNT)


def waning(years: float) -> tuple[float, float]:
    """Power and reach since the last eruption, by glacial epoch."""
    if years < HOLOCENE_YEARS:
        return 1.0, float("inf")
    if years < RECENT_YEARS:
        return 0.65, 1.9
    return 0.18, 0.85


def volcano(g: Ground, c: Controls, rng: Stream) -> Formation:
    great = unit(g.area / (g.area + 12e6) + 0.18 * (c.rarity - 0.35))
    arc = float(g.tectonics.role == Role.ARC)
    j = g.tectonics.junction
    kind = (
        SEAMOUNT
        if g.bed.marine
        else pick(
            rng,
            [
                (CONE, great * (0.4 + 1.2 * j + 0.8 * arc)),
                (DOME, great * (0.9 - 0.6 * arc) * (1 - 0.5 * j)),
                (RING, great**2 * (0.15 + 0.5 * j)),
                (SCORIA, (1 - great) * (1.3 - 0.7 * j)),
            ],
        )
    )
    age = g.tectonics.age(rng)
    years = kind.ages.least + (kind.ages.most - kind.ages.least) * age
    ratio = rng.uniform(1.6, 3.2) if g.tectonics.role == Role.RIFT else kind.elongation
    standing = Edifice(kind.vent, years, ratio)
    profile = pick(rng, [(p, p.weight(standing)) for p in profiles.EDIFICES])
    build, collapse = profile.explain(kind.build, kind.collapse)
    style = VolcanicStyle(collapse, age, build)
    _, diameter = g.dimensions(ratio, 0.68 + c.width)
    width = diameter / (1 + diameter / 68000)
    length = width * ratio
    relief = uplift(2 * width, 0.82, c) * kind.relief * (1 - 0.65 * age)
    power, reach = waning(years)
    return Formation(
        Group.VOLCANO,
        kind.key,
        g.source,
        g.bed.rock,
        g.bearing,
        length,
        width,
        relief,
        style,
        profile,
        marine=g.bed.marine,
        age_years=years,
        heat=kind.heat * power,
        heat_reach=width * max(1.0, min(kind.reach, reach)) / 2,
    )
