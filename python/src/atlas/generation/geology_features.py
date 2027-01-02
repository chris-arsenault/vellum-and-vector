"""Addressable GIS objects from realized geology, shared with the candidate editor."""

from collections import defaultdict
from collections.abc import Iterator
from math import atan2, cos, sin
from uuid import UUID

import numpy as np
import shapely as geo

from atlas.contracts import RECORD, Record
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues.water import hierarchy
from atlas.generation.copperhead.families.resolution import addressable
from atlas.generation.copperhead.processes.climate import streamlines
from atlas.generation.copperhead.processes.world import World
from atlas.generation.copperhead.products.biogeography import Biogeography
from atlas.generation.copperhead.products.climate import Passage
from atlas.generation.copperhead.products.cultures.people import Cultures
from atlas.generation.copperhead.products.ecosystems import Ecosystems
from atlas.generation.copperhead.products.ice import Ice
from atlas.generation.copperhead.products.magic import Occurrence
from atlas.generation.copperhead.products.monuments import Monuments
from atlas.generation.copperhead.products.origins import Island
from atlas.generation.copperhead.products.realms import Realms, Ways
from atlas.generation.copperhead.products.resources import Resources
from atlas.generation.copperhead.products.settlements import Settlements
from atlas.generation.copperhead.products.street import (
    AccessNetwork,
    Holdings,
    LocalWorks,
    Premises,
)
from atlas.generation.copperhead.products.urban import CityLayout, CityProgram
from atlas.generation.copperhead.products.water import River, Water
from atlas.generation.copperhead.products.wonders import NaturalWonders
from atlas.generation.copperhead.spatial import Geometry, on_chart

from .culture_layers import culture_marks
from .ecosystem_layers import landscapes
from .marks import GroupedMark, Mark, kind
from .realm_layers import realm_marks, way_marks
from .resource_layers import resource_marks
from .settlement_layers import settlement_marks
from .street_layers import street_marks
from .urban_layers import monument_marks, urban_marks
from .wildlife_layers import wildlife


def civilization(w: World) -> Iterator[Mark]:
    if w.find(Cultures):
        yield from culture_marks(w)
    if w.find(Settlements):
        yield from settlement_marks(w)
    if w.find(Ways):
        yield from way_marks(w)
    if w.find(Realms):
        yield from realm_marks(w)
    if w.find(Monuments):
        yield from monument_marks(w)
    if w.find(CityProgram) or w.find(CityLayout):
        yield from urban_marks(w)
    if w.find(AccessNetwork) or w.find(Holdings) or w.find(Premises) or w.find(LocalWorks):
        yield from street_marks(w)


def projections(w: World) -> Iterator[Mark]:
    yield from physical(w)
    yield from magical(w)
    yield from airflow(w)
    yield from currents(w)
    if w.find(Ecosystems):
        yield from landscapes(w)
    if w.find(Biogeography):
        yield from wildlife(w)
    if stock := w.find(Resources):
        yield from resource_marks(stock, w.scale)
    yield from civilization(w)
    if network := w.find(Water):
        yield from drainage(network, w.find(NaturalWonders), real_scale=w.is_real_scale)
    if sheet := w.find(Ice):
        for body in addressable(sheet.glaciers):
            yield Mark(
                body.id,
                "ice",
                body.domain.key,
                "Ice on land",
                body.geometry,
                {"pinned": body.pinned},
            )
        seasonal = sheet.grid.above((np.equal(sheet.sea, 1) & w.marine).astype(float), 0.5)
        if not seasonal.is_empty:
            yield Mark(
                identity(w.seed, "seasonal sea ice"), "ice", "seasonal-sea-ice", "Sea ice", seasonal
            )


def physical(w: World) -> Iterator[Mark]:
    yield from coastlines(w)
    yield from structure(w)
    yield from formations(w)


def coastlines(w: World) -> Iterator[Mark]:
    chains: dict[UUID, list[Geometry]] = defaultdict(list)
    edited: Geometry = geo.Polygon()
    if (network := w.find(Water)) and (shore := network.shores):
        edited = shore.gain.union(shore.loss)
        geo.prepare(edited)
    for m in w.land.land:
        o = m.origin
        attrs: Record = {"origin": o.margin, "form": o.form}
        if isinstance(o, Island) and o.chain:
            chains[o.chain].append(m.geometry)
            attrs["chain"] = str(o.chain)
        if isinstance(o, Island) and o.mainland:
            attrs["mainland"] = str(o.mainland)
        yield Mark(
            m.id,
            "landmasses",
            "island" if isinstance(o, Island) else "landmass",
            "Land",
            m.geometry,
            attrs,
        )
        for i, r in enumerate(m.reaches):
            line = r.line.difference(w.ice.drowned) if w.find(Ice) else r.line
            if edited.intersects(line):
                line = line.difference(edited)
            if line.is_empty:
                continue
            yield Mark(
                identity(m.id, f"reach/{i}"),
                "landmasses",
                "coast-reach",
                "Coasts",
                line,
                {"form": r.form},
                (m.id,),
            )
    for uid, parts in chains.items():
        yield Mark(
            uid, "landmasses", "island-chain", "Land", geo.union_all(parts), {"members": len(parts)}
        )
    yield Mark(identity(w.land.seed, "coast"), "landmasses", "coastline", "Coasts", w.land.coast)
    for water in w.land.waters:
        yield Mark(
            water.id, "oceans", "ocean" if water.open else "inland-sea", "Water", water.geometry
        )


def structure(w: World) -> Iterator[Mark]:
    for block in w.structure.blocks:
        yield GroupedMark(
            block.id,
            "provinces",
            "province",
            "Geological structure",
            block.geometry,
            {"crust": block.domain.crust, "strike": block.domain.strike},
        )
    for trace in w.structure.paths:
        route = trace.domain
        yield GroupedMark(
            trace.id,
            "faults",
            kind(route.role),
            "Tectonic systems",
            trace.geometry,
            {"system": str(route.system), "width": route.width, "setting": route.setting.key},
            (route.host,),
            (("Host province", route.host),),
        )


def formations(w: World) -> Iterator[Mark]:
    for feature in w.forms.formations:
        f = feature.domain
        yield Mark(
            feature.id,
            "geology",
            kind(f.kind),
            "Landforms",
            feature.geometry,
            {
                "form": f.kind,
                "rock": f.rock.value,
                "width": f.width,
                "length": f.length,
                "relief": f.relief,
            },
            (f.source,),
            (("Source", f.source),),
        )
    for ids, (x, y, z, p) in w.summits.established():
        yield Mark(
            identity(min(ids), "summit"),
            "geology",
            "summit",
            "Mountains and hills",
            geo.Point(x, y),
            {"elevation": float(z), "prominence": float(p)},
            tuple(ids),
            tuple(("Summit of", uid) for uid in ids),
        )


def magical(w: World) -> Iterator[Mark]:
    for system in w.fire.systems:
        yield GroupedMark(
            system.id,
            "magic",
            "fire-system",
            "Fire",
            system.axis,
            {"width": system.width},
            (system.host,),
        )
    yield from magic_bodies(w)
    yield from magic_sites(w)


def magic_bodies(w: World) -> Iterator[Mark]:
    for layer, name, course in (
        (w.fire, "fire-core", "active-vein"),
        (w.greenwood, "greenwood-colony", "greenwood-course"),
        (w.salt, "salt-body", "salt-course"),
        (w.hallowed, "hallowed-ground", "hallowed-boundary"),
        (w.veil, "tear", "veil-seam"),
    ):
        for uid, occ in layer.items():
            site = occ.subject
            source = site.domain
            group = source.model.name
            causes = source.causes + ((source.host,) if source.host else ())
            yield GroupedMark(
                uid,
                "magic",
                name,
                group,
                site.geometry,
                {"quantity": source.model.quantity},
                causes,
                tuple(("Source", c) for c in causes if isinstance(c, UUID)),
            )
            yield from courses(occ, uid, course, group)


def courses(occ: Occurrence, uid: UUID, course: str, group: str) -> Iterator[Mark]:
    # Keep each primary course addressable. Fine branches and perimeter segments
    # belong to the same body and are drawn together.
    segments: dict[str, list[geo.LineString]] = defaultdict(list)
    for path in occ.pattern.paths:
        role = path.domain.role
        if role in ("fork", "link"):
            line = path.geometry
            if not isinstance(line, geo.LineString):
                raise ValueError("Expected a geological course")
            segments[role].append(line)
        else:
            yield GroupedMark(
                path.id,
                "magic",
                course,
                group,
                path.geometry,
                {"width": path.domain.width, "force": path.domain.force},
                (uid,),
                (("Part of", uid),),
            )
    for role, lines in segments.items():
        yield GroupedMark(
            identity(uid, role),
            "magic",
            course,
            group,
            geo.MultiLineString(lines),
            {"form": role},
            (uid,),
            (("Part of", uid),),
        )


def magic_sites(w: World) -> Iterator[Mark]:
    for locus in w.pressure.sources:
        yield GroupedMark(
            locus.id,
            "magic",
            "pressure-source",
            "Pressure",
            geo.Point(locus.centre),
            {"strength": locus.strength, "width": locus.width_m},
        )
    for opening in w.veil.openings:
        links = (("Tear", opening.tear),)
        if opening.partner:
            links = (*links, ("Paired opening", opening.partner))
        yield GroupedMark(
            opening.id,
            "magic",
            "opening",
            "Veil",
            geo.Point(opening.point),
            {"partner": str(opening.partner) if opening.partner else None},
            (opening.tear,),
            links,
        )


def clipped(w: World, shape: Geometry) -> Geometry:
    return on_chart(shape, w.domain, w.scale)


def airflow(w: World) -> Iterator[Mark]:
    for i, line in enumerate(streamlines(w.atmosphere.wind, w.scale.bounds, w.seed)):
        points = line.points
        x, y = points.item(-2), points.item(-1)
        back = atan2(points.item(-3) - y, points.item(-4) - x)
        barbs = [
            [(x, y), (x + line.head_m * cos(back + turn), y + line.head_m * sin(back + turn))]
            for turn in (0.45, -0.45)
        ]
        yield Mark(
            identity(w.seed, f"wind/{w.scale.bounds}/{i}"),
            "climate",
            "wind-streamline",
            "Wind",
            geo.MultiLineString([points.tolist(), *barbs]),
            {"relativeSpeed": line.relative_speed, "product": "wind-pattern"},
        )


def currents(w: World) -> Iterator[Mark]:
    ground, ocean = w.land.ground, w.ocean
    for i, line in enumerate(streamlines(ocean, w.scale.bounds, w.seed)):
        path = ground.offshore(geo.LineString(line.points))
        if path.length:
            yield Mark(
                identity(w.seed, f"current/{w.scale.bounds}/{i}"),
                "oceans",
                "surface-current",
                "Currents",
                path,
                {"relativeStrength": line.relative_speed},
            )
    for passage in ocean.passages:
        yield marine_mark(passage, "oceans", "current", "Currents")
    for track in ocean.storms:
        yield marine_mark(track, "climate", "storm-track", "Storms")


def marine_mark(p: Passage, layer: str, kind: str, group: str) -> Mark:
    """Travelling Pressure drives some currents and storms. The rest are ordinary water."""
    attrs: Record = {"widthMetres": p.width_m, "relativeStrength": p.strength}
    if p.source is None:
        return Mark(p.id, layer, f"surface-{kind}", group, p.path, attrs)
    attrs["pressureSource"] = str(p.source)
    return Mark(
        p.id,
        layer,
        f"pressure-{kind}",
        "Pressure",
        p.path,
        attrs,
        causes=(p.source,),
        links=(("Pressure source", p.source),),
    )


def discoveries(wonders: NaturalWonders) -> Iterator[Mark]:
    for island in addressable(wonders.islands):
        site = island.domain
        links: tuple[tuple[str, UUID], ...] = (("island-in", site.lake),)
        attrs: Record = {
            "areaKm2": island.geometry.area / 1e6,
            "elevationM": site.peak_m,
            "aboveLakeM": site.rise_m,
            "lakesSurveyed": wonders.lakes,
            "lakesWithIslands": wonders.island_lakes,
            "islandLakeFrequency": wonders.frequency,
        }
        if island.id in wonders.mirages:
            uid = identity(island.id, "mirage")
            links += (("magic-site", uid),)
            attrs["magic"] = "Salt mirage"
            yield GroupedMark(
                uid,
                "magic",
                "salt-mirage",
                "Salt",
                island.centre,
                {"effect": "The former shoreline appears above the brine."},
                (island.id,),
                (("on-island", island.id),),
            )
        yield GroupedMark(
            island.id,
            "landmasses",
            "lake-island",
            "Natural Wonders",
            island.geometry,
            attrs,
            (site.lake,),
            links,
        )


def valley_attributes(reach: River) -> Record:
    work = reach.work
    if work is None:
        return {}
    p = reach.profile
    attrs: Record = {
        "headM": p.level.item(0),
        "tailM": p.level.item(-1),
        "lengthM": p.along.item(-1),
        "unallocatedDropM": reach.remaining_m,
        "valley": work.valley,
        "excavatedM3": work.excavated,
        "depositedM3": work.deposited,
        "outgoingSedimentM3": work.sediment,
        "hasChannelSurface": work.channel is not None,
    }
    if work.floodplain is not None:
        attrs["floodplain"] = RECORD.validate_json(geo.to_geojson(work.floodplain))
        attrs["floodplainKm2"] = work.floodplain.area / 1e6
    return attrs


def falls(network: Water) -> Iterator[Mark]:
    for site in addressable(network.cascades):
        if not site.effects:
            continue
        fall = site.domain
        yield Mark(
            site.id,
            "rivers",
            fall.form.kind,
            "Watercourses",
            site.geometry,
            {
                "form": fall.form.key,
                "dropMetres": fall.drop_m,
                "widthM": fall.frontage,
                "cascadeTier": "major" if fall.drop_m > fall.width else "minor",
                "stationM": fall.station,
                "poolDepthM": fall.pool,
                "sprayRadiusM": site.effects[0].reach_m,
                "pinned": site.pinned,
            },
            links=(("on-river", fall.host),),
        )


def river_mouths(network: Water, *, real_scale: bool = False) -> Iterator[Mark]:
    mouths = {s.domain.host: s for s in addressable(network.mouths)}
    for site in mouths.values():
        m = site.domain
        if not real_scale:
            yield Mark(
                site.id,
                "rivers",
                m.kind,
                "River mouths",
                site.geometry,
                {
                    "form": m.form,
                    "stageM": m.stage,
                    "receiver": m.outlet,
                    "deliveredM3": m.delivered,
                    "retainedM3": m.retained,
                    "exposure": m.exposure,
                    "drift": m.drift,
                    "outlets": sum(a.terminal for a in m.arms),
                },
                links=(("on-river", m.host), ("drains-into", m.receiver)),
            )
        for arm in m.arms:
            yield Mark(
                arm.id,
                "rivers",
                "channel-surface",
                "Watercourses",
                arm.channel,
                {
                    "widthM": arm.width,
                    "depthM": arm.depth,
                    "flowShare": arm.share,
                    "dischargeM3S": arm.share * m.discharge,
                    "channelFormingM3S": arm.share * m.forming,
                },
                links=(("on-river", m.host), ("part-of", site.id)),
            )


def drainage(
    network: Water,
    wonders: NaturalWonders | None = None,
    *,
    real_scale: bool = False,
) -> Iterator[Mark]:
    yield from falls(network)
    yield from river_mouths(network, real_scale=real_scale)
    mouths = {s.domain.host: s for s in addressable(network.mouths)}
    channels: dict[int, UUID] = {}
    for river in addressable(network.rivers):
        reach = river.domain
        channels[reach.cells.item(0)] = river.id
        outlet = mouths.get(river.id)
        path = river.geometry
        if outlet and outlet.domain.arms:
            path = geo.MultiLineString(
                [outlet.domain.approach, *(arm.line for arm in outlet.domain.arms)]
            )
        width, depth = reach.dimensions
        links = (("drains-into", reach.downstream),) if reach.downstream else ()
        yield Mark(
            river.id,
            "rivers",
            "river",
            "Watercourses",
            path,
            {
                "form": reach.form.key,
                "hierarchy": hierarchy(reach.forming),
                "regime": reach.regime,
                "dischargeM3S": reach.discharge,
                "channelFormingM3S": reach.forming,
                "groundwaterLossM3S": reach.loss,
                **valley_attributes(reach),
                "catchmentKm2": reach.area_m2 / 1e6,
                "gradient": reach.gradient,
                "widthM": width,
                "depthM": depth,
                "outlet": reach.outlet,
            },
            links=links,
        )
        work = reach.work
        host = (("on-river", river.id),)
        if work and work.channel is not None:
            yield Mark(
                identity(river.id, "channel"),
                "rivers",
                "channel-surface",
                "Watercourses",
                outlet.domain.upstream(work.channel, width) if outlet else work.channel,
                links=host,
            )
        if (
            work
            and work.valley == "gorge"
            and work.excavated > river.geometry.length * width * (width + network.grid.step * 0.23)
            and reach.profile.descent > width
        ):
            yield Mark(
                identity(river.id, "gorge"),
                "geology",
                "gorge",
                "Uplands and lowlands",
                river.geometry,
                {"descentM": reach.profile.descent},
                links=host,
            )
    for spring in addressable(network.springs):
        site = spring.domain
        yield Mark(
            spring.id,
            "rivers",
            "spring",
            "Watercourses",
            spring.geometry,
            {
                "dischargeM3S": site.discharge,
                "greenwood": site.greenwood,
                "form": site.form,
            },
            links=(("feeds", site.receiver), *(("fed-by", source) for source in site.sources)),
        )
    islands: dict[UUID, list[UUID]] = defaultdict(list)
    if wonders:
        yield from discoveries(wonders)
        for site in addressable(wonders.islands):
            islands[site.domain.lake].append(site.id)
    for lake in addressable(network.lakes):
        basin = lake.domain
        channel = channels.get(basin.outlet) if basin.outlet is not None else None
        yield Mark(
            lake.id,
            "lakes",
            "lake",
            "Lakes",
            lake.geometry,
            {
                "form": basin.form.key,
                "stageM": basin.stage_m,
                "sillM": basin.sill_m,
                "depthM": basin.depth_m,
                "saline": basin.saline,
                "inflowM3S": basin.inflow,
                "outflowM3S": basin.outflow,
                **({"islandCount": len(islands[lake.id])} if wonders else {}),
            },
            links=((("outlet", channel),) if channel else ())
            + tuple(("contains-island", uid) for uid in islands[lake.id]),
        )
