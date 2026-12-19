"""Count published features and make overview, thematic and settlement pictures."""

from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
from statistics import fmean

from pydantic import TypeAdapter

from atlas.contracts import MapRef
from atlas.maps.geometry import Position

from .client import ROWS, Descriptor, Feature, Layer, MapReader, compact, wire, write
from .layers import hydrology, overlay, theme
from .picture import Box, Canvas, Frame, Surface, extent, union
from .relief import surface
from .streets import ROOFS, Drawn, symbol
from .streets import Layer as Order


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
        if style := symbol(f, self.real):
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
        m = self.descriptor
        w, s, e, n = m.bounds
        aspect = (e - w) / (n - s)
        if self.real and self.refined:
            self.things = [thing for thing in self.things if not thing.regional()]
        self.things.sort(key=lambda thing: thing.style[0])
        written: list[Path] = []

        def relief(layer: Layer) -> Surface:
            image = surface(atlas.asset(m.reference, layer), layer, m.profile == "local")
            return Surface(image, layer.bounds, m.footprint)

        def save(canvas: Canvas, name: str, base: Surface | None = None) -> None:
            path = directory / f"{name}.png"
            canvas.save(path, base)
            written.append(path)

        def streets(frame: Frame, name: str, base: Surface | None = None) -> None:
            canvas = Canvas(
                frame, background="#f3f1e9" if base and name.startswith("city") else "#d9ddc7"
            )
            for thing in self.things:
                thing.draw(canvas, self.real)
            save(canvas, name, base)

        geology = m.generator_version == 3 or any(
            a in ("Continental geology V2", "Local geology V2")
            for item in m.layers
            for a in item.attribution
        )
        terrain = next((item for item in m.layers if item.id == "terrain"), None)
        base = relief(terrain) if terrain else None
        frame = Frame.around(m.bounds, aspect)
        if geology and base:
            canvas = Canvas(frame)
            hydrology(canvas, self.layers.get("hydrology", []), True)
            for f in self.exposures:
                canvas.outline(f.geometry, 0, 4.5, "#fff2db")
                canvas.outline(f.geometry, 0, 2, "#743e24")
            save(canvas, "map", base)
        else:
            streets(Frame.around(m.bounds, margin=0.04 if self.real else 0), "map", base)
        if base:
            for name, features in sorted(self.layers.items()):
                canvas = Canvas(frame)
                overlay(canvas, name, features)
                save(canvas, f"layer-{name}", base)
        if self.city:
            city = union(self.city)
            layer = next(
                (
                    item
                    for item in m.layers
                    if item.id in ("raster:finalSurface", "terrain")
                    and item.space_id == m.primary_space_id
                ),
                None,
            )
            if layer and not self.real:
                city_base = base if layer is terrain and base else relief(layer)
                streets(Frame.around(m.bounds, max(0.5, min(2, aspect))), "city", city_base)
                streets(Frame.around(city, margin=0.14, least=1500), "city-close", city_base)
            else:
                streets(Frame.around(city, margin=0.05, least=1500), "city")
            if self.real and any(t.style[0] == Order.BUILDING for t in self.things):
                result = atlas.call(
                    "read",
                    "geometries",
                    wire(m.reference),
                    m.primary_space_id,
                    [{"operation": "interior", "geometry": m.footprint.model_dump(mode="json")}],
                )
                position = ROWS.validate_python(result)[0]
                if position["kind"] == "position":
                    point = TypeAdapter(Position).validate_python(position["value"])
                    streets(Frame(point[0], point[1], 500), "district-detail")
        if self.towns:
            boxes = max(reversed(self.towns.values()), key=lambda t: len(t.buildings)).buildings
            x = fmean((b[0] + b[2]) / 2 for b in boxes)
            y = fmean((b[1] + b[3]) / 2 for b in boxes)
            # A street-scale sheet can be smaller than either standard town view.
            whole = Frame.around(m.bounds)
            town = Frame.around(union(boxes), margin=0.08, least=250)
            streets(min(whole, town, key=lambda frame: frame.width), "town", base)
            centre = (
                Frame.around(union(boxes), margin=0.2) if whole.width < 450 else Frame(x, y, 450)
            )
            streets(centre, "town-centre", base)
        return written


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
