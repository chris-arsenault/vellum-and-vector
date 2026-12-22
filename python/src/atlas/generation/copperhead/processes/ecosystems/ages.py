"""Stands of different ages: ground cleared by fire, wind or a slip, and what grows first on it.

Each kind of clearing has its own size and comes round at its own pace. A stand's age is the
time since the latest of them. Ground cleared more recently than its growth takes to close holds
the lower growth that comes first. Clearings smaller than a cell fade into it, so a coarse map
shows what most of each cell holds.
"""

from dataclasses import dataclass

import numpy as np
from scipy.special import ndtr

from atlas.generation.copperhead.arrays import Field, Indices, Mask
from atlas.generation.copperhead.catalogues.ecosystems import EVERY, Magic
from atlas.generation.copperhead.catalogues.ecosystems.assembly import BARREN_GROUND
from atlas.generation.copperhead.country import Country, ramp

from .contest import Trial, blocks
from .soil import Ground
from .survey import REPOSE

# Years a closed tall forest takes to close again. Lower growth closes sooner, by its stature.
CLOSING_YEARS = 60.0
# Years between fires that clear a stand, where the growth burns as hard as it can.
FIRE_YEARS = 40.0
# Years between storms that throw a closed tall stand, where storms are worst.
WIND_YEARS = 250.0
# Years between slips on ground at its angle of repose. Half that steep, it holds.
SLIP_YEARS = 150.0
# Years the trees of a closed tall stand live. Lower growth lives shorter by its stature.
LIFESPAN_YEARS = 400.0
# Usual breadth of a burn, a blowdown, a slip and the gap an old tree leaves when it falls.
FIRE_M, WIND_M, SLIP_M, GAP_M = 4_000.0, 600.0, 250.0, 30.0
# How far into a stand its exposed edge reaches, and how much more often the wind throws it.
EDGE_M, EXPOSED = 200.0, 3.0
# Each magic growth can take up, and the one each row of the catalogue has taken up.
MAGICS: tuple[Magic, ...] = tuple(dict.fromkeys(m.magic for m in EVERY.members))
TOUCH = np.array([MAGICS.index(m.magic) for m in EVERY.members], dtype=np.int64)


@dataclass(frozen=True)
class Clearing:
    """One way a stand is cleared: how often on each cell, and how broad each clearing is."""

    name: str
    breadth_m: float
    # Clearings a year.
    pace: Field


def clearings(
    country: Country, g: Ground, stature: Field, burn: Field, storms: Field
) -> tuple[Clearing, ...]:
    """Fire comes in from the country around a stand as well as starting in it. Wind throws
    most where a stand rises above lower growth beside it. Deep in a great stand, neither
    reaches far, and its heart grows old until its oldest trees fall.
    """
    # Blurring leaves a trace below nought where nothing burns.
    fire = np.maximum(0.5 * (burn + country.blur(burn, FIRE_M)), 0.0)
    above = ramp((stature - country.blur(stature, EDGE_M)) / 0.5)
    with np.errstate(divide="ignore"):
        # Nothing standing has no age.
        falls = 1 / (LIFESPAN_YEARS * stature)
    return (
        Clearing("fire", FIRE_M, fire / FIRE_YEARS),
        Clearing("wind", WIND_M, storms * stature**2 * (1 + EXPOSED * above) / WIND_YEARS),
        Clearing("slip", SLIP_M, ramp(2 * g.slope / REPOSE - 1) / SLIP_YEARS),
        Clearing("gap", GAP_M, falls),
    )


def stand_years(country: Country, stature: Field, ways: tuple[Clearing, ...]) -> Field:
    """Years since each cell was last cleared, by whichever way came latest.

    Each way's pattern gives the share of its intervals that have passed, so a way that comes
    seldom has usually left the ground long ago.
    """
    years = np.full(stature.size, np.inf)
    for way in ways:
        since = ndtr(country.pattern(f"cleared by {way.name}", way.breadth_m))
        with np.errstate(divide="ignore", over="ignore"):
            years = np.minimum(years, -np.log1p(-since) / way.pace)
    return years


def young(years: Field, stature: Field) -> Mask:
    """Ground cleared more recently than its growth takes to close."""
    return years < CLOSING_YEARS * stature


def first(g: Ground, member: Indices, cleared: Mask) -> Indices:
    """The strongest lower growth that can begin on each cleared cell, with the holder's magic.

    Where nothing lower could begin, the holder grows back as it was.
    """
    result = member.copy()
    stature = EVERY.traits.stature[:, 0]
    cells = np.flatnonzero(cleared)
    touched = TOUCH[member[cells]]
    for k, touch in enumerate(MAGICS):
        here = cells[touched == k]
        if not here.size:
            continue
        rows = growing_with(touch)
        some = EVERY.some(rows)
        lower = some.traits.stature
        for b in blocks(here.size):
            at = here[b]
            trial = Trial.on(g.at(at), some, np.ones((rows.size, at.size)))
            able = trial.begins() & (lower < stature[member[at]][None, :])
            rank = np.where(able, trial.strength, 0.0)
            result[at] = np.where(rank.max(axis=0) > 0, rows[rank.argmax(axis=0)], member[at])
    return result


def growing_with(touch: Magic) -> Indices:
    """Every growth that has taken up the same magic, with bare ground last."""
    bare = EVERY.members.index(BARREN_GROUND)
    rows = [i for i, m in enumerate(EVERY.members) if m.magic == touch and i != bare]
    return np.array([*rows, bare], dtype=np.int64)
