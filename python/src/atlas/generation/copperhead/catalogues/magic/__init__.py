"""Magical geography shared by geological generation and the composition studies."""

from . import aurora, fire, greenwood, hallowed, pressure, salt
from .fire import FIRE
from .greenwood import GREENWOOD
from .hallowed import HALLOWED
from .medium import Model as Model
from .salt import SALT
from .veil import VEIL

MODELS = {"fire": FIRE, "greenwood": GREENWOOD, "salt": SALT, "veil": VEIL, "hallowed": HALLOWED}


RESPONSES = (
    *fire.RESPONSES,
    *aurora.RESPONSES,
    *greenwood.RESPONSES,
    *hallowed.RESPONSES,
    *pressure.RESPONSES,
    *salt.RESPONSES,
)
