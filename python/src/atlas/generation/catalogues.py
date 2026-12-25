"""Read the same authored data and weight functions as generation and naming."""

import json
from functools import cache
from typing import Annotated, Literal, Protocol

import atlas_native
from pydantic import Field, JsonValue, TypeAdapter

from atlas.contracts import Contract, Record

from .copperhead.catalogues import (
    chains,
    coasts,
    glaciers,
    islands,
    plans,
    realms,
    settlements,
    tectonics,
    water,
)
from .copperhead.catalogues.kinds import ChainKind, CoastKind, IslandKind
from .copperhead.catalogues.landforms import profiles, settings
from .copperhead.catalogues.magic import systems
from .materials import crust, rock
from .tables import Catalogue, ItemOdds, Table, Weighing


class ListCatalogues(Contract):
    method: Literal["list"]


class OddsRequest(Contract):
    catalogue: str
    inputs: str
    values: JsonValue


class Weigh(Contract):
    method: Literal["odds"]
    request: OddsRequest


COMMAND = TypeAdapter(Annotated[ListCatalogues | Weigh, Field(discriminator="method")])
CATALOGUES = TypeAdapter(list[Catalogue])


class Listed(Protocol):
    """A table of any kind of item."""

    @property
    def id(self) -> str: ...
    def listing(self) -> Catalogue: ...
    def weigh(self, inputs: str, values: JsonValue, /) -> list[ItemOdds]: ...


TABLES: tuple[Listed, ...] = (
    Table(
        id="rock",
        name=rock.NAME,
        about=rock.ABOUT,
        group="ground",
        rows=tuple(rock.ROCKS.values()),
        key=rock.Rock,
    ),
    Table(
        id="crust",
        name=crust.NAME,
        about=crust.ABOUT,
        group="ground",
        rows=tuple(crust.CRUSTS.values()),
        key=crust.Crust,
    ),
    Table(
        id="tectonics",
        name="Tectonic settings",
        about="How plates meet, part or slide past one another, and the crust and lines each leaves. Strain picks the setting inside a continent. Its margins and the sea floor set the rest.",
        group="ground",
        rows=tectonics.SETTINGS,
    ),
    Table(
        id="continent",
        name="Continent plans",
        about="How a continent is put together before any coast is drawn. Lengths are in half-widths of its first block.",
        group="continents",
        rows=plans.PLANS,
        odds=Weighing(plans.TYPICAL, plans.Plan.weight),
    ),
    Table(
        id="coast",
        name="Coasts",
        about="The kinds of shore. A coarse stretch of coast is drawn as one of these, and each finer stretch within it as one of that kind's own mix.",
        group="continents",
        rows=coasts.COASTS,
        key=CoastKind,
        odds=Weighing(coasts.TYPICAL, lambda item, at: item.weight(at)),
    ),
    Table(
        id="island",
        name="Islands",
        about="The kinds of single island raised on the shelf or the deep sea floor.",
        group="continents",
        rows=islands.ISLANDS,
        key=IslandKind,
        odds=Weighing(islands.TYPICAL, lambda item, at: item.weight(at)),
    ),
    Table(
        id="chain",
        name="Island chains",
        about="How a line or ring of islands runs and how its islands are laid along it.",
        group="continents",
        rows=chains.CHAINS,
        key=ChainKind,
        odds=Weighing(chains.TYPICAL, chains.ChainForm.weight),
    ),
    Table(
        id="mountain-foot",
        name="Mountain feet",
        about="The outline of a range's foot. Each kind of range draws from two of these by the odds below. The two sea-floor forms are not drawn yet.",
        group="landforms",
        rows=profiles.MOUNTAINS,
        odds=Weighing(profiles.TYPICAL_UPLAND, profiles.RangeFoot.weight),
    ),
    Table(
        id="plateau-rim",
        name="Plateau rims",
        about="The outline of the edge of a plateau, lava field or basin.",
        group="landforms",
        rows=profiles.RIMS,
        odds=Weighing(profiles.TYPICAL_PLATFORM, profiles.Rim.weight),
    ),
    Table(
        id="volcano",
        name="Volcanoes",
        about="The kinds of volcano. Great centres build cones, shields and calderas, lone vents cinder cones, and vents on the sea floor seamounts.",
        group="landforms",
        rows=settings.VOLCANOES,
    ),
    Table(
        id="volcano-foot",
        name="Volcano feet",
        about="The outline of a volcano's foot, which shows how it erupted or failed.",
        group="landforms",
        rows=profiles.EDIFICES,
        odds=Weighing(profiles.TYPICAL_EDIFICE, profiles.Skirt.weight),
    ),
    Table(
        id="crater",
        name="Impact craters",
        about="The rim an impact leaves, by its breadth and by how much of it time has spared.",
        group="landforms",
        rows=profiles.CRATERS,
        odds=Weighing(profiles.TYPICAL_SCAR, profiles.Crater.weight),
    ),
    Table(
        id="glacierForms",
        name="Glacier forms",
        about="Bodies of land ice and the work they do on the ground.",
        group="landforms",
        rows=glaciers.FORMS,
    ),
    Table(
        id="riverForms",
        name="River forms",
        about="Bank confinement, bends and hydraulic dimensions.",
        group="landforms",
        rows=water.RIVERS,
    ),
    Table(
        id="lakeForms",
        name="Lake forms",
        about="Shorelines on steep and shelving beds.",
        group="landforms",
        rows=water.LAKES,
    ),
    Table(
        id="magic",
        name="Magic systems",
        about="The seven magics. Each acts through its own medium, and where two meet their interference changes the landscape.",
        group="magic",
        rows=systems.SYSTEMS,
        key=rock.MagicSystem,
    ),
    Table(
        id="settlementRoles",
        name="Settlement roles",
        about="Why a settlement takes root at a physical site, its economic character and how local supports weigh each role.",
        group="towns",
        rows=settlements.ROLES,
        key=settlements.SettlementRole,
        odds=Weighing(settlements.TYPICAL_SITE, settlements.RoleSpec.weight),
    ),
    Table(
        id="wayKinds",
        name="Way kinds",
        about="Overland roads, riverways, sea lanes and Veil crossings shaped by terrain, weather, hazards, trade volume and imperial investment.",
        group="towns",
        rows=realms.WAYS,
        key=realms.WayKind,
        odds=Weighing(realms.TYPICAL_WAY, realms.WaySpec.weight),
    ),
    Table(
        id="polityForms",
        name="Polity forms",
        about="Multi-cultural sovereign forms emerging from governance traditions, trade networks, faith seats, mobility and frontier threats.",
        group="towns",
        rows=realms.POLITIES,
        key=realms.PolityForm,
        odds=Weighing(realms.TYPICAL_POLITY, realms.PolitySpec.weight),
    ),
)


@cache
def catalogues() -> list[Catalogue]:
    """Copperhead's own tables, then those the native library declares."""
    return [
        *(table.listing() for table in TABLES),
        *CATALOGUES.validate_json(atlas_native.catalogue_items(), strict=True),
    ]


def odds(request: OddsRequest) -> list[ItemOdds]:
    for table in TABLES:
        if table.id == request.catalogue:
            return table.weigh(request.inputs, request.values)
    weights = atlas_native.catalogue_weights(
        request.catalogue, request.inputs, json.dumps(request.values)
    )
    return [ItemOdds(id=key, weight=weight, share=share) for key, weight, share in weights]


def query(payload: Record) -> JsonValue:
    command = COMMAND.validate_python(payload)
    if isinstance(command, Weigh):
        return [row.model_dump(mode="json") for row in odds(command.request)]
    return [row.model_dump(mode="json") for row in catalogues()]
