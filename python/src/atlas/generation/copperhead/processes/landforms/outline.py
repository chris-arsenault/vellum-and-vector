"""Shape the actual footprint, retaining inherited boundaries outside the finer band."""

from dataclasses import replace

from shapely import Polygon
from shapely.geometry.polygon import orient

from atlas.generation.copperhead import forms
from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.landforms.profiles import Profile
from atlas.generation.copperhead.families.landforms import outline
from atlas.generation.copperhead.products.continents import Continents
from atlas.generation.copperhead.products.landforms import Feature, Group, Section
from atlas.generation.copperhead.spatial import Geometry, area, coords, polygons, union


def shape(
    seed: int, land: Continents, features: list[Feature], prior: float | None = None
) -> list[Feature]:
    courses: list[forms.Outline] = []
    bands: list[tuple[int, float, float]] = []
    profiles: dict[str, Profile] = {}
    indices: dict[str, int] = {}
    owners: list[int] = []
    originals: list[Geometry] = []
    components: list[list[Polygon]] = []
    ring_ids: list[int] = []
    detail = land.scale.detail
    for i, s in enumerate(features):
        body = s.geometry if s.body is not None else outline(s)
        originals.append(body)
        components.append(polygons(body))
        profile = s.domain.profile
        if profile is None or s.pinned or s.domain.embedded:
            continue
        broad = profile.coarsest(s.domain.width)
        if prior is not None:
            broad = min(broad, 2 * prior)
        if broad < 2 * detail:
            continue
        profiles[profile.key] = profile
        index = indices.setdefault(profile.key, len(indices))
        for j, p in enumerate(components[i]):
            # Detached remnants have their own width, independent of the main belt.
            upper = min(broad, profile.coarsest(4 * p.area / p.length))
            if upper < 2 * detail:
                continue
            ring = orient(p, sign=-1.0 if s.domain.model == Section.BASIN else 1.0).exterior
            if prior and (ring.distance(land.domain) > broad or p.area < detail**2):
                continue
            courses.append(
                (
                    coords(ring)[:-1],
                    True,
                    [(0.0, ring.length, index, key(s.id, f"outline/{j}"), s.domain.bearing)],
                )
            )
            bands.append((1, detail, upper))
            ring_ids.append(j)
            owners.append(i)
    if courses:
        lines, detached = forms.shape(
            seed,
            ("formation.margin", "formation.field"),
            [p.shape.to_packed(1.0) for p in profiles.values()],
            bands,
            courses,
            [],
        )
        replacements: dict[tuple[int, int], Geometry] = {}
        for i, j, line in zip(owners, ring_ids, lines, strict=True):
            if len(line) >= 3:
                holes = [coords(h) for h in components[i][j].interiors]
                replacements[i, j] = area(Polygon(line, holes))
        additions: dict[int, list[Geometry]] = {}
        for j, line in detached:
            if len(line) >= 3:
                additions.setdefault(owners[j], []).append(area(Polygon(line)))
        for i in set(owners):
            body = union(replacements.get((i, j), p) for j, p in enumerate(components[i]))
            if i in additions:
                extra = union(additions[i])
                body = (
                    area(body.difference(extra))
                    if features[i].domain.model == Section.BASIN
                    else union((body, extra))
                )
            originals[i] = body
    result: list[Feature] = []
    for s, body in zip(features, originals, strict=True):
        if not s.pinned and not s.domain.embedded and s.domain.group != Group.IMPACT:
            if s.domain.marine:
                body = area(body.difference(land.surface))
            elif prior is None:
                body = area(body.intersection(land.surface))
            else:
                body = area(union([body.difference(land.domain), body.intersection(land.surface)]))
        result.append(replace(s, body=body))
    return result
