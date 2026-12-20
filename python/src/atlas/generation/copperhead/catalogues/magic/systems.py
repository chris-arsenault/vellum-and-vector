"""The seven magics, each with what it acts through and how its sites grow."""

from dataclasses import dataclass

from atlas.generation.copperhead.catalogues.selection import Entry
from atlas.generation.materials.rock import MagicSystem

from .fire import FIRE
from .greenwood import GREENWOOD
from .hallowed import HALLOWED
from .medium import Model
from .salt import SALT
from .veil import VEIL


@dataclass(frozen=True)
class System(Entry):
    key: MagicSystem
    medium: str
    """What it acts through."""
    epigraph: str
    """The line its lore opens with."""
    site: Model | None = None
    """How one site of it grows. A magic with none fills ice or water wherever they lie."""


SYSTEMS = (
    System(
        key=MagicSystem.FIRE,
        name="Fire",
        about="Fire stores heat in stone.",
        medium="stone, including fallen cores",
        epigraph="The hearth that can be carried.",
        site=FIRE,
    ),
    System(
        key=MagicSystem.AURORA,
        name="Aurora",
        about="Aurora shapes crystal and lets ice remember what happens on and within it.",
        medium="ice and crystal",
        epigraph="The light withdrew. Its sparks remain in the ice.",
    ),
    System(
        key=MagicSystem.PRESSURE,
        name="Pressure",
        about="Pressure travels through deep water and drives weather above it.",
        medium="deep water",
        epigraph="The river that had to be caught before it could reach the ground.",
    ),
    System(
        key=MagicSystem.SALT,
        name="Salt",
        about="Salt moves through brine.",
        medium="brine",
        epigraph="A garden in the bed of a vanished lake.",
        site=SALT,
    ),
    System(
        key=MagicSystem.GREENWOOD,
        name="Greenwood",
        about="Greenwood moves through sap and groundwater.",
        medium="sap and groundwater",
        epigraph="The seed is the same everywhere. The ground decides.",
        site=GREENWOOD,
    ),
    System(
        key=MagicSystem.VEIL,
        name="Veil",
        about="Veil occupies tears formed where other systems clash.",
        medium="tears where other systems meet",
        epigraph="A door needs a house, and a house needs a keeper.",
        site=VEIL,
    ),
    System(
        key=MagicSystem.HALLOWED,
        name="Hallowed",
        about="Hallowed follows the routes and boundaries that people maintain.",
        medium="maintained routes and boundaries",
        epigraph="The ground on which nothing is harmed.",
        site=HALLOWED,
    ),
)
