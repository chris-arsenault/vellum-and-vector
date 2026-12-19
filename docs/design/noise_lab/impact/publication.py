"""Check the actual in-memory GIS projections before storage. No database or remote host."""

from collections import Counter, defaultdict
from types import SimpleNamespace
from unittest.mock import patch

import numpy as np
from atlas.generation import geology_features, geology_rasters
from atlas.generation.copperhead.catalogues.magic.fire import ACTIVE
from atlas.generation.copperhead.processes.world import World, geology_fields
from atlas.generation.copperhead.products.effects import PUBLIC
from shapely import Point


def validate(catalog):
    for item in catalog:
        if not item.bands and not item.vectors:
            raise ValueError(f"No GIS projection for {item.key}")
    for values in (
        [e.key for e in catalog],
        [b.id for e in catalog for b in e.bands],
        [e.channel(b) for e in catalog for b in e.bands],
        [v for e in catalog for v in e.vectors],
    ):
        duplicates = [k for k, n in Counter(values).items() if n > 1]
        if duplicates:
            raise ValueError(f"Multiple owners for {duplicates}")


def addressable(g, result):
    """Existing world identities must survive projection when visible on this map."""
    m = g.magic
    for key, records in (
        ("land", g.land.land),
        ("land", g.land.waters),
        ("provinces", g.structure.blocks),
        ("systems", g.structure.paths),
        ("formations", g.forms.formations),
    ):
        for item in records:
            yield key, item.id, item.geometry
    for key, layer in (
        ("fire.energy", m.fire),
        ("greenwood.vitality", m.greenwood),
        ("salt.deposit", m.salt),
        ("hallowed.sanctity", m.hallowed),
        ("veil.tear", m.veil),
    ):
        for uid, occ in layer.items():
            yield key, uid, occ.subject.geometry
    for source in m.pressure.sources:
        yield "pressure.sources", source.id, Point(source.centre)
    for system in m.fire.systems:
        yield "fire.energy", system.id, system.axis
    for opening in m.veil.openings:
        yield "veil.tear", opening.id, Point(opening.point)
    for key, records in (
        ("ocean.surface", result.ocean.passages),
        ("ocean.storms", result.ocean.storms),
    ):
        for item in records:
            yield key, item.id, item.path


def audit(g, result):
    validate(PUBLIC)
    seen = []

    def collect(writer, header, key, *args):
        seen.append(key)

    # Execute production sampling, masking and native encoders. Replace only the
    # final storage write. Empty vector collections are legitimate on a crop.
    with patch.object(geology_rasters, "publish_raster", collect):
        geology_rasters.rasters(
            None, SimpleNamespace(bounds=list(g.scale.bounds)), g, result
        )
    vectors = Counter()
    ids = defaultdict(set)
    errors = []
    for key, mark in geology_features.projections(g, result):
        if not geology_features.clipped(g, mark.geometry).is_empty:
            vectors[key] += 1
            if mark.id in ids[key]:
                errors.append(f"Duplicate {key} feature {mark.id}")
            ids[key].add(mark.id)
    for key, uid, geometry in addressable(g, result):
        if uid not in ids[key] and not geology_features.clipped(g, geometry).is_empty:
            errors.append(f"Missing {key} feature {uid}")
    required = {band.id for e in PUBLIC for band in e.bands}
    if g.movement is None:
        required -= {
            b.id for e in PUBLIC if e.key == "veil.displacement" for b in e.bands
        }
    if not g.domain.difference(g.land.surface).area:
        required.discard("raster:sea-temperature")
    errors.extend(f"Missing raster {key}" for key in sorted(required - set(seen)))
    errors.extend(
        f"Unowned raster {key}"
        for key in sorted(set(seen) - {b.id for e in PUBLIC for b in e.bands})
    )
    errors.extend(f"Duplicate raster {k}" for k, n in Counter(seen).items() if n > 1)
    # Compare the represented quantity and the quantity used by the consumer
    # at the same resolution. Preserve source identity and the land mask.
    grid = result.atmosphere.wind.grid
    heat = next(
        values for key, values, _ in geology_fields(g) if key == "fire.energy.active"
    )
    exposed = grid.strongest(
        g.terrain.grid,
        np.where(g.terrain.heights >= 0, heat, 0.0),
        wraps=g.scale.cylindrical,
    )
    active = World.realized(g, result).ask(ACTIVE, grid)
    missing = np.abs(exposed - active)
    hidden = int(np.count_nonzero(missing > 0.01))
    if hidden:
        errors.append(
            f"Fire energy differs from active geothermal forcing at {hidden} stations"
        )
    return {"rasters": seen, "features": dict(vectors), "violations": errors}
