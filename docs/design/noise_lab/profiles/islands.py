"""Cut real island chains that teach the chain forms, projected to local metres.

Whole chains come from the cached Natural Earth 1:10 million land polygons (public domain). Atoll rings, too fine for Natural Earth, come from
OpenStreetMap `natural=coastline` through the Overpass API (ODbL). Every island lying
wholly inside a window is kept as a closed ring; land the window cuts is mainland and is
left out. Both are analysed offline only and never committed: everything lands in
`.artifacts/chain-teachers/`. See docs/shape-profiles.md.

Each output file holds `rings` in metres from the window centre, on a local
equirectangular projection.
"""

import json
import time

from ..topo import REPO_ROOT
from . import coasts as coast

DEFAULT = REPO_ROOT / ".artifacts" / "chain-teachers"

# Per chain form, its teachers: (name, source, (south, west, north, east) in degrees, about).
CHAINS = {
    "arc": [
        (
            "antilles",
            "ne",
            (11.9, -63.2, 18.6, -59.75),
            "Lesser Antilles, Grenada to Anguilla (Barbados left out: forearc, not arc)",
        ),
        (
            "kurils",
            "ne",
            (43.6, 145.6, 50.9, 156.8),
            "Kuril Islands, Shikotan to Shumshu",
        ),
    ],
    "hotspot": [
        (
            "hawaii",
            "ne",
            (18.5, -180.0, 29.0, -154.5),
            "Hawaiian Islands, Hawaiʻi to Kure",
        ),
        (
            "society",
            "ne",
            (-18.2, -152.2, -16.2, -148.8),
            "Society Islands, Mehetia to Maupiti",
        ),
    ],
    "barrier": [
        (
            "frisian",
            "ne",
            (53.2, 4.6, 54.0, 9.0),
            "West and East Frisian Islands, Texel to Wangerooge",
        ),
        (
            "outerbanks",
            "ne",
            (34.5, -76.8, 36.5, -75.3),
            "Outer Banks, Core Banks to Bodie Island",
        ),
    ],
    "atoll": [
        ("huvadhu", "osm", (0.1, 72.85, 0.98, 73.6), "Huvadhu Atoll, Maldives"),
        ("malenorth", "osm", (4.12, 73.3, 4.75, 73.65), "North Malé Atoll, Maldives"),
    ],
    "drowned": [
        (
            "archipelago-sea",
            "ne",
            (59.7, 21.0, 60.6, 22.8),
            "Archipelago Sea, south-west Finland",
        ),
        ("mergui", "ne", (9.5, 97.4, 13.0, 98.8), "Mergui Archipelago, Myanmar"),
    ],
}


def islands(lines, box):
    """The closed rings lying wholly inside the window, in metres."""
    s, w, n, e = box
    to_m = coast.project(box)
    rings = []
    for line in lines:
        if line[0] != line[-1] or len(line) < 4:
            continue
        if all(w <= p[0] <= e and s <= p[1] <= n for p in line):
            rings.append([to_m(p) for p in line])
    return rings


def collect(out, only):
    out.mkdir(parents=True, exist_ok=True)
    ne = None
    manifest = []
    for form, teachers in CHAINS.items():
        if only and form not in only:
            continue
        for name, source, box, about in teachers:
            target = out / f"{form}-{name}.json"
            if source == "ne":
                if ne is None:
                    ne = [
                        l + [l[0]] if l[0] != l[-1] else l
                        for l in coast.natural_earth_lines()
                    ]
                rings = islands(ne, box)
                origin = "Natural Earth 10m land"
            elif target.exists():
                rings = json.loads(target.read_text())["rings"]
                origin = "OpenStreetMap (ODbL)"
            else:
                print(f"{form} {name}: overpass")
                lines, _ = coast.overpass_lines(box, False)
                rings = islands(lines, box)
                origin = "OpenStreetMap (ODbL)"
                time.sleep(5)
            teacher = {
                "profile": form,
                "name": name,
                "about": about,
                "box": box,
                "source": origin,
                "courses": [],
                "rings": rings,
            }
            target.write_text(json.dumps(teacher))
            manifest.append(
                {k: teacher[k] for k in ("profile", "name", "about", "box", "source")}
                | {"rings": len(rings)}
            )
            print(f"{form:>8} {name:>16}: {len(rings)} islands ({origin})")
    (out / "manifest.json").write_text(json.dumps(manifest, indent=1))

    return [out / "manifest.json"]
