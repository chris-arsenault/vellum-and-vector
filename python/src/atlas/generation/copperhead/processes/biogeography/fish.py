"""Place fish where a river or a sea bunches them: a run below its falls, a shoal over rich water."""

from collections import defaultdict
from dataclasses import dataclass
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.generation.copperhead.catalogues.wildlife.animals import FISH
from atlas.generation.copperhead.catalogues.wildlife.roles import RUN, SHOAL
from atlas.generation.copperhead.products.biogeography import Animal, Population, Purpose, Site
from atlas.generation.copperhead.spatial import Geometry, coords, union

from .animals import sized
from .found import Found
from .ground import Stream
from .maker import Maker

# Falls higher than this stop a run.
LEAP_M = 6.0
# The least length of a run, against the map, and how many rivers are weighed.
SHORTEST, TRIED = 0.035, 24
RUNNER_KG, SHOAL_KG = (0.4, 60.0), (0.05, 400.0)
# Breadth of a shoal's water, how near land it has to be to matter, and how deep it reaches.
WATERS, OFFSHORE, DEPTH_M = 0.035, 0.05, 400.0
SHOALS, SHOALS_APART = 6, 0.12
# Water rising faster than this feeds a shoal by itself.
WELLING = 0.15
# A river whose head is this cold in winter leads somewhere worth the climb.
COLD = 0.4


def spot_along(line: Geometry, metres: float) -> geo.Point:
    points = coords(line)
    gone = np.concatenate(([0.0], np.cumsum(np.linalg.norm(np.diff(points, axis=0), axis=1))))
    x, y = (np.interp(metres, gone, points[:, i]) for i in (0, 1))
    return geo.Point(x, y)


@dataclass(frozen=True)
class Course:
    """The main stem of a river from the sea to where fish can go no further."""

    streams: tuple[Stream, ...]
    # Whether falls end it, and the spot where fish bunch up.
    stopped: bool
    moment: geo.Point

    @property
    def line(self) -> Geometry:
        return union(s.line for s in self.streams)

    @property
    def head(self) -> geo.Point:
        return geo.Point(coords(self.streams[-1].line)[0])


@dataclass(frozen=True)
class Fish:
    maker: Maker

    def courses(self) -> list[Course]:
        above: dict[UUID, list[Stream]] = defaultdict(list)
        ground = self.maker.ground
        streams = ground.inputs.streams
        for s in streams:
            if s.downstream:
                above[s.downstream].append(s)
        mouths = sorted((s for s in streams if s.from_open_water), key=lambda s: -s.discharge)
        return [self.up(mouth, above) for mouth in mouths[:TRIED]]

    @staticmethod
    def up(mouth: Stream, above: dict[UUID, list[Stream]]) -> Course:
        stem, seen = [mouth], {mouth.id}
        while True:
            reach = stem[-1]
            stops = [f for f in reach.falls if f[1] > LEAP_M]
            if stops:
                along = max(at for at, _ in stops)
                spot = spot_along(reach.line, along)
                return Course(tuple(stem), stopped=True, moment=spot)
            feeders = [s for s in above.get(reach.id, []) if s.id not in seen]
            if not feeders:
                break
            stem.append(max(feeders, key=lambda s: s.discharge))
            seen.add(stem[-1].id)
        # With no falls, fish slow and bunch where the most water comes down the steepest bed.
        fierce = max(stem, key=lambda s: s.discharge**0.5 * max(s.gradient, 0.0))
        middle = spot_along(fierce.line, fierce.line.length / 2)
        return Course(tuple(stem), stopped=False, moment=middle)

    def run(self, course: Course) -> Found | None:
        maker, ground, line = self.maker, self.maker.ground, course.line
        if line.length < SHORTEST * ground.width:
            return None
        moment, head = ground.cell(course.moment), ground.cell(course.head)
        uid = maker.uid(RUN, moment)
        cells = np.unique(ground.cells(coords(geo.segmentize(line, ground.level.step))))
        spelled = cells[int(ground.spell[cells].argmax())].item()
        magic = ground.magic(spelled)
        cold = 1 - float(ground.winter.item(head))
        falls = "Falls stop the run and the fish bunch up below them"
        rapids = (
            "Rapids on the way up to cold headwaters"
            if cold > COLD
            else "The fiercest rapids of a long river"
        )
        heads = np.zeros(ground.open.size, dtype=bool)
        heads[cells[ground.heights[cells] >= np.quantile(ground.heights[cells], 0.7)]] = True
        population = Population(
            RUN,
            Animal("hunter", "nothing", "", sized(*RUNNER_KG, maker.draw(uid)[0]), magic, FISH),
            Purpose(
                "event",
                falls if course.stopped else rapids,
                "Runs up from open water in autumn",
            ),
            maker.bestiary.where(moment),
            maker.xy(moment),
            maker.seats(uid, RUN, heads, ground.heights),
        )
        title = "Fish falls" if course.stopped else "Fish rapids"
        sites = (maker.site(uid, Site("fishing-water", title, "autumn"), course.moment),)
        flow = float(ground.channel[cells].max())
        value = flow * (0.4 + cold) * (1.5 if course.stopped else 0.7)
        value *= (line.length / ground.width) ** 0.5 * (0.5 + maker.traffic.item(moment))
        return Found(maker.subject(uid, population, line), sites, value)

    def shoals(self) -> list[Found]:
        maker, ground = self.maker, self.maker.ground
        inputs = ground.inputs
        shelf = np.exp(-np.maximum(-ground.heights, 0.0) / DEPTH_M)
        coastal = ground.level.blur(ground.open.astype(np.float64), OFFSHORE * ground.width)
        near = np.minimum(6 * coastal, 1.0)
        rich = np.where(ground.sea, (0.15 + inputs.rich_sea.ravel()) * (0.3 + shelf) * near, 0.0)
        made: list[Found] = []
        for seat in ground.peaks("shoals", rich, SHOALS, SHOALS_APART * ground.width):
            uid = maker.uid(SHOAL, seat)
            fit = np.where(ground.sea, np.minimum(rich / rich.item(seat), 1.0), 0.0)
            held = ground.grown(
                seat,
                f"shoal/{uid}",
                (WATERS * ground.width) ** 2,
                fit,
                ground.sea.astype(np.float64),
            )
            body = ground.outline(held, at_sea=True)
            if body.is_empty:
                continue
            wells = inputs.rich_sea.ravel().item(seat) > WELLING
            population = Population(
                SHOAL,
                Animal(
                    "hunter", "nothing", "", sized(*SHOAL_KG, maker.draw(uid)[0]), body_key=FISH
                ),
                Purpose(
                    "prize" if wells else "event",
                    "Cold rich water rises here" if wells else "A shallow shelf close to land",
                    "Thickest in late summer",
                ),
                maker.bestiary.where(seat, on_land=False),
                maker.xy(seat),
                maker.seats(uid, SHOAL, held, rich),
            )
            subject = maker.subject(uid, population, body)
            made.append(Found(subject, (), rich.item(seat)))
        return made

    def options(self) -> list[Found]:
        return [r for c in self.courses() if (r := self.run(c))]
