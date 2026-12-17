"""How chains follow the shelf, curve away from it or radiate from a point."""

from dataclasses import dataclass
from typing import Literal

from atlas.generation.copperhead.arrays import XY
from atlas.generation.copperhead.shapes import Bodies, Character, Curve, Layout, Roughness

from .island_bank import Style
from .selection import Entry, choose, ramp, unit

type Setting = Literal["continental", "rifted", "oceanic"]


@dataclass(frozen=True)
class Site:
    key: int
    setting: Setting
    cold: float | None
    size: float
    length: float


@dataclass(frozen=True)
class ChainForm(Entry):
    member_form: str
    teachers: str
    character: Character
    closed: bool
    reach: float
    bow: XY
    follow: float
    standoff: float
    head: float
    regularity: Curve
    sizes: Curve
    taper: float
    cold: Curve
    size: Curve
    setting: dict[Setting, float]
    satellite_ring: bool = False
    bank: Style | None = None

    def weight(self, s: Site, finest: float) -> float:
        shown = unit(self.head * s.size / (2 * finest) - 1)
        return self.setting[s.setting] * ramp(self.cold, s.cold) * ramp(self.size, s.size) * shown

    def to_packed(self, strength: float) -> Layout:
        return (
            self.character.to_packed(strength),
            self.closed,
            self.bow,
            (self.reach, self.follow, self.standoff, self.head),
            self.regularity,
            self.sizes,
            self.taper,
        )


CHAINS: tuple[ChainForm, ...] = (
    ChainForm(
        key="volcanic-arc",
        bank=Style("stepping_arc", 0.5, "volcanic_cone"),
        member_form="volcanicIsle",
        name="Volcanic arc",
        about="Volcanoes risen behind a trench where one plate sinks under another: a long, evenly spaced line of islands of much one size, bowed out toward the ocean, standing off the mainland across a back-arc sea.",
        teachers="Lesser Antilles and Kuril Islands (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        character=Character(
            roughness=Roughness(
                amplitude=((5000.0, 0.0066), (200000.0, 0.0099)),
                cusp=((1.0, 0.0),),
                facet=((1.0, 0.0),),
                facets=(),
                grain=((1.0, 1.0),),
                patchiness=((1.0, 0.3),),
                skew=((1.0, 0.0),),
            ),
            spread=0.25,
            coupling=0.5,
            bodies=Bodies(
                elongation=((1.0, 1.941),),
                grain=((1.0, 0.0),),
                members=((1.0, 1.2),),
                offset=((1.0, 1.2),),
                parallel=((1.0, 0.594),),
                rate=((1.0, 0.35),),
                spread=((1.0, 0.367),),
            ),
        ),
        bow=(0.03, 0.15),
        closed=False,
        follow=0.0,
        head=0.8,
        reach=1.6,
        standoff=2.5,
        regularity=((1.0, 0.325),),
        sizes=((1.0, 1.968),),
        taper=0.0,
        cold=(),
        setting={"continental": 1.0, "oceanic": 0.0, "rifted": 0.3},
        size=((1.0, 1.0),),
    ),
    ChainForm(
        key="hotspot-track",
        bank=Style("stepping_arc", 0.5, "volcanic_cone"),
        member_form="volcanicIsle",
        name="Hotspot track",
        about="Volcanoes a plume raised one after another as the plate moved over it: a nearly straight line, the youngest and largest island at its head, each behind it older, more worn and more sunk.",
        teachers="Hawaiian Islands to Kure and Society Islands (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        character=Character(
            roughness=Roughness(
                amplitude=((5000.0, 0.0333), (200000.0, 0.05)),
                cusp=((1.0, 0.0),),
                facet=((1.0, 0.0),),
                facets=(),
                grain=((1.0, 1.0),),
                patchiness=((1.0, 0.3),),
                skew=((1.0, 0.0),),
            ),
            spread=0.25,
            coupling=0.5,
            bodies=Bodies(
                elongation=((1.0, 1.946),),
                grain=((1.0, 0.0),),
                members=((1.0, 1.0),),
                offset=((1.0, 0.794),),
                parallel=((1.0, 0.0),),
                rate=((1.0, 1.486),),
                spread=((1.0, 1.814),),
            ),
        ),
        bow=(0.02, 0.02),
        closed=False,
        follow=0.0,
        head=1.0,
        reach=1.0,
        standoff=0.0,
        regularity=((1.0, 0.2),),
        sizes=((1.0, 2.314),),
        taper=-6.5,
        cold=(),
        setting={"continental": 0.0, "oceanic": 1.0, "rifted": 0.0},
        size=((1.0, 1.0),),
    ),
    ChainForm(
        key="barrier-chain",
        member_form="outerIslet",
        name="Barrier chain",
        about="Sand the waves heaped into bars off a low, gently shelving shore: long, thin islands end to end along the coast, a lagoon behind them and narrow tidal inlets between.",
        teachers="West and East Frisian Islands and Outer Banks (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit, the bow and wander left to the shore",
        character=Character(
            roughness=Roughness(
                amplitude=((5000.0, 0.012), (80000.0, 0.032), (220000.0, 0.045)),
                cusp=((1.0, 0.65),),
                facet=((1.0, 0.0),),
                facets=(),
                grain=((1.0, 1.0),),
                patchiness=((1.0, 0.35),),
                skew=((1.0, 0.0),),
            ),
            spread=0.22,
            coupling=0.5,
            bodies=Bodies(
                elongation=((1000.0, 2.4), (20000.0, 5.6)),
                grain=((1.0, 0.0),),
                members=((1.0, 1.0),),
                offset=((1.0, 0.0),),
                parallel=((1.0, 0.88),),
                rate=((1.0, 0.75),),
                spread=((1.0, 0.0),),
            ),
        ),
        bow=(0.03, 0.14),
        closed=False,
        follow=0.78,
        head=1.0,
        reach=1.15,
        standoff=0.36,
        regularity=((1.0, 0.756),),
        sizes=((1.0, 0.755),),
        taper=0.0,
        cold=((-25.0, 0.1), (-12.0, 1.0)),
        setting={"continental": 0.65, "oceanic": 0.0, "rifted": 1.15},
        size=((25000.0, 1.0), (140000.0, 0.75), (280000.0, 0.35)),
    ),
    ChainForm(
        key="atoll-ring",
        member_form="outerIslet",
        satellite_ring=True,
        name="Atoll ring",
        about="A reef grown up round a sinking volcano in a warm sea until the volcano drowned: a ring of small low islets along the reef, a lagoon within, and passes between them.",
        teachers="Huvadhu and North Malé atolls (OpenStreetMap coastline, scripts/chain-teachers.py); fitted with shape_forms chains fit",
        character=Character(
            roughness=Roughness(
                amplitude=((1000.0, 0.0314), (50000.0, 0.0627)),
                cusp=((1.0, 0.0),),
                facet=((1.0, 0.0),),
                facets=(),
                grain=((1.0, 1.0),),
                patchiness=((1.0, 0.4),),
                skew=((1.0, 0.0),),
            ),
            spread=0.25,
            coupling=0.5,
            bodies=Bodies(
                elongation=((1.0, 3.851),),
                grain=((1.0, 0.0),),
                members=((1.0, 1.851),),
                offset=((1.0, 0.431),),
                parallel=((1.0, 0.95),),
                rate=((1.0, 0.402),),
                spread=((1.0, 0.221),),
            ),
        ),
        bow=(0.0, 0.0),
        closed=True,
        follow=0.0,
        head=0.02,
        reach=1.0,
        standoff=0.0,
        regularity=((1.0, 0.3),),
        sizes=((1.0, 1.404),),
        taper=0.0,
        cold=((5.0, 0.0), (13.0, 1.0)),
        setting={"continental": 0.0, "oceanic": 1.0, "rifted": 0.0},
        size=((80000.0, 1.0), (160000.0, 0.0)),
    ),
    ChainForm(
        key="drowned-archipelago",
        bank=Style("strait_cluster", 0.0, "ridge_orogen"),
        member_form="continentalIsle",
        satellite_ring=True,
        name="Drowned-coast archipelago",
        about="A hilly or ice-scoured coast drowned by the sea: a dense crowd of many small islands of every size hugging the mainland, the hilltops of the land that was.",
        teachers="Archipelago Sea and Mergui Archipelago (Natural Earth 10 m land, scripts/chain-teachers.py); fitted with shape_forms chains fit, the bow and wander left to the shore",
        character=Character(
            roughness=Roughness(
                amplitude=((5000.0, 0.06), (200000.0, 0.08)),
                cusp=((1.0, 0.0),),
                facet=((1.0, 0.0),),
                facets=(),
                grain=((1.0, 1.0),),
                patchiness=((1.0, 0.5),),
                skew=((1.0, 0.0),),
            ),
            spread=0.3,
            coupling=0.5,
            bodies=Bodies(
                elongation=((1.0, 1.959),),
                grain=((1.0, 0.0),),
                members=((1.0, 1.666),),
                offset=((1.0, 0.25),),
                parallel=((1.0, 0.066),),
                rate=((1.0, 1.78),),
                spread=((1.0, 4.98),),
            ),
        ),
        bow=(0.0, 0.0),
        closed=False,
        follow=1.0,
        head=0.35,
        reach=0.7,
        standoff=0.5,
        regularity=((1.0, 0.541),),
        sizes=((1.0, 1.113),),
        taper=0.0,
        cold=((-25.0, 1.5), (-10.0, 0.6)),
        setting={"continental": 1.0, "oceanic": 0.0, "rifted": 1.0},
        size=((1.0, 1.0),),
    ),
)
BY_KEY = {item.key: item for item in CHAINS}


def select(seed: int, finest: float, sites: list[Site]) -> list[ChainForm | None]:
    return choose(
        seed, "chain.form", CHAINS, sites, lambda s: s.key, lambda item, s: item.weight(s, finest)
    )
