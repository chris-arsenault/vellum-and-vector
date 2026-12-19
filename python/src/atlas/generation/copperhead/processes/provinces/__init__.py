"""Establish geological structure on accepted land and water."""

from dataclasses import replace
from math import atan2

import atlas_native
from shapely import LineString

from atlas.generation.copperhead.arrays import identity, key
from atlas.generation.copperhead.catalogues.tectonics import SUBDUCTION
from atlas.generation.copperhead.contacts import band
from atlas.generation.copperhead.families.provinces import province
from atlas.generation.copperhead.families.resolution import Family
from atlas.generation.copperhead.families.systems import PathSystem, route
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.provinces import Block, Structure, Trace
from atlas.generation.copperhead.spatial import area, crop, union
from atlas.generation.materials.crust import CRUSTS

from . import continental, marine
from .controls import Controls, Declaration, Instructions
from .regional import develop
from .terrain import InheritedGround
from .terrain import develop as substrate

__all__ = [
    "DEFAULT_CONTROLS",
    "EMPTY",
    "Controls",
    "Declaration",
    "InheritedGround",
    "Instructions",
    "apply",
    "region",
    "substrate",
    "world",
]


def declarations(
    land: Continents, seed: int, instructions: Instructions
) -> tuple[list[Block], list[Trace]]:
    pins = list(instructions.pins)
    courses = list(instructions.courses)
    for d in instructions.declarations:
        g = d.shape
        strike = 0.0
        if isinstance(g, LineString):
            if not land.surface.covers(g):
                raise ValueError("Course outside accepted land")
            a, b = g.coords[0], g.coords[-1]
            strike = atan2(b[1] - a[1], b[0] - a[0])
            courses.append(
                route(
                    PathSystem(identity(d.id, "guided"), d.id, SUBDUCTION),
                    g,
                    d.width,
                    "guide",
                    pinned=True,
                )
            )
            g = area(
                band(g, d.width, 0.55, key(d.id, str(seed)), land.scale.detail).intersection(
                    land.surface
                )
            )
        pins.append(province(d.id, d.id, g, d.crust, strike, pinned=True))
    return pins, courses


def apply(
    land: Continents, seed: int, blocks: list[Block], paths: list[Trace], instructions: Instructions
) -> None:
    pins, courses = declarations(land, seed, instructions)
    if not pins and not courses:
        return
    locked = [p for p in blocks if p.pinned]
    for p in pins:
        g = p.geometry
        domain = (
            land.domain.difference(land.surface) if CRUSTS[p.domain.crust].marine else land.surface
        )
        if not g.is_valid or g.area <= 0 or g.difference(domain).area > 0:
            raise ValueError("Province outside its accepted land or water")
        if any(p.id == a.id or a.geometry.intersection(g).area > 0 for a in locked):
            raise ValueError("Conflicting protected provinces")
        locked.append(replace(p, pinned=True))
    if pins:
        protected = union(p.geometry for p in pins)
        pinned_ids = {pin.id for pin in pins}
        free: list[Block] = []
        for block in blocks:
            part = area(block.geometry.difference(protected))
            if part.is_empty:
                continue
            uid = identity(block.id, "remainder") if block.id in pinned_ids else block.id
            free.append(replace(block, id=uid, body=part, centre=part.representative_point()))
        blocks[:] = [*free, *locked[-len(pins) :]]
        # A paired trench must never survive the removal of its parent arc.
        displaced = {
            t.domain.system
            for t in paths
            if t.domain.host in pinned_ids or protected.intersects(t.geometry)
        }
        if any(t.pinned and t.domain.system in displaced for t in paths):
            raise ValueError("Conflicting protected course")
        paths[:] = [t for t in paths if t.domain.system not in displaced]
    apply_courses(land, paths, courses)


def apply_courses(land: Continents, paths: list[Trace], courses: list[Trace]) -> None:
    for t in courses:
        role = t.domain.role
        domain = land.domain.difference(land.surface) if role.submerged else land.surface
        if (
            t.geometry.length <= 0
            or not domain.covers(t.geometry)
            or any(a.id == t.id and a.pinned for a in paths)
        ):
            raise ValueError("Conflicting or unsupported course")
        paths[:] = [p for p in paths if p.id != t.id]
        paths.append(replace(t, pinned=True))


DEFAULT_CONTROLS = Controls()
EMPTY = Instructions()


def world(
    seed: int,
    land: Continents,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = EMPTY,
    *,
    roll: int = 0,
) -> Structure:
    source = atlas_native.process_seeds(seed, b"", [("geological-structure", roll)])[0]
    blocks: list[Block] = []
    paths: list[Trace] = []
    s = land.scale
    for m in land.land:
        g = marine.chart(m.geometry, s)
        start = len(blocks)
        provinces, routes = continental.compose(replace(m, geometry=g), source, s, controls)
        blocks.extend(provinces)
        paths.extend(routes)
        if g is not m.geometry:
            for i in range(start, len(blocks)):
                part = crop(blocks[i].geometry, s)
                blocks[i] = replace(blocks[i], body=part, centre=part.representative_point())
    marine.compose(land, source, controls, blocks, paths)
    apply(land, source, blocks, paths, instructions)
    return Structure(source, s, s, Family(subjects=tuple(blocks)), Family(subjects=tuple(paths)))


def region(
    parent: Structure,
    land: Continents,
    controls: Controls = DEFAULT_CONTROLS,
    instructions: Instructions = EMPTY,
) -> Structure:

    blocks, paths = develop(parent, land, controls)
    apply(land, parent.seed, blocks, paths, instructions)
    return Structure(
        parent.seed,
        land.scale,
        parent.chart,
        Family(subjects=tuple(blocks)),
        Family(subjects=tuple(paths)),
        exterior_break=parent.shelf_break.exterior(land.domain),
    )
