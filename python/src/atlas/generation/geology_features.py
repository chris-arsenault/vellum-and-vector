"""Addressable GIS objects from realized geology, shared with the candidate editor."""

from collections import defaultdict
from collections.abc import Iterator
from dataclasses import dataclass, field
from math import atan2, cos, sin
from uuid import UUID

import shapely as geo
from pydantic import JsonValue

from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.processes.climate import streamlines
from atlas.generation.copperhead.processes.geology import Geology
from atlas.generation.copperhead.products.climate import Ocean, Passage, Wind
from atlas.generation.copperhead.spatial import Geometry, copies
from atlas.gis.database import Record

KINDS = {
    "stratocone": "volcano",
    "cordillera": "range",
    "fold belt": "range",
    "fault block": "range",
    "upland dome": "hill",
    "tableland": "plateau",
    "lava plateau": "plateau",
    "terraced_complex": "plateau",
    "rim scarp": "escarpment",
    "cuesta": "escarpment",
    "inselberg": "mesa",
    "ledge": "outcrop",
    "subduction trench": "trench",
    "rift valley": "valley",
    "structural basin": "basin",
}


def kind(form: str) -> str:
    return KINDS.get(form, form.replace(" ", "-").replace("_", "-"))


@dataclass(frozen=True)
class Mark:
    id: UUID
    layer: str
    kind: str
    group: str
    geometry: Geometry
    attrs: Record = field(default_factory=dict[str, JsonValue])
    causes: tuple[UUID | str, ...] = ()
    links: tuple[tuple[str, UUID], ...] = ()


def physical(g: Geology) -> Iterator[Mark]:
    yield from coastlines(g)
    yield from structure(g)
    yield from formations(g)


def coastlines(g: Geology) -> Iterator[Mark]:
    chains: dict[UUID, list[Geometry]] = defaultdict(list)
    for m in g.land.land:
        o = m.origin
        attrs: Record = {"origin": o.kind, "form": o.form}
        if o.chain_id:
            chains[o.chain_id].append(m.geometry)
            attrs["chain"] = str(o.chain_id)
        if o.mainland:
            attrs["mainland"] = str(o.mainland)
        yield Mark(
            m.id,
            "landmasses",
            "landmass" if o.kind == "continental" else "island",
            "Land",
            m.geometry,
            attrs,
        )
        for i, r in enumerate(m.reaches):
            yield Mark(
                identity(m.id, f"reach/{i}"),
                "landmasses",
                "coast-reach",
                "Coasts",
                r.line,
                {"form": r.form},
                (m.id,),
            )
    for uid, parts in chains.items():
        yield Mark(
            uid, "landmasses", "island-chain", "Land", geo.union_all(parts), {"members": len(parts)}
        )
    yield Mark(identity(g.land.seed, "coast"), "landmasses", "coastline", "Coasts", g.land.coast)
    for water in g.land.waters:
        yield Mark(
            water.id, "oceans", "ocean" if water.open else "inland-sea", "Water", water.geometry
        )


def structure(g: Geology) -> Iterator[Mark]:
    for block in g.structure.blocks:
        yield Mark(
            block.id,
            "provinces",
            "province",
            "Geological structure",
            block.geometry,
            {"crust": block.domain.crust, "strike": block.domain.strike},
        )
    for trace in g.structure.paths:
        route = trace.domain
        yield Mark(
            trace.id,
            "faults",
            kind(route.role),
            "Tectonic systems",
            trace.geometry,
            {"system": str(route.system), "width": route.width, "setting": route.setting.key},
            (route.host,),
            (("Host province", route.host),),
        )


def formations(g: Geology) -> Iterator[Mark]:
    for feature in g.forms.formations:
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
    for ids, (x, y, z, p) in g.summits.established():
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


def magical(g: Geology) -> Iterator[Mark]:
    m = g.magic
    for system in m.fire.systems:
        yield Mark(
            system.id,
            "magic",
            "fire-system",
            "Fire",
            system.axis,
            {"width": system.width},
            (system.host,),
        )
    yield from magic_bodies(g)
    yield from magic_sites(g)


def magic_bodies(g: Geology) -> Iterator[Mark]:
    m = g.magic
    for layer, name, course in (
        (m.fire, "fire-core", "active-vein"),
        (m.greenwood, "greenwood-colony", "greenwood-course"),
        (m.salt, "salt-body", "salt-course"),
        (m.hallowed, "hallowed-ground", "hallowed-boundary"),
        (m.veil, "tear", "veil-seam"),
    ):
        for uid, occ in layer.items():
            site = occ.subject
            source = site.domain
            group = source.model.name
            causes = source.causes + ((source.host,) if source.host else ())
            yield Mark(
                uid,
                "magic",
                name,
                group,
                site.geometry,
                {"quantity": source.model.quantity},
                causes,
                tuple(("Source", c) for c in causes if isinstance(c, UUID)),
            )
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
                    yield Mark(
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
                yield Mark(
                    identity(uid, role),
                    "magic",
                    course,
                    group,
                    geo.MultiLineString(lines),
                    {"form": role},
                    (uid,),
                    (("Part of", uid),),
                )


def magic_sites(g: Geology) -> Iterator[Mark]:
    m = g.magic
    for locus in m.pressure.sources:
        yield Mark(
            locus.id,
            "magic",
            "pressure-source",
            "Pressure",
            geo.Point(locus.centre),
            {"strength": locus.strength, "width": locus.width_m},
        )
    for opening in m.veil.openings:
        links = (("Tear", opening.tear),)
        if opening.partner:
            links = (*links, ("Paired opening", opening.partner))
        yield Mark(
            opening.id,
            "magic",
            "opening",
            "Veil",
            geo.Point(opening.point),
            {"partner": str(opening.partner) if opening.partner else None},
            (opening.tear,),
            links,
        )


def clipped(g: Geology, shape: Geometry) -> Geometry:
    domain = g.land.domain
    if domain.covers(shape):
        return shape
    images = [
        part.intersection(domain) for part in copies(shape, g.land.scale) if part.intersects(domain)
    ]
    return geo.union_all(images)


def airflow(g: Geology, wind: Wind) -> Iterator[Mark]:
    for i, line in enumerate(streamlines(wind, g.scale.bounds, g.seed)):
        points = line.points
        x, y = points.item(-2), points.item(-1)
        back = atan2(points.item(-3) - y, points.item(-4) - x)
        barbs = [
            [(x, y), (x + line.head_m * cos(back + turn), y + line.head_m * sin(back + turn))]
            for turn in (0.45, -0.45)
        ]
        yield Mark(
            identity(g.seed, f"wind/{g.scale.bounds}/{i}"),
            "climate",
            "wind-streamline",
            "Wind",
            geo.MultiLineString([points.tolist(), *barbs]),
            {"relativeSpeed": line.relative_speed, "product": "wind-pattern"},
        )


def currents(g: Geology, ocean: Ocean) -> Iterator[Mark]:
    ground = g.land.ground
    for i, line in enumerate(streamlines(ocean, g.scale.bounds, g.seed)):
        path = ground.offshore(geo.LineString(line.points))
        if path.length:
            yield Mark(
                identity(g.seed, f"current/{g.scale.bounds}/{i}"),
                "oceans",
                "surface-current",
                "Currents",
                path,
                {"relativeStrength": line.relative_speed},
            )
    for passage in ocean.passages:
        yield marine_mark(
            passage, "oceans", "pressure-current" if passage.source else "surface-current"
        )
    for track in ocean.storms:
        yield marine_mark(track, "climate", "pressure-storm-track")


def marine_mark(p: Passage, layer: str, kind: str) -> Mark:
    attrs: Record = {"widthMetres": p.width_m, "relativeStrength": p.strength}
    if p.source:
        attrs["pressureSource"] = str(p.source)
    return Mark(
        p.id,
        layer,
        kind,
        "Pressure" if p.source else "Currents",
        p.path,
        attrs,
        causes=(p.source,) if p.source else (),
        links=(("Pressure source", p.source),) if p.source else (),
    )
