"""Calibrated coast profiles and the conditional mix of finer reaches."""

from dataclasses import dataclass, field, replace
from enum import StrEnum
from typing import Annotated, override

from atlas.generation.copperhead.shapes import (
    CRYSTAL_CLEAVAGE,
    ONE,
    Bodies,
    BySize,
    Character,
    Facet,
    Motif,
    Roughness,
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
from .kinds import CoastKind
from .preferences import Cold, Concordance, Relief
from .selection import BEHAVIOUR, Entry
from .tectonics import Margin

type Construction = CoastStyle4D | CoastalSystemStyle


# Only ice cuts these shores, so the air has to have been cold enough to keep it.
GLACIAL_COLD = Cold(frozen=1.0, icy=0.4, cool=0.0)


def coastal(roughness: Roughness, bodies: Bodies, *, inlets: Motif, capes: Motif) -> Character:
    """Every coast varies by the same spread and couples its features equally strongly."""
    return Character(roughness, bodies, 0.3, 0.6, inlets, capes)


class Wonder(StrEnum):
    """What magic does to a shore where two systems meet."""

    STEAM = "steam"
    BREACH = "breach"
    CRYSTAL = "crystal"


@dataclass(frozen=True)
class Wonders:
    """How strongly each wonder works on a shore, from 0 to 1."""

    steam: float = 0.0
    """Fire meeting Pressure's sea."""
    breach: float = 0.0
    """Aurora meeting Pressure's sea."""
    crystal: float = 0.0
    """Aurora growing crystal in the rock."""

    def strength(self, wonder: Wonder) -> float:
        return {
            Wonder.STEAM: self.steam,
            Wonder.BREACH: self.breach,
            Wonder.CRYSTAL: self.crystal,
        }[wonder]

    @property
    def strongest(self) -> float:
        return max(self.steam, self.breach, self.crystal)

    def joined(self, other: "Wonders") -> "Wonders":
        """Each wonder as strong as it is at either of two places."""
        return Wonders(
            max(self.steam, other.steam),
            max(self.breach, other.breach),
            max(self.crystal, other.crystal),
        )


@dataclass(frozen=True)
class Causes:
    """What is known where a stretch of coast is drawn."""

    cold_c: float | None
    """Sea-level air in the world's last great cold, where the map lies on a globe."""
    margin: Margin
    parent: CoastKind | None = None
    """The kind of the coarser stretch which this one refines."""
    relief_m: float | None = None
    """Height of the ground close behind the shore."""
    concordance: float | None = None
    """How closely the grain of the rock runs along the shore, from 0 to 1."""
    grain_rad: float | None = None
    """Bearing of the grain of the rock. It turns the outline and favours no kind."""
    wonders: Wonders = Wonders()


TYPICAL = Causes(cold_c=-23.0, margin=Margin.CONTINENTAL, relief_m=300.0, concordance=0.5)


@dataclass(frozen=True)
class Development:
    terrain: CoastStyle4D | None = None
    system: CoastalSystemStyle | None = None

    def __call__(self, g: Causes, fragmentation: float, roll: float) -> Construction | None:
        """Break up a suitable reach with a coupled system, or develop its margin."""
        if self.system is not None and roll < fragmentation:
            if g.cold_c is not None and roll < fragmentation * GLACIAL_COLD.value_at(g.cold_c):
                return replace(self.system, margin=GLACIAL_HILLY)
            return self.system
        return self.terrain


@dataclass(frozen=True)
class Coast(Entry):
    key: CoastKind
    teachers: str
    """The shores its outline was measured from."""
    lowland: float
    """How far low ground reaches inland, as a multiple of a plain shore's."""
    character: Character
    children: dict[CoastKind, float]
    """The kinds its finer stretches take, by weight."""
    margin: dict[Margin, float]
    """How each margin favours it, by weight."""
    cold: Cold = field(default_factory=Cold)
    relief: Relief = field(default_factory=Relief)
    concordance: Concordance = field(default_factory=Concordance)
    glacial: bool = False
    """Whether only ice cuts it."""
    construction: Annotated[Development, BEHAVIOUR] = Development()

    def weight(self, g: Causes) -> float:
        """Ordinary coasts inherit from their parent reach and give way to any wonder."""
        parent = BY_KEY[g.parent].children.get(self.key, 0.0) if g.parent else 1.0
        return self.suitability(g) * parent * (1.0 - g.wonders.strongest)

    def suitability(self, g: Causes) -> float:
        if self.glacial and g.cold_c is None:
            return 0.0
        if self.concordance.stated and g.concordance is None:
            return 0.0
        return (
            self.cold.value_at(g.cold_c)
            * self.margin[g.margin]
            * self.relief.value_at(g.relief_m)
            * self.concordance.value_at(g.concordance)
        )


@dataclass(frozen=True)
class WonderCoast(Coast):
    """A coast which only its own wonder makes, whatever reach it interrupts."""

    wonder: Wonder = field(kw_only=True)
    """The wonder which makes it."""

    @override
    def weight(self, g: Causes) -> float:
        return self.suitability(g) * g.wonders.strength(self.wonder)


COASTS: tuple[Coast, ...] = (
    Coast(
        key=CoastKind.FJORD,
        name="Fjord coast",
        about="Ice-carved troughs drowned by the sea: long, narrow, steep-sided inlets with side branches, skerries off their mouths, and few beaches.",
        teachers="Western Norway at Sognefjord (OSM coastline, 50 km); Norwegian coast (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(MOUNTAINOUS, DROWNED, GLACIAL_STRANDFLAT, WAVE_SCOUR),
            CoastalSystemStyle(BOTTLENECK_BAY, GLACIAL_HILLY),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.2147, 0.478, 1.2144, 2.2562), far=(0.196, 0.1387, 0.108)
                ),
                cusp=0.3,
                patchiness=0.5,
                grain=1.5,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.5592, 0.0287, 0.0012, 0.0002), far=(0.0055, 0.0148, 0.0244)
                ),
                members=3.0,
                offset=BySize.steady(0.6),
                spread=1.2,
                elongation=BySize.steady(1.8),
                parallel=0.3,
                grain=0.3,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.1133, 0.2286, 0.3769, 0.4522), far=(0.067, 0.06, 0.06)
                ),
                aspect=BySize.across(fine=1.5, middling=3.0, broad=5.0),
                spread=0.4,
                taper=0.55,
                wander=0.15,
                lean=0.4,
                grain=0.5,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.1198, 0.113, 0.0942, 0.121), far=(0.0156, 0.0257, 0.033)
                ),
                aspect=BySize.steady(1.5),
                spread=0.4,
                taper=0.4,
                wander=0.2,
                lean=0.2,
                grain=0.3,
            ),
        ),
        lowland=0.25,
        children={CoastKind.FJORD: 0.6, CoastKind.SKERRY: 0.25, CoastKind.HEADLAND: 0.15},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.3,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 0.5,
        },
        glacial=True,
        cold=GLACIAL_COLD,
        relief=Relief(low=0.05, hilly=0.5, high=1.0),
    ),
    Coast(
        key=CoastKind.SKERRY,
        name="Skerry coast",
        about="A low platform scoured by ice and risen from the sea, its edge broken into a belt of thousands of rocky islets and crossing channels.",
        teachers="Stockholm outer archipelago (OSM coastline, 50 km); Bohuslän to Stockholm (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, DROWNED, GLACIAL_STRANDFLAT, WAVE_SCOUR),
            CoastalSystemStyle(KEY_ARC, GLACIAL_HILLY),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.1002, 0.143, 0.1984, 0.2296), far=(0.0445, 0.0456, 0.0516)
                ),
                cusp=0.5,
                patchiness=0.6,
                grain=1.2,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.8858, 0.0668, 0.0028, 0.0007), far=(0.0479, 0.0734, 0.121)
                ),
                members=6.0,
                offset=BySize.across(fine=2.0, middling=1.0),
                spread=2.5,
                elongation=BySize.steady(1.7),
                parallel=0.2,
                grain=0.3,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.1931, 0.0983, 0.03, 0.03), far=(0.0405, 0.1101, 0.1815)
                ),
                aspect=BySize.steady(1.4),
                spread=0.5,
                taper=0.5,
                wander=0.5,
                lean=0.3,
                grain=0.2,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.0766, 0.0501, 0.0196, 0.0222), far=(0.0971, 0.0459, 0.0315)
                ),
                aspect=BySize.steady(1.2),
                spread=0.5,
                taper=0.4,
                wander=0.5,
                lean=0.3,
                grain=0.2,
            ),
        ),
        lowland=2.0,
        children={CoastKind.SKERRY: 0.75, CoastKind.FJORD: 0.25},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.2,
            Margin.RIFTED: 0.6,
            Margin.SHELF: 1.5,
        },
        glacial=True,
        cold=GLACIAL_COLD,
        relief=Relief(flat=1.0, low=0.9, hilly=0.33, high=0.05),
    ),
    Coast(
        key=CoastKind.RIA,
        name="Ria coast",
        about="River valleys drowned by a rising sea, never glaciated: funnel-shaped inlets that branch like the drainage they were, between ridges whose drowned hilltops stand as islands.",
        teachers="Rías de Arousa and Pontevedra, Galicia (OSM coastline, 50 km); Galicia (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, ESTUARINE, DENDRITIC, MACROTIDAL),
            CoastalSystemStyle(BOTTLENECK_BAY, CARBONATE_PLAIN),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.0943, 0.0857, 0.0769, 0.0722), far=(0.0676, 0.06, 0.06)
                ),
                cusp=0.4,
                patchiness=0.4,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.surveyed(near=(0.0761, 0.0027, 0.0, 0.0), far=(0.0045, 0.0045, 0.0045)),
                members=2.0,
                offset=BySize.steady(1.2),
                spread=1.0,
                elongation=BySize.steady(1.6),
                parallel=0.3,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.0221, 0.0157, 0.0079, 0.0047), far=(0.0659, 0.0857, 0.1101)
                ),
                aspect=BySize.across(fine=1.2, middling=2.5, broad=3.0),
                spread=0.5,
                taper=0.85,
                wander=0.35,
                lean=0.1,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.1632, 0.123, 0.1113, 0.1113), far=(0.0642, 0.0389, 0.0303)
                ),
                spread=0.4,
                taper=0.4,
                wander=0.3,
            ),
        ),
        lowland=0.6,
        children={CoastKind.RIA: 0.7, CoastKind.HEADLAND: 0.3},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.3,
            Margin.RIFTED: 1.2,
            Margin.SHELF: 0.5,
        },
        cold=Cold(frozen=0.0, icy=0.5, cool=0.89, mild=0.51, warm=0.3),
        relief=Relief(flat=0.2, low=0.5, hilly=0.83, high=0.5),
        concordance=Concordance(across=1.0, oblique=0.65, along=0.3),
    ),
    Coast(
        key=CoastKind.DALMATIAN,
        name="Dalmatian coast",
        about="Folded ridges running along the coast, drowned: long narrow islands and inlets parallel to the shore, separated by straight sounds.",
        teachers="Zadar and Dugi Otok, Croatia (OSM coastline, 50 km); Croatian coast (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, DROWNED, PLUNGING_FOLDS, LONGSHORE_DRIFT),
            CoastalSystemStyle(SOUND_ISLAND, TECTONIC_HIGH),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.5024, 0.7968, 1.2616, 1.5866), far=(0.0134, 0.0079, 0.0061)
                ),
                cusp=0.2,
                patchiness=0.3,
                grain=6.0,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.0236, 0.0389, 0.0554, 0.0546), far=(0.0421, 0.0824, 0.1359)
                ),
                members=3.0,
                offset=ONE,
                spread=1.0,
                elongation=BySize.steady(4.5),
                grain=0.95,
            ),
            inlets=Motif(
                rate=BySize.surveyed(near=(0.0867, 0.1601, 0.2456, 0.2452), far=(0.03, 0.03, 0.03)),
                aspect=BySize.steady(3.0),
                spread=0.4,
                taper=0.6,
                wander=0.05,
                grain=0.95,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(1.1668, 0.2917, 0.0606, 0.0222), far=(0.3307, 0.3307, 0.3307)
                ),
                aspect=BySize.steady(3.5),
                spread=0.4,
                taper=0.4,
                wander=0.05,
                grain=0.95,
            ),
        ),
        lowland=0.5,
        children={CoastKind.DALMATIAN: 0.7, CoastKind.HEADLAND: 0.3},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 0.0,
            Margin.RIFTED: 0.5,
            Margin.SHELF: 0.3,
        },
        cold=Cold(frozen=0.1, icy=0.64, cool=1.0),
        relief=Relief(low=0.3, hilly=1.0),
        concordance=Concordance(oblique=0.0, along=1.0),
    ),
    Coast(
        key=CoastKind.HEADLAND,
        name="Headland and bay coast",
        about="Rock coast worn by waves: sharp headlands of hard rock between rounded bays in softer ground, with stacks and coves.",
        teachers="West Cornwall and Brittany (OSM coastline, 50 km; Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(HILLY, EQUILIBRIUM, DENDRITIC, WAVE_SCOUR),
            CoastalSystemStyle(BOTTLENECK_BAY, TECTONIC_HIGH),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.0146, 0.0095, 0.0057, 0.0042), far=(0.0897, 0.1284, 0.1649)
                ),
                cusp=0.85,
                skew=0.2,
                patchiness=0.4,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.2515, 0.0045, 0.0002, 0.0), far=(0.0601, 0.1633, 0.2693)
                ),
                members=2.0,
                offset=BySize.steady(0.5),
                spread=0.6,
                elongation=BySize.steady(1.5),
                parallel=0.2,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.0935, 0.1669, 0.3176, 0.4077), far=(0.0709, 0.3176, 0.6723)
                ),
                aspect=BySize.steady(0.6),
                spread=0.3,
                taper=0.9,
                wander=0.1,
            ),
            capes=Motif(
                rate=BySize.surveyed(near=(0.0603, 0.0408, 0.0255, 0.0198), far=(0.12, 0.12, 0.12)),
                aspect=BySize.steady(0.9),
                spread=0.4,
                taper=0.3,
                wander=0.2,
            ),
        ),
        lowland=0.5,
        children={
            CoastKind.HEADLAND: 0.5,
            CoastKind.RIA: 0.15,
            CoastKind.DALMATIAN: 0.15,
            CoastKind.CLIFFED: 0.1,
            CoastKind.BARRIER: 0.1,
        },
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        cold=Cold(frozen=0.72, icy=1.0),
        relief=Relief(flat=0.2, low=0.67, hilly=1.0),
    ),
    Coast(
        key=CoastKind.CLIFFED,
        name="Cliffed coast",
        about="A rising coast meeting deep water: a long, nearly straight line of cliffs with few bays, small pocket coves, stacks and raised terraces.",
        teachers="Big Sur, central California (OSM coastline, 50 km); central California (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(TABLELAND, EMERGENT, KARST_FRACTURED, WAVE_SCOUR),
            CoastalSystemStyle(KEY_ARC, TECTONIC_HIGH),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.0289, 0.0422, 0.0668, 0.0921), far=(0.0033, 0.0036, 0.0036)
                ),
                cusp=0.7,
                skew=0.3,
                patchiness=0.3,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.0561, 0.0011, 0.0003, 0.0002), far=(0.0396, 0.138, 0.2579)
                ),
                members=2.0,
                offset=BySize.steady(1.5),
                spread=1.0,
                elongation=BySize.steady(1.8),
                parallel=0.4,
            ),
            inlets=Motif(
                rate=BySize.surveyed(near=(0.015, 0.0069, 0.0045, 0.0045), far=(0.01, 0.01, 0.01)),
                aspect=BySize.steady(0.5),
                spread=0.3,
                taper=0.9,
                wander=0.1,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.0428, 0.0119, 0.0047, 0.0037), far=(0.0165, 0.0061, 0.0037)
                ),
                aspect=BySize.steady(0.6),
                spread=0.3,
                taper=0.3,
                wander=0.1,
            ),
        ),
        lowland=0.15,
        children={CoastKind.CLIFFED: 0.7, CoastKind.HEADLAND: 0.3},
        margin={
            Margin.CONTINENTAL: 0.8,
            Margin.OCEANIC: 0.8,
            Margin.RIFTED: 1.5,
            Margin.SHELF: 0.2,
        },
        cold=Cold(frozen=0.1, icy=0.64, cool=1.0),
        relief=Relief(low=0.0, hilly=0.3, high=0.87, alpine=1.0),
    ),
    Coast(
        key=CoastKind.BARRIER,
        name="Barrier and lagoon coast",
        about="Low sandy coast fronted by long thin barrier islands parallel to the shore, with tidal inlets between them and lagoons behind.",
        teachers="Outer Banks at Cape Hatteras (OSM coastline, 50 km); Carolinas (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(PLAIN, EQUILIBRIUM, DENDRITIC, LONGSHORE_DRIFT),
            CoastalSystemStyle(SOUND_ISLAND, CARBONATE_PLAIN),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.across(fine=0.02, broad=0.03, grand=0.05),
                patchiness=0.3,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.across(fine=0.05, middling=0.25, broad=0.35, grand=0.1),
                members=4.0,
                offset=BySize.across(middling=1.0, broad=0.2),
                spread=1.3,
                elongation=BySize.across(middling=3.0, broad=10.0),
                parallel=1.0,
            ),
            inlets=Motif(
                rate=BySize.across(fine=0.03, middling=0.02),
                aspect=BySize.steady(0.8),
                spread=0.5,
                taper=0.6,
                wander=0.3,
                lean=0.2,
            ),
            capes=Motif(taper=0.5),
        ),
        lowland=3.0,
        children={CoastKind.HEADLAND: 0.2, CoastKind.BARRIER: 0.8},
        margin={
            Margin.CONTINENTAL: 0.6,
            Margin.OCEANIC: 0.2,
            Margin.RIFTED: 1.2,
            Margin.SHELF: 0.6,
        },
        cold=Cold(frozen=0.52, icy=0.9, cool=0.94, mild=0.92, warm=0.5),
        relief=Relief(flat=0.94, low=0.54, hilly=0.07, high=0.02),
    ),
    Coast(
        key=CoastKind.REEF,
        name="Reef-fringed coast",
        about="A warm coast ringed by reef: a rim of reef and islets offshore with a lagoon between it and the beach, broken by passes.",
        teachers="Bora Bora, Society Islands (OSM coastline, 50 km); Society Islands (Natural Earth 10 m land); see docs/shape-profiles.md",
        construction=Development(
            CoastStyle4D(PLAIN, ESTUARINE, KARST_FRACTURED, BIOGENIC_REEF),
            CoastalSystemStyle(KEY_ARC, CARBONATE_PLAIN),
        ),
        character=coastal(
            Roughness(
                amplitude=BySize.across(fine=0.05, middling=0.04, grand=0.03),
                cusp=0.3,
                patchiness=0.4,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.0362, 0.006, 0.0003, 0.0001), far=(0.0951, 0.0212, 0.01)
                ),
                members=8.0,
                offset=BySize.across(fine=3.0, middling=0.8),
                spread=1.5,
                elongation=BySize.across(fine=2.0, middling=6.0),
                parallel=1.0,
            ),
            inlets=Motif(
                rate=BySize.surveyed(near=(0.0044, 0.0056, 0.0085, 0.011), far=(0.02, 0.02, 0.02)),
                aspect=BySize.steady(0.8),
                spread=0.4,
                taper=0.7,
                wander=0.2,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.0042, 0.0012, 0.0004, 0.0002), far=(0.009, 0.009, 0.009)
                ),
                aspect=BySize.steady(0.8),
                spread=0.4,
                taper=0.4,
                wander=0.2,
            ),
        ),
        lowland=1.5,
        children={CoastKind.REEF: 0.8, CoastKind.BARRIER: 0.2},
        margin={
            Margin.CONTINENTAL: 0.3,
            Margin.OCEANIC: 3.0,
            Margin.RIFTED: 0.3,
            Margin.SHELF: 0.6,
        },
        cold=Cold(cool=0.0, mild=1.0),
    ),
    WonderCoast(
        key=CoastKind.STEAM,
        name="Steam-fractured coast",
        about="Where Fire's heat meets Pressure's sea the rock steams apart along two or three families of fractures: an angular coast of straight-walled channels and bays, shattered into archipelagos of blocks.",
        teachers="Synthetic: a margin cut along three fracture families at every length into channels, angular bays and blocks (shape_forms teach); see docs/shape-profiles.md",
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(1.3737, 0.7949, 0.4589, 0.3483), far=(0.6339, 1.2831, 1.8669)
                ),
                cusp=0.5,
                patchiness=0.5,
                grain=1.0,
                facet=BySize.steady(0.85),
                facets=(
                    Facet(0.0),
                    Facet(1.1),
                    Facet(2.2),
                ),
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(1.3279, 0.2445, 0.0397, 0.0138), far=(0.2901, 0.0675, 0.0409)
                ),
                members=6.0,
                offset=BySize.steady(0.6),
                spread=1.5,
                elongation=BySize.steady(1.4),
                grain=0.9,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.4489, 0.6774, 0.9415, 1.0063), far=(0.0597, 0.05, 0.05)
                ),
                aspect=BySize.steady(3.0),
                spread=0.5,
                taper=0.9,
                grain=0.9,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.0337, 0.0499, 0.0683, 0.073), far=(0.0215, 0.018, 0.018)
                ),
                aspect=BySize.steady(1.2),
                spread=0.4,
                taper=0.9,
                grain=0.9,
            ),
        ),
        lowland=0.5,
        children={CoastKind.STEAM: 0.8, CoastKind.CLIFFED: 0.2},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        wonder=Wonder.STEAM,
    ),
    WonderCoast(
        key=CoastKind.BREACHED,
        name="Breached coast",
        about="Where Aurora's ice meets Pressure's sea, bowls are punched through the margin: rounded enclosed seas joined to the ocean and to each other by narrow throats, their seaward rims left as arcs of islets.",
        teachers="Synthetic: a margin punched by chains of round bowls at every length, joined by throats, their seaward rims left as islets (shape_forms teach); see docs/shape-profiles.md",
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.1468, 0.054, 0.0199, 0.012), far=(0.0312, 0.0514, 0.0659)
                ),
                patchiness=0.3,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.0367, 0.0268, 0.0173, 0.0131), far=(0.0113, 0.0047, 0.0037)
                ),
                members=5.0,
                offset=BySize.steady(0.8),
                spread=2.0,
                elongation=BySize.steady(3.0),
                parallel=1.0,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.0467, 0.1234, 0.2368, 0.2713), far=(0.0177, 0.0162, 0.0162)
                ),
                aspect=BySize.steady(1.3),
                spread=0.3,
                taper=3.0,
                wander=0.2,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.0734, 0.027, 0.0099, 0.006), far=(0.033, 0.0121, 0.0074)
                ),
                aspect=BySize.steady(0.8),
                spread=0.3,
                taper=0.5,
                wander=0.2,
            ),
        ),
        lowland=0.4,
        children={CoastKind.BREACHED: 0.8, CoastKind.HEADLAND: 0.2},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        wonder=Wonder.BREACH,
    ),
    WonderCoast(
        key=CoastKind.CRYSTALLINE,
        name="Crystalline coast",
        about="Where Aurora's charged ice rests on the shore the rock grows and splits as crystal: a faceted coast whose bays and capes repeat two cleavage angles at every length, with prismatic headlands and needle islets along the cleavage.",
        teachers="Synthetic: a margin built and cut by prisms along two cleavage bearings at every length (shape_forms teach); see docs/shape-profiles.md",
        character=coastal(
            Roughness(
                amplitude=BySize.surveyed(
                    near=(0.5798, 0.5577, 0.5356, 0.5245), far=(0.5135, 0.4953, 0.4953)
                ),
                cusp=0.3,
                patchiness=0.3,
                grain=1.0,
                facet=ONE,
                facets=CRYSTAL_CLEAVAGE,
            ),
            Bodies(
                rate=BySize.surveyed(
                    near=(0.0792, 0.036, 0.0144, 0.0082), far=(0.0704, 0.0445, 0.0445)
                ),
                members=3.0,
                offset=BySize.steady(0.8),
                spread=1.5,
                elongation=BySize.steady(6.0),
                grain=1.0,
            ),
            inlets=Motif(
                rate=BySize.surveyed(
                    near=(0.5151, 0.8492, 1.2573, 1.3438), far=(0.0797, 0.0668, 0.0668)
                ),
                aspect=BySize.steady(0.9),
                spread=0.3,
                taper=0.6,
                grain=1.0,
            ),
            capes=Motif(
                rate=BySize.surveyed(
                    near=(0.0623, 0.1027, 0.1521, 0.1625), far=(0.3037, 0.1543, 0.1202)
                ),
                aspect=BySize.steady(2.5),
                spread=0.3,
                taper=0.3,
                grain=1.0,
            ),
        ),
        lowland=0.3,
        children={CoastKind.CRYSTALLINE: 0.8, CoastKind.CLIFFED: 0.2},
        margin={
            Margin.CONTINENTAL: 1.0,
            Margin.OCEANIC: 1.0,
            Margin.RIFTED: 1.0,
            Margin.SHELF: 1.0,
        },
        wonder=Wonder.CRYSTAL,
    ),
)
BY_KEY: dict[str, Coast] = {item.key: item for item in COASTS}
