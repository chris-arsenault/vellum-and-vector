"""Calibrated coast profiles and the conditional mix of finer reaches."""

from dataclasses import dataclass, field, replace
from typing import override

from atlas.generation.copperhead.shapes import (
    CRYSTAL_CLEAVAGE,
    ONE,
    Bodies,
    Character,
    Curve,
    Motif,
    Roughness,
    level,
)

from .coastal_margins import (
    BIOGENIC_REEF,
    DENDRITIC,
    DROWNED,
    EMERGENT,
    EQUILIBRIUM,
    ESTUARINE,
    GLACIAL_STRANDFLAT,
    HILLY,
    KARST_FRACTURED,
    LONGSHORE_DRIFT,
    MACROTIDAL,
    MOUNTAINOUS,
    PLAIN,
    PLUNGING_FOLDS,
    TABLELAND,
    WAVE_SCOUR,
    CoastStyle4D,
)
from .coastal_settings import CARBONATE_PLAIN, GLACIAL_HILLY, TECTONIC_HIGH
from .coastal_systems import BOTTLENECK_BAY, KEY_ARC, SOUND_ISLAND, CoastalSystemStyle
from .selection import Entry, ramp
from .tectonics import Margin

type Construction = CoastStyle4D | CoastalSystemStyle


GLACIAL_COLD: Curve = ((-25.0, 1.0), (-19.0, 0.4), (-13.0, 0.0))
# Lengths of coast at which the teachers' shores were measured.
TEACHER_LENGTHS_M = (500.0, 2000.0, 8000.0, 16000.0, 32000.0, 128000.0, 256000.0)


def measured(*values: float) -> Curve:
    """A trait fitted at each of the teachers' lengths, shortest first."""
    return tuple(zip(TEACHER_LENGTHS_M, values, strict=True))


def coastal(roughness: Roughness, bodies: Bodies, *, inlets: Motif, capes: Motif) -> Character:
    """Every coast varies by the same spread and couples its features equally strongly."""
    return Character(roughness, bodies, 0.3, 0.6, inlets, capes)


@dataclass(frozen=True)
class Causes:
    key: int
    cold: float | None
    margin: Margin
    parent: str | None = None
    relief: float | None = None
    concordance: float | None = None
    grain: float | None = None
    wonders: tuple[float, float, float] = (0.0, 0.0, 0.0)


@dataclass(frozen=True)
class Development:
    terrain: CoastStyle4D | None = None
    system: CoastalSystemStyle | None = None

    def __call__(self, g: Causes, fragmentation: float, roll: float) -> Construction | None:
        """Break up a suitable reach with a coupled system, or develop its margin."""
        if self.system is not None and roll < fragmentation:
            if g.cold is not None and roll < fragmentation * ramp(GLACIAL_COLD, g.cold):
                return replace(self.system, margin=GLACIAL_HILLY)
            return self.system
        return self.terrain


@dataclass(frozen=True)
class Coast(Entry):
    teachers: str
    lowland: float
    character: Character
    children: dict[str, float]
    margin: dict[Margin, float]
    cold: Curve = ()
    relief: Curve = ()
    concordance: Curve = ()
    glacial: bool = False
    construction: Development = Development()

    def weight(self, g: Causes) -> float:
        """Ordinary coasts inherit from their parent reach and give way to any wonder."""
        parent = BY_KEY[g.parent].children.get(self.key, 0.0) if g.parent else 1.0
        return self.suitability(g) * parent * (1.0 - max(g.wonders))

    def suitability(self, g: Causes) -> float:
        if self.glacial and g.cold is None:
            return 0.0
        if self.concordance and g.concordance is None:
            return 0.0
        return (
            ramp(self.cold, g.cold)
            * self.margin[g.margin]
            * ramp(self.relief, None if g.relief is None else max(0.0, g.relief))
            * ramp(self.concordance, g.concordance)
        )


@dataclass(frozen=True)
class Wonder:
    """A magical influence on the shore, by its place among those each reach records."""

    channel: int

    def strength(self, g: Causes) -> float:
        return g.wonders[self.channel]


STEAM = Wonder(0)
BREACH = Wonder(1)
CRYSTAL = Wonder(2)


@dataclass(frozen=True)
class WonderCoast(Coast):
    """A coast which only its own wonder makes, whatever reach it interrupts."""

    wonder: Wonder = field(kw_only=True)

    @override
    def weight(self, g: Causes) -> float:
        return self.suitability(g) * self.wonder.strength(g)


COASTS: tuple[Coast, ...] = (
    Coast(
        key="fjord",
        name="Fjord coast",
        about="Ice-carved troughs drowned by the sea: long, narrow, steep-sided inlets with side branches, skerries off their mouths, and few beaches.",
        teachers="Western Norway at Sognefjord (OSM coastline, 50 km); Norwegian coast (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(MOUNTAINOUS, DROWNED, GLACIAL_STRANDFLAT, WAVE_SCOUR),
            CoastalSystemStyle(BOTTLENECK_BAY, GLACIAL_HILLY),
        ),
        character=coastal(
            Roughness(
                amplitude=measured(0.2147, 0.478, 1.2144, 2.2562, 0.196, 0.1387, 0.108),
                cusp=level(0.3),
                patchiness=level(0.5),
                grain=level(1.5),
            ),
            Bodies(
                rate=measured(0.5592, 0.0287, 0.0012, 0.0002, 0.0055, 0.0148, 0.0244),
                members=level(3.0),
                offset=level(0.6),
                spread=level(1.2),
                elongation=level(1.8),
                parallel=level(0.3),
                grain=level(0.3),
            ),
            inlets=Motif(
                rate=measured(0.1133, 0.2286, 0.3769, 0.4522, 0.067, 0.06, 0.06),
                aspect=((300.0, 1.5), (2000.0, 3.0), (20000.0, 5.0)),
                spread=level(0.4),
                taper=level(0.55),
                wander=level(0.15),
                lean=level(0.4),
                grain=level(0.5),
            ),
            capes=Motif(
                rate=measured(0.1198, 0.113, 0.0942, 0.121, 0.0156, 0.0257, 0.033),
                aspect=level(1.5),
                spread=level(0.4),
                taper=level(0.4),
                wander=level(0.2),
                lean=level(0.2),
                grain=level(0.3),
            ),
        ),
        lowland=0.25,
        children={"fjord": 0.6, "skerry-strandflat": 0.25, "headland-and-bay": 0.15},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.3,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 0.5,
        },
        glacial=True,
        cold=GLACIAL_COLD,
        relief=((100.0, 0.05), (400.0, 0.5), (900.0, 1.0)),
    ),
    Coast(
        key="skerry-strandflat",
        name="Skerry coast",
        about="A low platform scoured by ice and risen from the sea, its edge broken into a belt of thousands of rocky islets and crossing channels.",
        teachers="Stockholm outer archipelago (OSM coastline, 50 km); Bohuslän to Stockholm (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, DROWNED, GLACIAL_STRANDFLAT, WAVE_SCOUR),
            CoastalSystemStyle(KEY_ARC, GLACIAL_HILLY),
        ),
        character=coastal(
            Roughness(
                amplitude=measured(0.1002, 0.143, 0.1984, 0.2296, 0.0445, 0.0456, 0.0516),
                cusp=level(0.5),
                patchiness=level(0.6),
                grain=level(1.2),
            ),
            Bodies(
                rate=measured(0.8858, 0.0668, 0.0028, 0.0007, 0.0479, 0.0734, 0.121),
                members=level(6.0),
                offset=((200.0, 2.0), (5000.0, 1.0)),
                spread=level(2.5),
                elongation=level(1.7),
                parallel=level(0.2),
                grain=level(0.3),
            ),
            inlets=Motif(
                rate=measured(0.1931, 0.0983, 0.03, 0.03, 0.0405, 0.1101, 0.1815),
                aspect=level(1.4),
                spread=level(0.5),
                taper=level(0.5),
                wander=level(0.5),
                lean=level(0.3),
                grain=level(0.2),
            ),
            capes=Motif(
                rate=measured(0.0766, 0.0501, 0.0196, 0.0222, 0.0971, 0.0459, 0.0315),
                aspect=level(1.2),
                spread=level(0.5),
                taper=level(0.4),
                wander=level(0.5),
                lean=level(0.3),
                grain=level(0.2),
            ),
        ),
        lowland=2.0,
        children={"skerry-strandflat": 0.75, "fjord": 0.25},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.2,
            Margin.RIFTED: 0.6,
            Margin.SHELF: 1.5,
        },
        glacial=True,
        cold=GLACIAL_COLD,
        relief=((60.0, 1.0), (300.0, 0.4), (800.0, 0.05)),
    ),
    Coast(
        key="ria",
        name="Ria coast",
        about="River valleys drowned by a rising sea, never glaciated: funnel-shaped inlets that branch like the drainage they were, between ridges whose drowned hilltops stand as islands.",
        teachers="Rías de Arousa and Pontevedra, Galicia (OSM coastline, 50 km); Galicia (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, ESTUARINE, DENDRITIC, MACROTIDAL),
            CoastalSystemStyle(BOTTLENECK_BAY, CARBONATE_PLAIN),
        ),
        character=coastal(
            Roughness(
                amplitude=measured(0.0943, 0.0857, 0.0769, 0.0722, 0.0676, 0.06, 0.06),
                cusp=level(0.4),
                patchiness=level(0.4),
                grain=ONE,
            ),
            Bodies(
                rate=measured(0.0761, 0.0027, 0.0, 0.0, 0.0045, 0.0045, 0.0045),
                members=level(2.0),
                offset=level(1.2),
                spread=ONE,
                elongation=level(1.6),
                parallel=level(0.3),
            ),
            inlets=Motif(
                rate=measured(0.0221, 0.0157, 0.0079, 0.0047, 0.0659, 0.0857, 0.1101),
                aspect=((300.0, 1.2), (5000.0, 2.5), (20000.0, 3.0)),
                spread=level(0.5),
                taper=level(0.85),
                wander=level(0.35),
                lean=level(0.1),
            ),
            capes=Motif(
                rate=measured(0.1632, 0.123, 0.1113, 0.1113, 0.0642, 0.0389, 0.0303),
                spread=level(0.4),
                taper=level(0.4),
                wander=level(0.3),
            ),
        ),
        lowland=0.6,
        children={"ria": 0.7, "headland-and-bay": 0.3},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.3,
            Margin.RIFTED: 1.2,
            Margin.SHELF: 0.5,
        },
        cold=((-25.0, 0.0), (-19.0, 0.5), (-10.0, 1.0), (0.0, 0.6), (7.0, 0.3)),
        relief=((40.0, 0.2), (200.0, 1.0), (800.0, 0.5)),
        concordance=((0.4, 1.0), (0.8, 0.3)),
    ),
    Coast(
        key="dalmatian",
        name="Dalmatian coast",
        about="Folded ridges running along the coast, drowned: long narrow islands and inlets parallel to the shore, separated by straight sounds.",
        teachers="Zadar and Dugi Otok, Croatia (OSM coastline, 50 km); Croatian coast (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, DROWNED, PLUNGING_FOLDS, LONGSHORE_DRIFT),
            CoastalSystemStyle(SOUND_ISLAND, TECTONIC_HIGH),
        ),
        character=coastal(
            Roughness(
                amplitude=measured(0.5024, 0.7968, 1.2616, 1.5866, 0.0134, 0.0079, 0.0061),
                cusp=level(0.2),
                patchiness=level(0.3),
                grain=level(6.0),
            ),
            Bodies(
                rate=measured(0.0236, 0.0389, 0.0554, 0.0546, 0.0421, 0.0824, 0.1359),
                members=level(3.0),
                offset=ONE,
                spread=ONE,
                elongation=level(4.5),
                grain=level(0.95),
            ),
            inlets=Motif(
                rate=measured(0.0867, 0.1601, 0.2456, 0.2452, 0.03, 0.03, 0.03),
                aspect=level(3.0),
                spread=level(0.4),
                taper=level(0.6),
                wander=level(0.05),
                grain=level(0.95),
            ),
            capes=Motif(
                rate=measured(1.1668, 0.2917, 0.0606, 0.0222, 0.3307, 0.3307, 0.3307),
                aspect=level(3.5),
                spread=level(0.4),
                taper=level(0.4),
                wander=level(0.05),
                grain=level(0.95),
            ),
        ),
        lowland=0.5,
        children={"dalmatian": 0.7, "headland-and-bay": 0.3},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.0,
            Margin.RIFTED: 0.5,
            Margin.SHELF: 0.3,
        },
        cold=((-25.0, 0.1), (-15.0, 1.0)),
        relief=((100.0, 0.3), (400.0, 1.0)),
        concordance=((0.6, 0.0), (0.85, 1.0)),
    ),
    Coast(
        key="headland-and-bay",
        name="Headland and bay coast",
        about="Rock coast worn by waves: sharp headlands of hard rock between rounded bays in softer ground, with stacks and coves.",
        teachers="West Cornwall and Brittany (OSM coastline, 50 km; Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, EQUILIBRIUM, DENDRITIC, WAVE_SCOUR),
            CoastalSystemStyle(BOTTLENECK_BAY, TECTONIC_HIGH),
        ),
        character=coastal(
            Roughness(
                amplitude=measured(0.0146, 0.0095, 0.0057, 0.0042, 0.0897, 0.1284, 0.1649),
                cusp=level(0.85),
                skew=level(0.2),
                patchiness=level(0.4),
                grain=ONE,
            ),
            Bodies(
                rate=measured(0.2515, 0.0045, 0.0002, 0.0, 0.0601, 0.1633, 0.2693),
                members=level(2.0),
                offset=level(0.5),
                spread=level(0.6),
                elongation=level(1.5),
                parallel=level(0.2),
            ),
            inlets=Motif(
                rate=measured(0.0935, 0.1669, 0.3176, 0.4077, 0.0709, 0.3176, 0.6723),
                aspect=level(0.6),
                spread=level(0.3),
                taper=level(0.9),
                wander=level(0.1),
            ),
            capes=Motif(
                rate=measured(0.0603, 0.0408, 0.0255, 0.0198, 0.12, 0.12, 0.12),
                aspect=level(0.9),
                spread=level(0.4),
                taper=level(0.3),
                wander=level(0.2),
            ),
        ),
        lowland=0.5,
        children={
            "headland-and-bay": 0.5,
            "ria": 0.15,
            "dalmatian": 0.15,
            "cliffed": 0.1,
            "barrier-and-lagoon": 0.1,
        },
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        cold=((-32.0, 0.4), (-19.0, 1.0)),
        relief=((30.0, 0.2), (150.0, 1.0)),
    ),
    Coast(
        key="cliffed",
        name="Cliffed coast",
        about="A rising coast meeting deep water: a long, nearly straight line of cliffs with few bays, small pocket coves, stacks and raised terraces.",
        teachers="Big Sur, central California (OSM coastline, 50 km); central California (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(TABLELAND, EMERGENT, KARST_FRACTURED, WAVE_SCOUR),
            CoastalSystemStyle(KEY_ARC, TECTONIC_HIGH),
        ),
        character=coastal(
            Roughness(
                amplitude=measured(0.0289, 0.0422, 0.0668, 0.0921, 0.0033, 0.0036, 0.0036),
                cusp=level(0.7),
                skew=level(0.3),
                patchiness=level(0.3),
                grain=ONE,
            ),
            Bodies(
                rate=measured(0.0561, 0.0011, 0.0003, 0.0002, 0.0396, 0.138, 0.2579),
                members=level(2.0),
                offset=level(1.5),
                spread=ONE,
                elongation=level(1.8),
                parallel=level(0.4),
            ),
            inlets=Motif(
                rate=measured(0.015, 0.0069, 0.0045, 0.0045, 0.01, 0.01, 0.01),
                aspect=level(0.5),
                spread=level(0.3),
                taper=level(0.9),
                wander=level(0.1),
            ),
            capes=Motif(
                rate=measured(0.0428, 0.0119, 0.0047, 0.0037, 0.0165, 0.0061, 0.0037),
                aspect=level(0.6),
                spread=level(0.3),
                taper=level(0.3),
                wander=level(0.1),
            ),
        ),
        lowland=0.15,
        children={"cliffed": 0.7, "headland-and-bay": 0.3},
        margin={
            Margin.CONTINENTAL: 0.8,
            Margin.OCEANIC: 0.8,
            Margin.RIFTED: 1.5,
            Margin.SHELF: 0.2,
        },
        cold=((-25.0, 0.1), (-15.0, 1.0)),
        relief=((200.0, 0.0), (600.0, 0.6), (1200.0, 1.0)),
    ),
    Coast(
        key="barrier-and-lagoon",
        name="Barrier and lagoon coast",
        about="Low sandy coast fronted by long thin barrier islands parallel to the shore, with tidal inlets between them and lagoons behind.",
        teachers="Outer Banks at Cape Hatteras (OSM coastline, 50 km); Carolinas (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(PLAIN, EQUILIBRIUM, DENDRITIC, LONGSHORE_DRIFT),
            CoastalSystemStyle(SOUND_ISLAND, CARBONATE_PLAIN),
        ),
        character=coastal(
            Roughness(
                amplitude=((200.0, 0.02), (20000.0, 0.03), (200000.0, 0.05)),
                patchiness=level(0.3),
                grain=ONE,
            ),
            Bodies(
                rate=((1000.0, 0.05), (8000.0, 0.4), (40000.0, 0.1)),
                members=level(4.0),
                offset=((1000.0, 1.0), (10000.0, 0.2)),
                spread=level(1.3),
                elongation=((1000.0, 3.0), (10000.0, 10.0)),
                parallel=ONE,
            ),
            inlets=Motif(
                rate=((500.0, 0.03), (5000.0, 0.02)),
                aspect=level(0.8),
                spread=level(0.5),
                taper=level(0.6),
                wander=level(0.3),
                lean=level(0.2),
            ),
            capes=Motif(taper=level(0.5)),
        ),
        lowland=3.0,
        children={"headland-and-bay": 0.2, "barrier-and-lagoon": 0.8},
        margin={
            Margin.CONTINENTAL: 0.6,
            Margin.OCEANIC: 0.2,
            Margin.RIFTED: 1.2,
            Margin.SHELF: 0.6,
        },
        cold=((-39.0, 0.05), (-30.0, 0.2), (-19.0, 0.9), (1.0, 1.0), (7.0, 0.5)),
        relief=((10.0, 1.0), (80.0, 0.6), (250.0, 0.1), (600.0, 0.02)),
    ),
    Coast(
        key="reef-fringed",
        name="Reef-fringed coast",
        about="A warm coast ringed by reef: a rim of reef and islets offshore with a lagoon between it and the beach, broken by passes.",
        teachers="Bora Bora, Society Islands (OSM coastline, 50 km); Society Islands (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(PLAIN, ESTUARINE, KARST_FRACTURED, BIOGENIC_REEF),
            CoastalSystemStyle(KEY_ARC, CARBONATE_PLAIN),
        ),
        character=coastal(
            Roughness(
                amplitude=((200.0, 0.05), (5000.0, 0.04), (100000.0, 0.03)),
                cusp=level(0.3),
                patchiness=level(0.4),
                grain=ONE,
            ),
            Bodies(
                rate=measured(0.0362, 0.006, 0.0003, 0.0001, 0.0951, 0.0212, 0.01),
                members=level(8.0),
                offset=((300.0, 3.0), (3000.0, 0.8)),
                spread=level(1.5),
                elongation=((300.0, 2.0), (3000.0, 6.0)),
                parallel=ONE,
            ),
            inlets=Motif(
                rate=measured(0.0044, 0.0056, 0.0085, 0.011, 0.02, 0.02, 0.02),
                aspect=level(0.8),
                spread=level(0.4),
                taper=level(0.7),
                wander=level(0.2),
            ),
            capes=Motif(
                rate=measured(0.0042, 0.0012, 0.0004, 0.0002, 0.009, 0.009, 0.009),
                aspect=level(0.8),
                spread=level(0.4),
                taper=level(0.4),
                wander=level(0.2),
            ),
        ),
        lowland=1.5,
        children={"reef-fringed": 0.8, "barrier-and-lagoon": 0.2},
        margin={
            Margin.CONTINENTAL: 0.3,
            Margin.OCEANIC: 3.0,
            Margin.RIFTED: 0.3,
            Margin.SHELF: 0.6,
        },
        cold=((-8.0, 0.0), (-2.0, 1.0)),
    ),
    WonderCoast(
        key="steam-fractured",
        name="Steam-fractured coast",
        about="Where Fire's heat meets Pressure's sea the rock steams apart along two or three families of fractures: an angular coast of straight-walled channels and bays, shattered into archipelagos of blocks.",
        teachers="Synthetic: a margin cut along three fracture families at every length into channels, angular bays and blocks (shape_forms teach); see docs/shape-profiles.md",
        character=coastal(
            Roughness(
                amplitude=measured(1.3737, 0.7949, 0.4589, 0.3483, 0.6339, 1.2831, 1.8669),
                cusp=level(0.5),
                patchiness=level(0.5),
                grain=ONE,
                facet=level(0.85),
                facets=(0.0, 1.1, 2.2),
            ),
            Bodies(
                rate=measured(1.3279, 0.2445, 0.0397, 0.0138, 0.2901, 0.0675, 0.0409),
                members=level(6.0),
                offset=level(0.6),
                spread=level(1.5),
                elongation=level(1.4),
                grain=level(0.9),
            ),
            inlets=Motif(
                rate=measured(0.4489, 0.6774, 0.9415, 1.0063, 0.0597, 0.05, 0.05),
                aspect=level(3.0),
                spread=level(0.5),
                taper=level(0.9),
                grain=level(0.9),
            ),
            capes=Motif(
                rate=measured(0.0337, 0.0499, 0.0683, 0.073, 0.0215, 0.018, 0.018),
                aspect=level(1.2),
                spread=level(0.4),
                taper=level(0.9),
                grain=level(0.9),
            ),
        ),
        lowland=0.5,
        children={"steam-fractured": 0.8, "cliffed": 0.2},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        wonder=STEAM,
    ),
    WonderCoast(
        key="breached",
        name="Breached coast",
        about="Where Aurora's ice meets Pressure's sea, bowls are punched through the margin: rounded enclosed seas joined to the ocean and to each other by narrow throats, their seaward rims left as arcs of islets.",
        teachers="Synthetic: a margin punched by chains of round bowls at every length, joined by throats, their seaward rims left as islets (shape_forms teach); see docs/shape-profiles.md",
        character=coastal(
            Roughness(
                amplitude=measured(0.1468, 0.054, 0.0199, 0.012, 0.0312, 0.0514, 0.0659),
                patchiness=level(0.3),
                grain=ONE,
            ),
            Bodies(
                rate=measured(0.0367, 0.0268, 0.0173, 0.0131, 0.0113, 0.0047, 0.0037),
                members=level(5.0),
                offset=level(0.8),
                spread=level(2.0),
                elongation=level(3.0),
                parallel=ONE,
            ),
            inlets=Motif(
                rate=measured(0.0467, 0.1234, 0.2368, 0.2713, 0.0177, 0.0162, 0.0162),
                aspect=level(1.3),
                spread=level(0.3),
                taper=level(3.0),
                wander=level(0.2),
            ),
            capes=Motif(
                rate=measured(0.0734, 0.027, 0.0099, 0.006, 0.033, 0.0121, 0.0074),
                aspect=level(0.8),
                spread=level(0.3),
                taper=level(0.5),
                wander=level(0.2),
            ),
        ),
        lowland=0.4,
        children={"breached": 0.8, "headland-and-bay": 0.2},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        wonder=BREACH,
    ),
    WonderCoast(
        key="crystalline",
        name="Crystalline coast",
        about="Where Aurora's charged ice rests on the shore the rock grows and splits as crystal: a faceted coast whose bays and capes repeat two cleavage angles at every length, with prismatic headlands and needle islets along the cleavage.",
        teachers="Synthetic: a margin built and cut by prisms along two cleavage bearings at every length (shape_forms teach); see docs/shape-profiles.md",
        character=coastal(
            Roughness(
                amplitude=measured(0.5798, 0.5577, 0.5356, 0.5245, 0.5135, 0.4953, 0.4953),
                cusp=level(0.3),
                patchiness=level(0.3),
                grain=ONE,
                facet=ONE,
                facets=CRYSTAL_CLEAVAGE,
            ),
            Bodies(
                rate=measured(0.0792, 0.036, 0.0144, 0.0082, 0.0704, 0.0445, 0.0445),
                members=level(3.0),
                offset=level(0.8),
                spread=level(1.5),
                elongation=level(6.0),
                grain=ONE,
            ),
            inlets=Motif(
                rate=measured(0.5151, 0.8492, 1.2573, 1.3438, 0.0797, 0.0668, 0.0668),
                aspect=level(0.9),
                spread=level(0.3),
                taper=level(0.6),
                grain=ONE,
            ),
            capes=Motif(
                rate=measured(0.0623, 0.1027, 0.1521, 0.1625, 0.3037, 0.1543, 0.1202),
                aspect=level(2.5),
                spread=level(0.3),
                taper=level(0.3),
                grain=ONE,
            ),
        ),
        lowland=0.3,
        children={"crystalline": 0.8, "cliffed": 0.2},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        wonder=CRYSTAL,
    ),
)
BY_KEY = {item.key: item for item in COASTS}
