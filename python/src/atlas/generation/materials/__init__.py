"""Physical material catalogues shared by inspection and generation."""

from enum import StrEnum
from operator import not_

from pydantic import Field

from atlas.contracts import Contract


class MaterialFacts[K: StrEnum](Contract):
    key: K = Field(description="The serialized key identifies the item in catalogue references.")
    name: str = Field(description="The name shown to readers.")
    about: str = Field(default="", exclude_if=not_, description="A short description of the item.")
