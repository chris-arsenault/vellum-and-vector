"""Fetch real coastlines that teach coast profiles, projected to local metres.

Whole-coast extents come from Natural Earth's 1:10 million land polygons (public domain), whose
outer rings run clockwise, so reversed they keep the land on the left. Regional
stretches of about 50 km come from OpenStreetMap `natural=coastline` (and `natural=reef`
for reef coasts) through the Overpass API (ODbL). Both are analysed offline only and are
never committed: everything lands in `.artifacts/coast-teachers/`. See
docs/shape-profiles.md.

Each output file holds open courses (mainland shore clipped by the window) and closed
rings (islands, reef rims) in metres from the window centre, on a local equirectangular
projection, which is accurate to well under a percent across these windows.
"""

import itertools
import json
import math
import struct
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

from ..topo import REPO_ROOT

DEFAULT = REPO_ROOT / ".artifacts" / "coast-teachers"
NATURAL_EARTH = "https://naturalearth.s3.amazonaws.com/10m_physical/ne_10m_land.zip"
OVERPASS = "https://overpass-api.de/api/interpreter"
EARTH_RADIUS_M = 6_371_000.0
USER_AGENT = "atlas-coast-teachers/1.0"

# One whole-coast window (Natural Earth) and one regional window (OSM) per Earth profile:
# (south, west, north, east) in degrees.
REACHES = {
    "fjord": {
        "world": (58.0, 4.0, 64.0, 12.0),
        "region": (61.0, 4.8, 61.45, 5.75),
        "about": "Western Norway; Sognefjord mouth",
    },
    "skerry": {
        "world": (57.6, 10.8, 60.5, 19.8),
        "region": (59.25, 18.45, 59.55, 19.0),
        "about": "Bohuslän to Stockholm; Stockholm outer archipelago",
    },
    "ria": {
        "world": (41.8, -9.6, 43.9, -7.4),
        "region": (42.25, -9.05, 42.65, -8.6),
        "about": "Galicia; Rías de Arousa and Pontevedra",
    },
    "dalmatian": {
        "world": (42.4, 13.5, 45.4, 18.6),
        "region": (43.85, 14.85, 44.3, 15.45),
        "about": "Croatian coast; Zadar and Dugi Otok",
    },
    "headland": {
        "world": (47.2, -5.3, 49.0, -1.8),
        "region": (49.95, -5.8, 50.3, -5.2),
        "about": "Brittany; West Cornwall",
    },
    "barrier": {
        "world": (33.3, -79.5, 37.5, -75.2),
        "region": (35.05, -75.95, 35.5, -75.45),
        "about": "Carolinas; Outer Banks at Hatteras",
    },
    "cliffed": {
        "world": (34.3, -123.3, 38.2, -119.9),
        "region": (35.75, -121.95, 36.2, -121.45),
        "about": "Central California; Big Sur",
    },
    "reef": {
        "world": (-18.2, -152.2, -16.2, -148.8),
        "region": (-16.6, -151.88, -16.38, -151.62),
        "about": "Society Islands; Bora Bora",
    },
}


def fetch(url, data=None, attempts=4):
    for attempt in range(attempts):
        try:
            request = urllib.request.Request(
                url, data=data, headers={"User-Agent": USER_AGENT}
            )
            with urllib.request.urlopen(request, timeout=180) as response:
                return response.read()
        except (OSError, urllib.error.URLError) as error:
            if attempt == attempts - 1:
                raise
            print(f"  retry after {error}")
            time.sleep(10 * (attempt + 1))


def natural_earth_lines():
    """Outer rings of the land polygons, turned so the land lies on their left."""
    cache = DEFAULT / "raw" / "ne_10m_land.zip"
    if not cache.exists():
        cache.parent.mkdir(parents=True, exist_ok=True)
        cache.write_bytes(fetch(NATURAL_EARTH))
    with zipfile.ZipFile(cache) as archive:
        name = next(n for n in archive.namelist() if n.endswith(".shp"))
        shp = archive.read(name)
    lines, offset = [], 100
    while offset < len(shp):
        _, length = struct.unpack(">ii", shp[offset : offset + 8])
        body = shp[offset + 8 : offset + 8 + 2 * length]
        offset += 8 + 2 * length
        if struct.unpack("<i", body[:4])[0] != 5:
            continue
        parts, points = struct.unpack("<ii", body[36:44])
        starts = list(struct.unpack(f"<{parts}i", body[44 : 44 + 4 * parts])) + [points]
        base = 44 + 4 * parts
        coords = struct.unpack(f"<{2 * points}d", body[base : base + 16 * points])
        for a, b in itertools.pairwise(starts):
            ring = [(coords[2 * i], coords[2 * i + 1]) for i in range(a, b)]
            area = sum(p[0] * q[1] - q[0] * p[1] for p, q in itertools.pairwise(ring))
            if area < 0:  # clockwise: an outer ring; holes are inland water, not coast
                lines.append(ring[::-1])
    return lines


def overpass_lines(box, reef):
    s, w, n, e = box
    query = f'[out:json][timeout:170];(way["natural"="coastline"]({s},{w},{n},{e});'
    if reef:
        query += f'way["natural"="reef"]({s},{w},{n},{e});'
    query += ");out geom;"
    reply = json.loads(
        fetch(OVERPASS, urllib.parse.urlencode({"data": query}).encode())
    )
    lines, reefs = [], []
    for element in reply["elements"]:
        coords = [(p["lon"], p["lat"]) for p in element.get("geometry", [])]
        if len(coords) < 2:
            continue
        (reefs if element.get("tags", {}).get("natural") == "reef" else lines).append(
            coords
        )
    return join(lines), reefs


def join(lines):
    """Chain OSM coastline ways end to start into the longest courses they form."""
    by_start = {}
    for line in lines:
        by_start.setdefault(line[0], []).append(line)
    used, joined = set(), []
    for line in lines:
        if id(line) in used:
            continue
        used.add(id(line))
        course = list(line)
        while course[-1] in by_start and course[-1] != course[0]:
            nxt = next((l for l in by_start[course[-1]] if id(l) not in used), None)
            if nxt is None:
                break
            used.add(id(nxt))
            course.extend(nxt[1:])
        joined.append(course)
    # Second pass: prepend chains that end where another starts.
    merged = True
    while merged:
        merged = False
        heads = {c[0]: i for i, c in enumerate(joined) if c[0] != c[-1]}
        for i, course in enumerate(joined):
            j = heads.get(course[-1])
            if course[0] != course[-1] and j is not None and j != i:
                joined[i] = course + joined[j][1:]
                joined.pop(j)
                merged = True
                break
    return joined


def project(box):
    s, w, n, e = box
    lat0, lon0 = (s + n) / 2, (w + e) / 2
    k = math.cos(math.radians(lat0))

    def to_m(p):
        return (
            math.radians(p[0] - lon0) * k * EARTH_RADIUS_M,
            math.radians(p[1] - lat0) * EARTH_RADIUS_M,
        )

    return to_m


def clip(line, box):
    """Split a course where it leaves the window; keep the pieces inside."""
    s, w, n, e = box
    inside = lambda p: w <= p[0] <= e and s <= p[1] <= n
    pieces, current = [], []
    for p in line:
        if inside(p):
            current.append(p)
        elif current:
            pieces.append(current)
            current = []
    if current:
        pieces.append(current)
    return [p for p in pieces if len(p) >= 2]


def teacher(profile, extent, box, lines, reefs=()):
    to_m = project(box)
    courses, rings = [], []
    for line in lines:
        closed = line[0] == line[-1] and len(line) > 3
        s, w, n, e = box
        if closed and all(w <= p[0] <= e and s <= p[1] <= n for p in line):
            rings.append([to_m(p) for p in line])
            continue
        for piece in clip(line, box):
            courses.append([to_m(p) for p in piece])
    reef_rings = [[to_m(p) for p in r] for r in reefs if len(r) > 3]
    return {
        "profile": profile,
        "extent": extent,
        "about": REACHES[profile]["about"],
        "box": box,
        "source": "Natural Earth 10m land"
        if extent == "world"
        else "OpenStreetMap (ODbL)",
        "courses": courses,
        "rings": rings,
        "reefs": reef_rings,
    }


def generated(path, extent):
    """A published V2 map's landmasses (GeoJSON lines from PostGIS, rings forced
    anticlockwise so land lies on the left) as a shore. A region's frame edges are not
    coast: segments along the extreme lines of its land are cut out."""
    polys = []
    for line in Path(path).read_text().splitlines():
        g = json.loads(line)
        polys.extend([g["coordinates"]] if g["type"] == "Polygon" else g["coordinates"])
    xs = [p[0] for poly in polys for ring in poly for p in ring]
    ys = [p[1] for poly in polys for ring in poly for p in ring]
    frame = (min(xs), min(ys), max(xs), max(ys))
    tol = 1e-6 * max(frame[2] - frame[0], frame[3] - frame[1])

    def on_frame(a, b):
        return any(
            abs(a[k] - v) < tol and abs(b[k] - v) < tol
            for k, v in ((0, frame[0]), (0, frame[2]), (1, frame[1]), (1, frame[3]))
        )

    courses, rings = [], []
    for poly in polys:
        for ring in poly:
            ring = [tuple(p[:2]) for p in ring]
            if extent == "world" or not any(
                on_frame(a, b) for a, b in itertools.pairwise(ring)
            ):
                area = (
                    abs(
                        sum(
                            p[0] * q[1] - q[0] * p[1]
                            for p, q in itertools.pairwise(ring)
                        )
                    )
                    / 2
                )
                (courses if area > 1e10 else rings).append(ring)
                continue
            current = [ring[0]]
            for a, b in itertools.pairwise(ring):
                if on_frame(a, b):
                    if len(current) > 1:
                        courses.append(current)
                    current = [b]
                else:
                    current.append(b)
            if len(current) > 1:
                courses.append(current)
    return {
        "profile": "v2:" + Path(path).stem,
        "extent": extent,
        "about": Path(path).stem,
        "box": frame,
        "source": "local atlas",
        "courses": courses,
        "rings": rings,
        "reefs": [],
    }


def collect(out, only, exported=None):
    out.mkdir(parents=True, exist_ok=True)
    if exported:
        path, extent = exported
        if extent not in ("world", "region"):
            raise ValueError("Choose world or region")
        shore = generated(path, extent)
        target = out / f"v2-{Path(path).stem}-{extent}.json"
        target.write_text(json.dumps(shore))
        return [target]
    ne = natural_earth_lines()
    manifest = []
    for profile, reach in REACHES.items():
        if only and profile not in only:
            continue
        world = teacher(profile, "world", reach["world"], ne)
        (out / f"{profile}-world.json").write_text(json.dumps(world))
        target = out / f"{profile}-region.json"
        if not target.exists():
            print(f"{profile}: overpass")
            lines, reefs = overpass_lines(reach["region"], profile == "reef")
            target.write_text(
                json.dumps(teacher(profile, "region", reach["region"], lines, reefs))
            )
            time.sleep(5)
        region = json.loads(target.read_text())
        for t in (world, region):
            manifest.append(
                {k: t[k] for k in ("profile", "extent", "about", "box", "source")}
                | {
                    "courses": len(t["courses"]),
                    "rings": len(t["rings"]),
                    "reefs": len(t["reefs"]),
                }
            )
    (out / "manifest.json").write_text(json.dumps(manifest, indent=1))
    for m in manifest:
        print(
            f"{m['profile']:>10} {m['extent']:>6}: {m['courses']} courses, {m['rings']} rings, {m['reefs']} reefs"
        )

    return [out / "manifest.json"]
