"""How chains follow the shelf, curve away from it or radiate from a point."""

from dataclasses import dataclass, field

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.shapes import (
    ZERO,
    Bodies,
    BySize,
    Character,
    Layout,
    Roughness,
)

from .island_bank import STEPPING_ARC, STRAIT_CLUSTER, Style
from .island_relief import RIDGE_OROGEN, VOLCANIC_CONE
from .preferences import ChainLength, Cold
from .selection import Entry, choose, unit
from .tectonics import Margin


@dataclass(frozen=True)
class Site:
    key: int
    margin: Margin
    cold: float | None
    size: float
    length: float


@dataclass(frozen=True)
class Track:
    """The course of a chain, and how closely it keeps to the shelf edge."""

    reach: float
    bow: XY
    follow: float = 0.0
    standoff: float = 0.0
    closed: bool = False


@dataclass(frozen=True)
class Members:
    """The islands along a track: the size of the first, their spacing and how sizes fall off."""

    head: float
    regularity: float
    sizes: float
    taper: float = 0.0

    def shown(self, size: float, finest: float) -> float:
        """Nothing until the largest island spans two cells, and fully from four."""
        return unit(self.head * size / (2 * finest) - 1)


@dataclass(frozen=True)
class ChainForm(Entry):
    member_form: str
    teachers: str
    character: Character
    track: Track
    members: Members
    margin: dict[Margin, float]
    cold: Cold = field(default_factory=Cold)
    size: ChainLength = field(default_factory=ChainLength)
    satellite_ring: bool = False
    bank: Style | None = None

    @property
    def closed(self) -> bool:
        return self.track.closed

    def weight(self, s: Site, finest: float) -> float:
        return (
            self.margin[s.margin]
            * self.cold.value_at(s.cold)
            * self.size.value_at(s.size)
            * self.members.shown(s.size, finest)
        )

    def to_packed(self, strength: float) -> Layout:
        track, members = self.track, self.members
        return (
            self.character.to_packed(strength),
            track.closed,
            track.bow,
            (track.reach, track.follow, track.standoff, members.head),
            BySize.steady(members.regularity).points,
            BySize.steady(members.sizes).points,
            members.taper,
        )


CHAINS: tuple[ChainForm, ...] = (
    ChainForm(
        key="volcanic-arc",
        name="Volcanic arc",
        about="Volcanoes risen behind a trench where one plate sinks under another: a long, evenly spaced line of islands of much one size, bowed out toward the ocean, standing off the mainland across a back-arc sea.",
        teachers="Lesser Antilles and Kuril Islands (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        member_form="volcanicIsle",
        bank=Style(STEPPING_ARC, 0.5, VOLCANIC_CONE),
        character=Character(
            Roughness(
                BySize.across(middling=0.0066, grand=0.0099),
                patchiness=0.3,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.steady(0.35),
                members=1.2,
                offset=BySize.steady(1.2),
                spread=0.367,
                elongation=BySize.steady(1.941),
                parallel=0.594,
            ),
            spread=0.25,
            coupling=0.5,
        ),
        track=Track(reach=1.6, bow=(0.03, 0.15), standoff=2.5),
        members=Members(head=0.8, regularity=0.325, sizes=1.968),
        margin={Margin.CONTINENTAL: 1.0, Margin.OCEANIC: 0.0, Margin.RIFTED: 0.3},
    ),
    ChainForm(
        key="hotspot-track",
        name="Hotspot track",
        about="Volcanoes a plume raised one after another as the plate moved over it: a nearly straight line, the youngest and largest island at its head, each behind it older, more worn and more sunk.",
        teachers="Hawaiian Islands to Kure and Society Islands (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        member_form="volcanicIsle",
        bank=Style(STEPPING_ARC, 0.5, VOLCANIC_CONE),
        character=Character(
            Roughness(BySize.across(middling=0.0333, grand=0.05), patchiness=0.3, grain=1.0),
            Bodies(
                rate=BySize.steady(1.486),
                members=1.0,
                offset=BySize.steady(0.794),
                spread=1.814,
                elongation=BySize.steady(1.946),
            ),
            spread=0.25,
            coupling=0.5,
        ),
        track=Track(reach=1.0, bow=(0.02, 0.02)),
        members=Members(head=1.0, regularity=0.2, sizes=2.314, taper=-6.5),
        margin={Margin.CONTINENTAL: 0.0, Margin.OCEANIC: 1.0, Margin.RIFTED: 0.0},
    ),
    ChainForm(
        key="barrier-chain",
        name="Barrier chain",
        about="Sand the waves heaped into bars off a low, gently shelving shore: long, thin islands end to end along the coast, a lagoon behind them and narrow tidal inlets between.",
        teachers="West and East Frisian Islands and Outer Banks (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit, the bow and wander left to the shore",
        member_form="outerIslet",
        character=Character(
            Roughness(
                BySize.across(middling=0.012, grand=0.0304),
                patchiness=0.35,
                grain=1.0,
                cusp=0.65,
            ),
            Bodies(
                rate=BySize.steady(0.75),
                members=1.0,
                offset=ZERO,
                spread=0.0,
                elongation=BySize.across(middling=2.4, broad=5.6),
                parallel=0.88,
            ),
            spread=0.22,
            coupling=0.5,
        ),
        track=Track(reach=1.15, bow=(0.03, 0.14), follow=0.78, standoff=0.36),
        members=Members(head=1.0, regularity=0.756, sizes=0.755),
        margin={Margin.CONTINENTAL: 0.65, Margin.OCEANIC: 0.0, Margin.RIFTED: 1.15},
        cold=Cold(frozen=0.1, cool=1.0),
        size=ChainLength(short=0.95, long=0.69, vast=0.35),
    ),
    ChainForm(
        key="atoll-ring",
        name="Atoll ring",
        about="A reef grown up round a sinking volcano in a warm sea until the volcano drowned: a ring of small low islets along the reef, a lagoon within, and passes between them.",
        teachers="Huvadhu and North Malé atolls (OpenStreetMap coastline, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        member_form="outerIslet",
        character=Character(
            Roughness(
                BySize.across(middling=0.0314, grand=0.0627),
                patchiness=0.4,
                grain=1.0,
            ),
            Bodies(
                rate=BySize.steady(0.402),
                members=1.851,
                offset=BySize.steady(0.431),
                spread=0.221,
                elongation=BySize.steady(3.851),
                parallel=0.95,
            ),
            spread=0.25,
            coupling=0.5,
        ),
        track=Track(reach=1.0, bow=(0.0, 0.0), closed=True),
        members=Members(head=0.02, regularity=0.3, sizes=1.404),
        margin={Margin.CONTINENTAL: 0.0, Margin.OCEANIC: 1.0, Margin.RIFTED: 0.0},
        cold=Cold(mild=0.0, warm=1.0),
        size=ChainLength(short=1.0, long=0.0),
        satellite_ring=True,
    ),
    ChainForm(
        key="drowned-archipelago",
        name="Drowned-coast archipelago",
        about="A hilly or ice-scoured coast drowned by the sea: a dense crowd of many small islands of every size hugging the mainland, the hilltops of the land that was.",
        teachers="Archipelago Sea and Mergui Archipelago (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit, the bow and wander left to the shore",
        member_form="continentalIsle",
        bank=Style(STRAIT_CLUSTER, 0.0, RIDGE_OROGEN),
        character=Character(
            Roughness(BySize.across(middling=0.06, grand=0.08), patchiness=0.5, grain=1.0),
            Bodies(
                rate=BySize.steady(1.78),
                members=1.666,
                offset=BySize.steady(0.25),
                spread=4.98,
                elongation=BySize.steady(1.959),
                parallel=0.066,
            ),
            spread=0.3,
            coupling=0.5,
        ),
        track=Track(reach=0.7, bow=(0.0, 0.0), follow=1.0, standoff=0.5),
        members=Members(head=0.35, regularity=0.541, sizes=1.113),
        margin={Margin.CONTINENTAL: 1.0, Margin.OCEANIC: 0.0, Margin.RIFTED: 1.0},
        cold=Cold(frozen=1.5, cool=0.72, mild=0.6),
        satellite_ring=True,
    ),
)
BY_KEY = {item.key: item for item in CHAINS}


def select(seed: int, finest: float, sites: list[Site]) -> list[ChainForm | None]:
    return choose(seed, "chain.form", CHAINS, sites, lambda item, site: item.weight(site, finest))
