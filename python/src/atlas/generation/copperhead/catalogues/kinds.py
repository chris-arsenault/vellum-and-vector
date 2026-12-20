"""Keys of the forms which refer to one another across the coast, island and chain catalogues."""

from enum import StrEnum


class CoastKind(StrEnum):
    FJORD = "fjord"
    SKERRY = "skerry-strandflat"
    RIA = "ria"
    DALMATIAN = "dalmatian"
    HEADLAND = "headland-and-bay"
    CLIFFED = "cliffed"
    BARRIER = "barrier-and-lagoon"
    REEF = "reef-fringed"
    STEAM = "steam-fractured"
    BREACHED = "breached"
    CRYSTALLINE = "crystalline"


class IslandKind(StrEnum):
    CONTINENTAL = "continentalIsle"
    FORELAND = "soundForelandIsle"
    KEYS = "peninsulaKeyChain"
    VOLCANIC = "volcanicIsle"
    ATOLL = "coralAtollIsle"
    OUTER = "outerIslet"


class ChainKind(StrEnum):
    ARC = "volcanic-arc"
    HOTSPOT = "hotspot-track"
    DROWNED = "drowned-archipelago"
    BARRIER = "barrier-chain"
    ATOLL = "atoll-ring"
