"""The four linked, generation-free maps shared by GIS, the editor and local reports."""

from collections.abc import Callable
from uuid import UUID, uuid5

from pydantic import JsonValue

from atlas.contracts import MapId, MapRef, RevisionId
from atlas.gis.batches import Entity, History
from atlas.gis.database import RECORD, Record
from atlas.gis.layout import Category
from atlas.gis.queries import Point, Polygon

from .scene import Item, Scene, identity, line, overlay, rectangle, turned


def reference(map_id: str, revision: str = "published") -> MapRef:
    return MapRef(map_id=MapId(UUID(map_id)), revision=RevisionId(identity(revision)))


WORLD = UUID("edfcf658-e7d1-42d9-b388-9ec1fdb055f1")
ISLAND = reference("1cf976e4-f403-5a35-ba6c-19d63f51c7a0")
COAST = reference("5b1f0c2e-8f3a-4d6b-9c71-2a4e6d8f0b13", "captured")
GLEN = reference("4b0f6b52-6c1e-4f0b-9d5e-1f7f2f9b3a10")
VILLAGE = reference("6d2c1e7a-3b84-4f5e-9a61-0c2b7e4d5f88")
BOUNDS = [0.0, 0.0, 100.0, 100.0]
MAGIC: Record = {
    "id": "veil",
    "name": "Veil",
    "kinds": [{"id": "wild", "name": "Wandering ground", "interaction": False}],
}


def ancestry(scene: Scene) -> None:
    """A moving magical region and the island's formation, visible from every map."""
    for key, label in (("river", "River speech"), ("coast", "Coast speech")):
        scene.entities.append(
            Entity(id=identity(key), name=label, kind="language", people=None, places=None)
        )

    def event(
        key: str, title: str, name: str, kind: str, shape: Polygon, epoch: int | None = None
    ) -> History:
        observation: Record = {
            "id": str(identity(key)),
            "name": name,
            "geometry": RECORD.validate_json(shape.model_dump_json()),
        }
        ancestry: list[JsonValue] = []
        if epoch is not None:
            ancestry.append(
                {"id": f"Epoch {epoch + 1}", "duration": 100, "parentEpoch": None, "variables": {}}
            )
        return History(
            id=identity(f"history-{key}" if epoch is None else f"history-{key}-{epoch}"),
            title=title,
            description="geography",
            epoch=None,
            feature_ids=[identity(key)],
            attributes={
                "ancestry": ancestry,
                "cause": {
                    "kind": "geography",
                    "process": title,
                    "featureKind": kind,
                    "observations": [observation],
                },
            },
        )

    for i, west in enumerate((70, 75)):
        scene.history.append(
            event(
                "wild",
                "atlas.magic-history",
                "Wandering ground",
                "veil:wild",
                rectangle(west, 5, west + 15, 15),
                i,
            )
        )
    scene.history.append(
        event("island", "Island formed", "Basalt island", "island", rectangle(25, 25, 75, 75))
    )


def category(
    value: int, label: str, color: str | None = None, *, soluble: bool | None = None
) -> Category:
    return Category(
        value=value, label=label, color=color, soluble=soluble, present=True, surface=None
    )


def rock(
    scene: Scene,
    grid: tuple[int, int],
    metres: int,
    classes: list[Category],
    boundary: float | None = None,
) -> None:
    scene.sample_ground(
        *grid,
        classes[0].label,
        f"{metres} m",
    )
    group = ["Rock and ground", "Rock"]
    depth = metres * 1024.0
    scene.fields.extend(
        [
            overlay(
                "RockLayerDepth0",
                "Rock · layer 1 (top) · thickness",
                group,
                lambda x, y: depth,
                (depth, depth),
                "native-length",
                "m",
                1 / 1024,
            ),
            overlay(
                "RockLayerKind0",
                "Rock · layer 1 (top) · kind",
                group,
                lambda x, y: classes[0 if boundary is None or x < boundary else -1].value,
                (classes[0].value, classes[-1].value),
                categories=classes,
            ),
        ]
    )


def island(*, coastal: bool = False) -> Scene:
    bounds = [30.0, 30.0, 70.0, 70.0] if coastal else BOUNDS
    scene = Scene(
        COAST if coastal else ISLAND,
        "Coastal reach" if coastal else "Published island",
        "region" if coastal else "world",
        bounds,
        WORLD,
        bounds,
        parent=ISLAND if coastal else None,
    )
    scene.items.append(
        Item(
            "island",
            "geology",
            "island",
            "Basalt island",
            rectangle(*bounds) if coastal else rectangle(25, 25, 75, 75),
            causes=["Lava built the island"],
        )
    )
    scene.elevation = lambda x, y: -50 if x < 20 else 100 + x * 12.5 + y * 6.25
    west, _, east, _ = bounds

    def column(x: float) -> int:
        return int(8 * (x - west) / (east - west))

    life = ["Biomes and life"]
    forest = category(4, "Boreal forest", "#3d6647")
    scene.fields.extend(
        [
            overlay(
                "BiomeCodes",
                "Biomes",
                life,
                lambda x, y: 3 if column(x) < 3 else 4,
                (3, 4),
                categories=[category(3, "Tundra", "#8f9e85"), forest],
            ),
            overlay(
                "TreeCover", "Tree cover", life, lambda x, y: 0.8, (0.8, 0.8), "ratio", "%", 100
            ),
        ]
    )
    rock(
        scene, (3, 3) if coastal else (5, 5), 12, [category(11, "Basalt", "#4a4a52", soluble=False)]
    )
    scene.fields.append(
        overlay(
            "Temperature",
            "Temperature",
            ["Climate"],
            lambda x, y: column(x) * 5 - 20,
            (-20, 20),
            "celsius",
            "celsius",
        )
    )
    for key, label in (("finalSurface", "Land cover"), ("naturalSurface", "Natural land cover")):
        scene.fields.append(
            overlay(
                key,
                label,
                ["Terrain"],
                lambda x, y: 32,
                (31, 32),
                categories=[
                    category(31, "Forest", "#4f7348"),
                    category(32, "Boreal forest", "#3d6647"),
                ],
            )
        )
    if coastal:
        return scene
    river, coast = str(identity("river")), str(identity("coast"))
    town = Item(
        "town",
        "settlements",
        "settlement",
        "River town",
        Point(type="Point", coordinates=[85, 85]),
        {
            "population": 200,
            "communityPopulation": 1000,
            "ruralPopulation": 800,
            "history": [
                {"era": "First era", "townsfolk": 100, "people": 500},
                {"era": "Second era", "townsfolk": 200, "people": 1000},
            ],
            "groups": [
                {
                    "people": str(identity("residents")),
                    "culture": None,
                    "languages": [river, coast],
                    "namingLanguage": river,
                    "languageShares": {
                        river: {"knowledge": 1, "use": 0.75},
                        coast: {"knowledge": 0.4, "use": 0.25},
                    },
                    "religions": [],
                    "practices": [],
                    "count": 1000,
                }
            ],
        },
        causes=["People gathered beside the river"],
    )
    neighbour = Item(
        "neighbour",
        "settlements",
        "settlement",
        "Coastal town",
        Point(type="Point", coordinates=[95, 85]),
        {"population": 50},
        causes=town.causes,
    )
    scene.water = rectangle(0, 0, 20, 100)
    scene.items.extend(
        [
            town,
            neighbour,
            Item(
                "road",
                "roads",
                "road",
                "Coastal road",
                line((85, 85), (95, 85)),
                {
                    "fromPlace": str(town.id),
                    "toPlace": str(neighbour.id),
                    "travellers": 120,
                    "roadClass": "road",
                },
            ),
            Item("wild", "magic", "veil:wild", "Wandering ground", rectangle(80, 5, 95, 15)),
        ]
    )
    return scene


def glen() -> Scene:
    scene = Scene(
        GLEN,
        "Supplied glen",
        "local",
        [40, 40, 70, 62.5],
        WORLD,
        BOUNDS,
        parent=ISLAND,
        hex_size="1.5m",
        underground=uuid5(WORLD, "underground"),
        terrain_size=(64, 48),
        field_size=(12, 10),
    )
    stream = Item(
        "glen-stream",
        "rivers",
        "stream",
        "Glen burn",
        line((40, 50), (50, 51), (58, 50), (70, 49)),
        {"widths": [0.8, 1.2, 4, 1]},
    )
    trail = Item(
        "glen-trail",
        "roads",
        "trail",
        "Drovers' trail",
        line((55, 40), (55.5, 47), (56, 56), (57, 62.5)),
        {"widths": [1.6, 1.6, 0.6, 1.6], "roadClass": "trail"},
    )
    scene.items.extend(
        [
            stream,
            trail,
            Item(
                "glen-house",
                "structures",
                "building",
                "Shepherd's cottage",
                turned(63, 56, 6, 4, 30),
                {"rotation": 30, "use": "house", "buildingFunction": "residential"},
            ),
            Item("glen-field", "plots", "field", "Barley strip", rectangle(42, 53, 50, 60)),
            Item(
                "glen-tree",
                "objects",
                "tree",
                "Old rowan",
                turned(47, 44, 2, 2, 0),
                {"rotation": 0},
            ),
            Item(
                "glen-bridge",
                "structures",
                "bridge",
                "Plank bridge",
                turned(55.68, 50.29, 1.8, 3, -3.2),
                {"rotation": -3.2},
                [stream.link("spans"), trail.link("carries")],
            ),
            Item(
                "glen-inn",
                "structures",
                "building",
                "The Rowan Inn",
                rectangle(64, 42, 69, 47),
                {
                    "use": "inn",
                    "buildingFunction": "economic",
                    "storeys": 2,
                    "occupants": 6,
                    "business": "Ailsa Rowan",
                    "address": "1 Drovers' Trail",
                    "addressNumber": 1,
                    "street": trail.name,
                    "ward": "Glenfoot",
                    "settlement": "Glenhead",
                    "rotation": 0,
                },
                [trail.link("fronts")],
            ),
            Item(
                "glen-passage",
                "caves",
                "dissolvedPassage",
                "Rowan passage",
                line((58, 45), (66, 44.5), (69.5, 43)),
                {"widths": [1.2, 1.8, 1.2]},
            ),
        ]
    )
    for i, (x, y, angle) in enumerate([(60, 45, 20), (61.5, 46.2, 75), (62.4, 44.6, 140)]):
        scene.items.append(
            Item(
                f"glen-log-{i}",
                "objects",
                "log",
                "Fallen log",
                turned(x, y, 2.4, 0.5, angle),
                {"rotation": angle},
            )
        )
    scene.elevation = lambda x, y: 300 + int((62.5 - y) * 48 / 22.5) * 0.2
    rock(
        scene,
        (6, 5),
        20,
        [category(3, "Limestone", soluble=True), category(10, "Granite", soluble=False)],
        boundary=55,
    )
    scene.fields.extend(
        [
            overlay(
                "magic:aurora:coverage",
                "Aurora · Coverage",
                ["Magical influences"],
                lambda x, y: 0.6 if x >= 60 and y <= 49 else 0,
                (0, 0.6),
                "ratio",
                "%",
                100,
            ),
            overlay(
                "magic:fire:coverage:vein",
                "Fire · Coverage · vein",
                ["Magical influences"],
                lambda x, y: 0.5 if 52 <= x <= 58 and 51 <= y <= 56 else 0,
                (0, 0.5),
                "ratio",
                "%",
                100,
            ),
        ]
    )
    return scene


def village() -> Scene:
    scene = Scene(
        VILLAGE,
        "Supplied village",
        "local",
        [5, 15, 95, 82.5],
        WORLD,
        BOUNDS,
        parent=ISLAND,
        hex_size="3m",
    )
    place = "Elder Cross"
    common: Record = {"settlement": place, "developedBy": "regional"}
    street = Item(
        "village-high-street",
        "roads",
        "street",
        "High Street",
        line((20, 45), (50, 45), (90, 45)),
        {**common, "roadClass": "mainStreet", "widths": [6, 6, 6]},
    )
    scene.items.extend(
        [
            Item(
                "village-elder-cross",
                "settlements",
                "settlement",
                place,
                Point(type="Point", coordinates=[20, 45]),
                {"settlementPopulation": 300, "namingCulture": "marches"},
            ),
            street,
            Item(
                "village-mill-lane",
                "roads",
                "street",
                "Mill Lane",
                line((20, 45), (20, 78)),
                {**common, "roadClass": "lane", "widths": [3.5, 3.5]},
            ),
            Item(
                "village-inn-site",
                "plots",
                "yard",
                "Inn site",
                rectangle(39, 21.5, 51, 41.5),
                {"settlement": place},
            ),
        ]
    )
    for number, x, keeper in [(1, 30, "Brook"), (3, 45, "Ashby"), (2, 30, "Wren"), (4, 60, "Hale")]:
        south, base = (48.5, 50.5) if number % 2 else (21.5, 32.5)
        key = f"village-house-{number}"
        address = f"{number} {street.name}"
        household = keeper + " Household"
        attrs: Record = {
            **common,
            "address": address,
            "addressNumber": number,
            "street": street.name,
        }
        scene.items.extend(
            [
                Item(
                    key + "-yard",
                    "plots",
                    "yard",
                    address,
                    rectangle(x - 6, south, x + 6, south + 20),
                    {**attrs, "nameStatus": "label"},
                    [street.link("fronts")],
                ),
                Item(
                    key,
                    "structures",
                    "building",
                    household,
                    rectangle(x - 4.2, base, x + 4.2, base + 7),
                    {
                        **attrs,
                        "use": "house",
                        "buildingFunction": "residential",
                        "occupants": 5,
                        "storeys": 1,
                        "household": household,
                        "rotation": 0,
                    },
                    [street.link("fronts")],
                ),
            ]
        )
    return scene


SCENES: dict[str, Callable[[], Scene]] = {
    "island": island,
    "coast": lambda: island(coastal=True),
    "glen": glen,
    "village": village,
}


def scenes() -> dict[str, Scene]:
    result = {name: build() for name, build in SCENES.items()}
    for scene in result.values():
        scene.magic = [MAGIC]
        ancestry(scene)
    return result
