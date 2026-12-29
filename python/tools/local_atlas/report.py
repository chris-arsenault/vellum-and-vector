"""Count published features and make overview, thematic and settlement pictures."""

from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from statistics import fmean

from pydantic import TypeAdapter

from atlas.contracts import MapRef
from atlas.maps.geometry import Position

from .client import ROWS, Descriptor, Feature, Layer, MapReader, compact, wire, write
from .layers import hydrology_overview, overlay, theme
from .picture import Box, Canvas, Frame, Stroke, Surface, extent, union
from .relief import surface
from .streets import PLAN, REAL_SCALE, ROOFS, Drawn, symbol
from .symbols import Layer as Order

# The colour around a city drawn over its land cover.
PAPER = "#f3f1e9"
OUTCROP = (Stroke(4.5, "#fff2db"), Stroke(2, "#743e24"))
# The metres across each settlement view, or the least it shows around a small settlement.
CITY_WIDTH = 1500
DISTRICT_WIDTH = 500
CENTRE_WIDTH = 450
TOWN_WIDTH = 250


def annal(f: Feature) -> str | None:
    name = f.name or "unnamed"
    match f.kind:
        case "sovereignty":
            status = f.text("status")
            return f"  realm {name}" + (f" ({status})" if status else "")
        case "settlement" if f.number("goodsTradedPerYear") > 0:
            return f"  town {name} trades {f.number('goodsTradedPerYear')} goods a year"
        case "societyEvent":
            event, era = f.text("eventKind", "event"), f.text("era", "?")
            casualties, displaced = f.number("casualties"), f.number("displaced")
            refuge = " to a town" if f.attributes.get("refugeAt") is not None else ""
            return f"  {event} at {era}: {casualties} died, {displaced} fled{refuge}"
        case _:
            return None


@dataclass
class Album:
    """The pictures of one map, written as they are made."""

    atlas: MapReader
    descriptor: Descriptor
    directory: Path
    written: list[Path] = field(default_factory=list[Path], init=False)

    @property
    def frame(self) -> Frame:
        """The whole map, filling the picture."""
        return Frame.around(self.descriptor.bounds, self.descriptor.aspect)

    def relief(self, layer: Layer) -> Surface:
        m = self.descriptor
        image = surface(self.atlas.asset(m.reference, layer), layer, m.profile)
        return Surface(image, layer.bounds, m.footprint)

    def interior(self) -> Position | None:
        """A point inside the map's footprint, found by the map's own server."""
        m = self.descriptor
        result = self.atlas.call(
            "read",
            "geometries",
            wire(m.reference),
            m.primary_space_id,
            [{"operation": "interior", "geometry": m.footprint.model_dump(mode="json")}],
        )
        found = ROWS.validate_python(result)[0]
        if found["kind"] != "position":
            return None
        return TypeAdapter(Position).validate_python(found["value"])

    def save(self, canvas: Canvas, name: str, base: Surface | None = None) -> None:
        path = self.directory / f"{name}.png"
        canvas.save(path, base)
        self.written.append(path)


@dataclass
class Town:
    buildings: list[Box] = field(default_factory=list[Box])
    addressed: int = 0


@dataclass
class Report:
    descriptor: Descriptor
    counts: dict[tuple[str, str], Counter[str]] = field(
        default_factory=dict[tuple[str, str], Counter[str]]
    )
    towns: dict[str, Town] = field(default_factory=dict[str, Town])
    city: list[Box] = field(default_factory=list[Box])
    things: list[Drawn] = field(default_factory=list[Drawn])
    annals: list[str] = field(default_factory=list[str])
    layers: dict[str, list[Feature]] = field(default_factory=dict[str, list[Feature]])
    exposures: list[Feature] = field(default_factory=list[Feature])
    refined: bool = False

    @property
    def real(self) -> bool:
        return self.descriptor.real_scale is not None

    def record(self, space: str, f: Feature) -> None:
        self.counts.setdefault((space, f.layer_id), Counter())[f.kind] += 1
        if space != self.descriptor.primary_space_id:
            return
        if f.kind in ROOFS or (f.kind == "building" and f.number("occupants") > 0):
            name = f.text("settlement", self.descriptor.name)
            town = self.towns.setdefault(name, Town())
            town.buildings.append(extent(f.geometry))
            if f.text("address") or (
                f.attributes.get("route") is not None and f.attributes.get("entrance") is not None
            ):
                town.addressed += 1
        if f.kind in ("cityBlock", "district"):
            self.city.append(extent(f.geometry))
        if f.kind == "outcrop":
            self.exposures.append(f)
        if line := annal(f):
            self.annals.append(line)
        if layer := theme(f):
            self.layers.setdefault(layer, []).append(f)
        if f.attributes.get("refinedApproach") is True:
            self.refined = True
        if style := symbol(REAL_SCALE if self.real else PLAN, f):
            self.things.append(Drawn(f, style))

    def summary(self) -> str:
        m = self.descriptor
        w, s, e, n = m.bounds
        lines = [
            f"{m.name}  {compact(wire(m.reference))}",
            f"{(e - w) / 1000:.2f} \N{MULTIPLICATION SIGN} {(n - s) / 1000:.2f} km",
        ]
        for name, town in self.towns.items():
            lines.append(
                f"{name}: {town.addressed} of {len(town.buildings)} occupied buildings have a street address"
            )
        for space in m.spaces:
            layers = [item for item in m.layers if item.space_id == space.id]
            rasters = sum(item.source["kind"] == "raster" for item in layers)
            floor = space.frame.get("floor") or "surface"
            lines.append(f"\nSpace {floor} ({space.id}): {rasters} raster layers")
            for layer in layers:
                counts = self.counts.get((space.id, layer.id))
                if counts and layer.source["kind"] == "vector":
                    lines.append(
                        f"  {layer.name}: " + ", ".join(f"{k} {v}" for k, v in counts.items())
                    )
        if self.annals:
            lines.extend(["\nRealms and events:", *self.annals])
        return "\n".join(lines)

    def pictures(self, atlas: MapReader, directory: Path) -> list[Path]:
        if self.real and self.refined:
            self.things = [thing for thing in self.things if not thing.regional()]
        self.things.sort(key=lambda thing: thing.style.layer)
        album = Album(atlas, self.descriptor, directory)
        terrain = next((item for item in self.descriptor.layers if item.id == "terrain"), None)
        base = album.relief(terrain) if terrain else None
        self.whole(album, base)
        if base:
            self.themes(album, base)
        if self.city:
            self.city_sheets(album, base)
        if self.towns:
            self.town_sheets(album, base)
        return album.written

    def streets(self, canvas: Canvas) -> Canvas:
        for thing in self.things:
            thing.draw(canvas)
        return canvas

    def whole(self, album: Album, base: Surface | None) -> None:
        """The map itself: water and outcrops over generated geology, or every street symbol."""
        if base and self.descriptor.geological and not self.real:
            canvas = Canvas(album.frame)
            hydrology_overview(canvas, self.layers.get("hydrology", []))
            for f in self.exposures:
                for line in OUTCROP:
                    line.draw(canvas, f.geometry)
        else:
            margin = 0.04 if self.real else 0
            canvas = self.streets(Canvas(Frame.around(self.descriptor.bounds, margin=margin)))
        album.save(canvas, "map", base)

    def themes(self, album: Album, base: Surface) -> None:
        for name, features in sorted(self.layers.items()):
            canvas = Canvas(album.frame)
            overlay(canvas, name, features)
            album.save(canvas, f"layer-{name}", base)

    def city_sheets(self, album: Album, base: Surface | None) -> None:
        m = self.descriptor
        city = union(self.city)
        cover = None if self.real else m.land_cover
        if cover:
            relief = base if base and cover.id == "terrain" else album.relief(cover)
            whole = Frame.around(m.bounds, max(0.5, min(2, m.aspect)))
            close = Frame.around(city, margin=0.14, least=CITY_WIDTH)
            album.save(self.streets(Canvas(whole, background=PAPER)), "city", relief)
            album.save(self.streets(Canvas(close, background=PAPER)), "city-close", relief)
        else:
            frame = Frame.around(city, margin=0.05, least=CITY_WIDTH)
            album.save(self.streets(Canvas(frame)), "city")
        if self.real and any(t.style.layer == Order.BUILDING for t in self.things):
            self.district_detail(album)

    def district_detail(self, album: Album) -> None:
        """A street-scale view around a point well inside the map."""
        if point := album.interior():
            frame = Frame(point[0], point[1], DISTRICT_WIDTH)
            album.save(self.streets(Canvas(frame)), "district-detail")

    def town_sheets(self, album: Album, base: Surface | None) -> None:
        """The town with the most buildings, whole and at its centre."""
        boxes = max(reversed(self.towns.values()), key=lambda t: len(t.buildings)).buildings
        # A street-scale sheet can be smaller than either standard town view.
        sheet = Frame.around(self.descriptor.bounds)
        town = Frame.around(union(boxes), margin=0.08, least=TOWN_WIDTH)
        smaller = min(sheet, town, key=lambda frame: frame.width)
        album.save(self.streets(Canvas(smaller)), "town", base)
        if sheet.width < CENTRE_WIDTH:
            centre = Frame.around(union(boxes), margin=0.2)
        else:
            x = fmean((b[0] + b[2]) / 2 for b in boxes)
            y = fmean((b[1] + b[3]) / 2 for b in boxes)
            centre = Frame(x, y, CENTRE_WIDTH)
        album.save(self.streets(Canvas(centre)), "town-centre", base)


def report(atlas: MapReader, ref: MapRef, directory: Path) -> None:
    raw = atlas.open(ref)
    m = Descriptor.model_validate(raw)
    write(directory / "map.json", raw)
    result = Report(m)
    for space in m.spaces:
        for row in atlas.pages(ref, space.id):
            result.record(space.id, Feature.model_validate(row))
    summary = result.summary()
    (directory / "summary.txt").write_text(summary + "\n")
    print(summary)
    paths = result.pictures(atlas, directory)
    print(f"\nWritten to {directory}")
    for path in paths:
        print(f"picture {path}")
