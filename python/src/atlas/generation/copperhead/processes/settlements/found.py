"""Found the places a finer map adds, and develop each from the ground it was sited on."""

from collections.abc import Iterable
from dataclasses import dataclass
from functools import cached_property
from math import exp, hypot, inf

from shapely import Point

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.foundings import Reason
from atlas.generation.copperhead.catalogues.realms import WayKind
from atlas.generation.copperhead.catalogues.settlements import (
    URBAN_POPULATION_GATE,
    SettlementControls,
    SettlementRole,
    hybrid_built_character,
    tier_for_population,
)
from atlas.generation.copperhead.catalogues.ventures import Aim
from atlas.generation.copperhead.chance import keyed
from atlas.generation.copperhead.families import foundings, settlements
from atlas.generation.copperhead.families.foundings import HOME_SHARE, Founding
from atlas.generation.copperhead.families.resolution import View
from atlas.generation.copperhead.products.civilization import Civilization
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.realms import OVERLAND_WAY_KINDS, Realms, Ways
from atlas.generation.copperhead.products.settlements import Settlement, SiteCause
from atlas.generation.copperhead.subjects import Subject

from .carriers import Country
from .develop import (
    MAX_SECONDARY_ROLES,
    SiteAccess,
    SiteEcology,
    SiteEnvironment,
    density_for,
    develop_local_site,
    normalize_traffic,
    round_population,
)
from .ground import LocusKind, SettlementGround
from .land import CROSSING_M, Road, Town
from .loci import PointAnchor, TerrainMetrics, evaluate_site_point
from .powers import Powers
from .select import SelectedSite
from .surroundings import Surroundings
from .ventures import Founded, Prospectus, Settling

# Nobody can walk out to farm more ground than this, so neighbours must be bringing goods in.
MARKET_SPAN_M = 5_500.0
# Dealings with a road fade over this distance.
ROAD_TIES_M = 8_000.0
# A small place looks to a town within two days' travel.
MOTHER_M = 50_000.0

# Ordinary luck halves a place or doubles it.
FORTUNE = (0.5, 2.0)

VENTURE_ANCHORS = {
    Aim.WORK: LocusKind.RESOURCE,
    Aim.CRAFT: LocusKind.VEIL_DOOR,
    Aim.WORSHIP: LocusKind.SANCTUARY,
    Aim.HIDE: LocusKind.BASIN,
    Aim.TAKE: LocusKind.BASIN,
    Aim.GUARD: LocusKind.SADDLE,
    Aim.GOVERN: LocusKind.BASIN,
    Aim.TOLL: LocusKind.BAY,
    Aim.PROVISION: LocusKind.BAY,
}

ANCHORS = {
    Reason.CROSSING: LocusKind.CONFLUENCE,
    Reason.ROAD: LocusKind.BASIN,
    Reason.SHORE: LocusKind.BAY,
    Reason.SPRING: LocusKind.SPRING,
    Reason.LODE: LocusKind.RESOURCE,
    Reason.BORDER: LocusKind.SADDLE,
    Reason.FIELDS: LocusKind.BASIN,
    Reason.PLUNDER: LocusKind.SADDLE,
    Reason.RETREAT: LocusKind.BASIN,
    Reason.WOODS: LocusKind.BASIN,
}


@dataclass(frozen=True)
class Standing:
    """Everything the parent map already settled."""

    places: tuple[Subject[Settlement], ...]
    pins: tuple[SelectedSite, ...]
    ways: Ways | None
    realms: Realms | None
    resolve_m: float | None
    cultures: Cultures
    civil: Civilization

    @cached_property
    def powers(self) -> Powers:
        return Powers.known(self.realms, self.cultures)

    def towns(self) -> tuple[Town, ...]:
        old = [
            Town(
                s.id,
                s.centre,
                s.domain.population,
                bool(s.domain.faith_shares),
                settlements.urban_diameter_m(s.domain),
            )
            for s in self.places
        ]
        return (*old, *(Town(p.id, Point(p.point), p.population, devout=False) for p in self.pins))

    def routes(self, *, overland: bool) -> tuple[Road, ...]:
        if self.ways is None:
            return ()
        return tuple(
            Road(
                s.geometry,
                s.domain.traffic,
                s.domain.goods,
                s.domain.calls,
                s.domain.kind is WayKind.RIVERWAY,
            )
            for s in self.ways.routes.resolved
            if (s.domain.kind in OVERLAND_WAY_KINDS) is overland and not s.geometry.is_empty
        )

    def surroundings(self, ground: SettlementGround) -> Surroundings:
        realms = self.realms.polity_geometries() if self.realms else ()
        return Surroundings(
            ground,
            self.towns(),
            self.routes(overland=True),
            self.routes(overland=False),
            tuple(g for g in realms if not g.is_empty),
            self.civil,
            self.powers.peoples,
        )


def role_of(s: Subject[Founding]) -> SettlementRole:
    """The living names the place, unless its breadth makes it something more."""
    way = s.domain.livelihood
    if way.reason is Reason.FIELDS and s.radii.localize_m >= MARKET_SPAN_M:
        return SettlementRole.MARKET
    return way.role


@dataclass(frozen=True)
class Builder:
    land: Surroundings
    metrics: TerrainMetrics
    controls: SettlementControls

    def environment(self, s: Subject[Founding]) -> SiteEnvironment:
        land, ground = self.land, self.land.ground
        point = (s.centre.x, s.centre.y)
        at = ground.cell_of(point)
        away, traffic = self.roads(s.centre)
        town_m, town = self.nearest_town(s.centre)
        water = land.waterside.item(at)
        reason = s.domain.reason
        anchor = PointAnchor(
            ANCHORS[reason],
            s.domain.worth,
            s.domain.tag,
            min(1.0, max(0.6 * traffic, 0.5 * water, 0.5 * land.peopled.item(at))),
        )
        cand = evaluate_site_point(point, ground, self.controls, self.metrics, anchor)
        ecology = SiteEcology(
            wildlife=ground.wildlife_at(*at),
            woodland=land.woodland.item(at),
            river_strength=max(
                cand.supports.river, exp(-((land.river_m.item(at) / CROSSING_M) ** 2))
            ),
            shore_shelter=land.shelter.item(at),
            island_isolation=land.islands.item(at),
        )
        access = SiteAccess(
            nearest_road_m=away,
            road_traffic=traffic,
            nearest_hub_m=town_m,
            state_control=1 - land.lawless.item(at),
            on_border=land.frontier.item(at) > exp(-1),
            parent_id=town.id if town and town_m <= MOTHER_M else None,
        )
        return SiteEnvironment(cand, s.radii.localize_m, ecology, access)

    def roads(self, at: Point) -> tuple[float, float]:
        nearest, felt = inf, 0.0
        for road in self.land.roads:
            away = at.distance(road.line)
            nearest = min(nearest, away)
            felt = max(felt, normalize_traffic(road.traffic) * exp(-((away / ROAD_TIES_M) ** 2)))
        return nearest, felt

    def nearest_town(self, at: Point) -> tuple[float, Town | None]:
        rows = [(hypot(at.x - t.at.x, at.y - t.at.y), str(t.id), t) for t in self.land.towns]
        if not rows:
            return inf, None
        away, _, town = min(rows, key=lambda r: r[:2])
        return away, town

    def venture(self, place: Founded, roll: float) -> SelectedSite:
        """A place many hands may have founded. Everyone who came adds people and a reason."""
        point = (place.at.x, place.at.y)
        ground = self.land.ground
        first = place.ventures[0]
        tag = next((v.tag for v in place.ventures if v.tag), None)
        town_m, town = self.nearest_town(place.at)
        strength = min(1.0, first.worth.item(place.cell) / float(first.worth.max()))
        anchor = PointAnchor(VENTURE_ANCHORS[first.aim], strength, tag, 0.5)
        cand = evaluate_site_point(point, ground, self.controls, self.metrics, anchor)
        fortune = FORTUNE[0] * (FORTUNE[1] / FORTUNE[0]) ** roll
        people = round_population(place.people * fortune * self.controls.urbanization)
        others = tuple(dict.fromkeys(v.role for v in place.ventures[1:] if v.role != first.role))
        roles = others[:MAX_SECONDARY_ROLES]
        return SelectedSite(
            id=place.id,
            candidate=cand,
            tier=tier_for_population(people),
            role=first.role,
            secondary_roles=roles,
            population=people,
            density_km2=density_for(people),
            urban_capable=people >= URBAN_POPULATION_GATE,
            catchment_km=place.breadth_m / 1_000.0,
            causes=tuple(
                SiteCause(v.aim.value, v.why, round(v.people / place.people, 2))
                for v in {v.why: v for v in reversed(place.ventures)}.values()
            )[::-1],
            parent_id=town.id if town and town_m <= MOTHER_M else None,
            built_character=hybrid_built_character(first.role, roles, cand.ecosystem),
        )

    def build(self, founded: Iterable[Subject[Founding]]) -> tuple[SelectedSite, ...]:
        placed = tuple(founded)
        rolls = keyed(0, "settlement fortune", [key(s.id, "fortune") for s in placed])
        return tuple(
            develop_local_site(
                s.id,
                role_of(s),
                self.environment(s),
                roll=rolls.item(i),
                urbanization=self.controls.urbanization,
            )
            for i, s in enumerate(placed)
        )


def found_places(
    view: View,
    ground: SettlementGround,
    standing: Standing,
    seed: int,
    controls: SettlementControls,
) -> tuple[SelectedSite, ...]:
    """Every place this map can show that its parent could not."""
    land = standing.surroundings(ground)
    prospectus = Prospectus(seed, view.frame, land, standing.powers, view.scale.resolve_m)
    known = frozenset(s.id for s in standing.places)
    answered = frozenset(c.trigger for s in standing.places for c in s.domain.causes)
    ventured = Settling(land, view.scale.resolve_m, known, answered).found(prospectus.ventures())
    metrics = TerrainMetrics.for_ground(ground, view.scale.resolve_m)
    builder = Builder(land, metrics, controls)
    luck = keyed(0, "venture fortune", [key(p.id, "fortune") for p in ventured])
    notable = tuple(builder.venture(p, luck.item(i)) for i, p in enumerate(ventured))
    carriers = Country(seed, view.frame, land).carriers()
    if not carriers:
        return notable
    model = foundings.Foundings(ground.grid, carriers, controls.density, standing.resolve_m, known)
    held = (
        *(
            (s.id, s.centre, max(view.scale.resolve_m, settlements.urban_diameter_m(s.domain)))
            for s in standing.places
        ),
        *((p.id, Point(p.point), view.scale.resolve_m) for p in standing.pins),
        *((p.id, p.at, max(view.scale.resolve_m, HOME_SHARE * p.breadth_m)) for p in ventured),
    )
    return (*notable, *builder.build(foundings.found(view, model, held)))
