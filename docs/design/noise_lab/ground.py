"""The ground of a generated world as it stood before a stage began."""


def before(world, *stages):
    return world.elevation.before(frozenset(stages)).surface


def raw(world):
    """After every physical process, before the final corrections."""
    return before(world, "coherence")


def unmoved(world):
    """Before Veil tore the ground and carried it sideways."""
    return before(world, "veil", "coherence")


def finished(world):
    from atlas.generation.copperhead.processes.coherence import Summits

    return world.find(Summits) is not None
