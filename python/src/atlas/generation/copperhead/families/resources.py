"""Place material occurrences and draw the same local constructions in finer windows."""

from collections.abc import Iterator
from dataclasses import dataclass, replace
from math import hypot, sqrt
from uuid import UUID

import numpy as np
from shapely import Point

from atlas.generation.copperhead.arrays import Field, Indices, Mask, identity, key
from atlas.generation.copperhead.catalogues.geography import ROCK_KEYS
from atlas.generation.copperhead.catalogues.resources.common import ordinary
from atlas.generation.copperhead.catalogues.resources.forms import Ground, Habitat, Window, unit
from atlas.generation.copperhead.catalogues.resources.sources import (
    GROWTH,
    MINERALS,
    SEA,
    Contents,
    Patch,
    Source,
)
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.grid import Grid
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.provinces import Structure
from atlas.generation.copperhead.products.resources import Occurrence, Origin, Resources, Yield
from atlas.generation.copperhead.products.terrain import Surface
from atlas.generation.copperhead.spatial import Geometry, area
from atlas.generation.copperhead.subjects import Distribution, Family, Member, Radii, Subject
from atlas.generation.materials.rock import ROCKS

from .population import members
from .resolution import Localization, Search, Site, View, resolve

# The local window resolves a narrow strand even before the terrain grid does.
FORM_SAMPLES = 44
# Below this share the source is too dilute to outline.
TRACE = 0.07
# Rich parts and associated materials stand out against the body.
RICH, SECONDARY = 0.20, 0.14
# A stand with this many undisturbed years is fully mature.
MATURE_YEARS = 180.0
# Alternative locations per population member, including its nominal point.
PROBES = 13
# Material preference shared across a whole world, independent of local ground.
REGIONAL_VARIATION = 2.8


@dataclass(frozen=True)
class Country:
    terrain: Surface
    life: Ecosystems
    marine: Mask
    rock: Indices
    temperature: Field
    wraps: bool

    def read(self, x: Field, y: Field, datum: float = 0.0, strike: float = 0.0) -> Patch:
        grid = self.terrain.grid

        def sample(values: Field) -> Field:
            return grid.linear(values, x, y, wraps=self.wraps)

        raw = sample(self.terrain.heights)
        dry = grid.nearest(self.life.exposed.astype(float), x, y, wraps=self.wraps) > 0
        sea = grid.nearest(self.marine.astype(float), x, y, wraps=self.wraps) > 0
        rocks = grid.nearest(self.rock.astype(float), x, y, wraps=self.wraps).astype(np.int64)
        joints = np.array([ROCKS[r].jointing for r in ROCK_KEYS] + [0.0])[rocks]
        habitat = Habitat(
            np.where(dry | sea, raw, np.inf),
            sea,
            sample(self.life.earth.wet),
            sample(self.life.earth.fertility),
            unit(sample(self.life.stand_years) / MATURE_YEARS),
        )
        return Patch(
            Ground(raw - datum, joints, strike),
            habitat,
            rocks,
            sample(self.temperature),
            sample(self.life.felt.greenwood),
        )

    def common(self) -> Field:
        earth = self.life.earth
        return ordinary(self.rock, self.life.cover, earth.wet, earth.organic_m, self.life.exposed)


@dataclass(frozen=True)
class Range:
    name: str
    entries: tuple[Source, ...]
    coverage: float
    spacing: float

    def weights(self, seed: int, patch: Patch) -> Field:
        draws = keyed(seed, "resource prevalence", [key(seed, s.name) for s in self.entries])
        return np.stack(
            [
                s.weight(patch) * np.exp(REGIONAL_VARIATION * (draws.item(i) - 0.5))
                for i, s in enumerate(self.entries)
            ]
        )


# Independent populations can share a place. Spacing is relative to the span surveyed.
RANGES = (
    Range("underground", MINERALS, 0.17, 0.073),
    Range("growing", GROWTH, 0.14, 0.081),
    Range("shelf", SEA, 0.09, 0.092),
)


@dataclass(frozen=True)
class Population:
    view: View
    structure: Structure
    country: Country
    group: Range
    previous: float | None

    def distributions(self) -> list[Distribution]:
        frame = self.view.frame
        span = sqrt(frame.area)
        # The same aperture has the same ranks. Smaller windows add only finer sources.
        uid = identity(self.structure.seed, f"resources/{self.group.name}/{frame.bounds}")
        spacing = self.group.spacing * span
        coverage = self.group.coverage
        if self.previous:
            # Even on a fine chart the typical new source has to fit below
            # the previous resolution. Larger ranks are already accounted for.
            coverage = min(coverage, (self.previous / spacing) ** 2)
        return [Distribution(uid, uid, frame, frame.area * coverage, spacing, spacing, 0.64, 0.42)]

    def members(self, distribution: Distribution) -> Iterator[Member]:
        for member in members(distribution):
            if self.previous is None or self.largest_span(member.magnitude) < self.previous:
                yield member

    def largest_span(self, magnitude: float) -> float:
        return sqrt(magnitude)

    def sites(self, searches: list[Search]) -> list[list[Site]]:
        # Rank whole batches of sites against the catalogue. Empty habitat stays empty.
        keys = [key(s.id, "resource site") for s in searches]
        probes = keyed(
            self.structure.seed, "resource offsets", keys, 2 * PROBES, normal=True
        ).reshape(-1, PROBES, 2)
        offsets = probes * 0.37
        offsets[:, 0] = 0
        xy = np.array([[s.at.x, s.at.y] for s in searches])[:, None, :]
        points = (xy + offsets * np.array([s.within_m for s in searches])[:, None, None]).reshape(
            -1, 2
        )
        patch = self.country.read(points[:, 0], points[:, 1])
        weights = self.group.weights(self.structure.seed, patch)
        total = weights.sum(axis=0)
        groups: list[list[Site]] = [[] for _ in searches]
        for i in range(total.size):
            if total.item(i) > 0:
                point = Point(points.item(i, 0), points.item(i, 1))
                groups[i // PROBES].append(Site(point, total.item(i), 0.0))
        return groups

    def localize(self, choices: list[tuple[Member, Site]]) -> list[Subject[Origin]]:
        if not choices:
            return []
        points = np.array([[s.point.x, s.point.y] for _, s in choices])
        strikes = self.structure.grain(points)
        patch = self.country.read(points[:, 0], points[:, 1])
        heights = patch.ground.height
        draws = keyed(
            self.structure.seed, "resource emphasis", [key(m.id, "emphasis") for m, _ in choices]
        )
        weights = self.group.weights(self.structure.seed, patch)
        draws_for_kind = keyed(
            self.structure.seed, "resource kind", [key(m.id, "kind") for m, _ in choices]
        ).ravel()
        chosen = (weights.cumsum(axis=0) < draws_for_kind * weights.sum(axis=0)).sum(axis=0)
        result: list[Subject[Origin]] = []
        for i, (m, site) in enumerate(choices):
            source = self.group.entries[chosen.item(i)]
            # Cubing the draw favours ordinary sources while leaving the extreme reachable.
            origin = Origin(
                source.name, key(m.id, "form"), heights.item(i), strikes.item(i), draws.item(i) ** 3
            )
            span = self.largest_span(m.magnitude)
            result.append(Subject(m.id, site.point, Radii(span, span), origin))
        return result


@dataclass(frozen=True)
class Survey:
    view: View
    country: Country
    structure: Structure

    def sample(self, s: Subject[Origin]) -> tuple[Grid, Contents]:
        half = s.radii.extent_m / 2
        centre = s.centre
        step = 1 / hypot(FORM_SAMPLES / (2 * half), 1 / self.view.scale.detail)
        left, bottom, right, top = self.view.frame.bounds
        x, y = centre.x, centre.y
        if self.country.wraps:
            left, right = x - half, x + half
        # Include a collar so contours cross the map edge before clipping.
        bounds = (
            max(x - half, left) - step,
            max(y - half, bottom) - step,
            min(x + half, right) + step,
            min(y + half, top) + step,
        )
        grid = Grid.cover(bounds, step)
        a, b = grid.points()
        o = s.domain
        w = Window((a - x) / half, (b - y) / half, o.seed)
        patch = self.country.read(a, b, o.datum_m, o.strike)
        return grid, o.source.draw(w, patch, o.emphasis, o.heart)

    def draw(self, s: Subject[Origin]) -> tuple[Subject[Origin], Occurrence] | None:
        grid, stock = self.sample(s)

        def outline(field: Field, level: float) -> Geometry:
            return area(grid.above(field, level).simplify(0.48 * grid.step))

        active = stock.richness > TRACE
        if not active.any():
            return None
        body = outline(stock.richness, TRACE)
        if body.is_empty:
            return None
        origin = replace(s.domain, heart=stock.heart)
        amount = stock.richness[active]
        depth = stock.depth[active]
        facts = Yield(
            float(amount.mean()),
            float(stock.companion[active].sum() / amount.sum()),
            float(depth.mean()),
            float(stock.thickness[active].mean()),
            float((np.equal(depth, 0)).mean()),
        )
        core = outline(stock.core, RICH)
        other = outline(stock.companion, SECONDARY)
        exposed = (
            body
            if facts.exposed_share == 1
            else outline(stock.richness * np.equal(stock.depth, 0), TRACE)
        )
        return replace(s, domain=origin, body=body), Occurrence(origin, facts, core, other, exposed)

    def develop(self, parent: Resources | None) -> Resources:
        details: dict[UUID, Occurrence] = {}
        families: list[Family[Origin]] = []
        for i, group in enumerate(RANGES):
            prior = parent.families[i] if parent else Family[Origin]()
            population = Population(self.view, self.structure, self.country, group, prior.resolve_m)
            family = resolve(self.view, prior, localization=Localization(population))[0]
            subjects: list[Subject[Origin]] = []
            for s in family.subjects:
                if result := self.draw(s):
                    made, found = result
                    subjects.append(made)
                    details[s.id] = found
            families.append(replace(family, subjects=tuple(subjects)))
        return Resources(tuple(families), details, self.country.common())
