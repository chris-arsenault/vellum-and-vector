"""Public Copperhead effects in generation order, independent of storage and display grids."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Band:
    id: str
    label: str
    unit: str = "index"
    component: str = ""


@dataclass(frozen=True)
class Effect:
    key: str
    producer: str
    bands: tuple[Band, ...] = ()
    # The same GIS collection can contain several distinct physical products.
    vectors: tuple[tuple[str, str], ...] = ()

    def channel(self, band: Band) -> str:
        return f"{self.key}.{band.component}" if band.component else self.key


PUBLIC = (
    Effect("land", "continents", vectors=(("landmasses", "Land"), ("oceans", "Water"))),
    Effect("coast.distance", "coast", vectors=(("landmasses", "Coasts"),)),
    Effect("terrain", "coast", (Band("terrain", "Elevation", "m"),)),
    Effect("provinces", "provinces", vectors=(("provinces", "Geological structure"),)),
    Effect("systems", "provinces", vectors=(("faults", "Tectonic systems"),)),
    Effect("crust", "substrate", (Band("raster:crust", "Crust", "category"),)),
    Effect("rock", "substrate", (Band("raster:rock", "Host rock", "category"),)),
    Effect("formations", "landforms", vectors=(("geology", "Landforms"),)),
    Effect(
        "fire.energy",
        "fire",
        (
            Band("raster:magic:fire:coverage", "Fire energy"),
            Band("raster:magic:fire:active", "Geothermal fire energy", component="active"),
        ),
        (("magic", "Fire"),),
    ),
    Effect(
        "fire.hardening", "fire", (Band("raster:magic:fire:hardening", "Fire hardening in rock"),)
    ),
    Effect(
        "hallowed.sanctity",
        "hallowed",
        (Band("raster:magic:hallowed:coverage", "Hallowed sanctity"),),
        (("magic", "Hallowed"),),
    ),
    Effect("aurora.incident", "aurora", (Band("raster:magic:aurora:incident", "Incident Aurora"),)),
    Effect("aurora.retained", "aurora", (Band("raster:magic:aurora:coverage", "Aurora memory"),)),
    Effect(
        "aurora.crystal", "aurora", (Band("raster:magic:aurora:crystal", "Aurora crystal in rock"),)
    ),
    Effect(
        "greenwood.vitality",
        "greenwood",
        (Band("raster:magic:greenwood:coverage", "Greenwood vitality"),),
        (("magic", "Greenwood"),),
    ),
    Effect(
        "salt.deposit",
        "salt",
        (
            Band("raster:magic:salt:coverage", "Salt deposit"),
            Band("raster:magic:salt:material", "Salt in rock", component="material"),
        ),
        (("magic", "Salt"),),
    ),
    Effect("salt.dissolved", "salt", (Band("raster:magic:salt:dissolved", "Dissolved salt"),)),
    Effect("pressure.sources", "pressure", vectors=(("magic", "Pressure"),)),
    Effect(
        "pressure.intensity",
        "pressure",
        (Band("raster:magic:pressure:coverage", "Pressure intensity"),),
    ),
    Effect(
        "pressure.flux",
        "pressure",
        (
            Band("raster:magic:pressure:east", "Pressure flux east", component="east"),
            Band("raster:magic:pressure:north", "Pressure flux north", component="north"),
        ),
    ),
    Effect(
        "veil.tear",
        "veil",
        (Band("raster:magic:veil:coverage", "Veil tear strength"),),
        (("magic", "Veil"),),
    ),
    Effect("veil.residual", "veil", (Band("raster:magic:veil:strain", "Residual strain"),)),
    Effect(
        "veil.displacement",
        "veil",
        (
            Band("raster:magic:veil:east", "Veil displacement east", "m", "east"),
            Band("raster:magic:veil:north", "Veil displacement north", "m", "north"),
        ),
    ),
    Effect("summits", "coherence", vectors=(("geology", "Mountains and hills"),)),
    Effect(
        "wind",
        "atmosphere",
        (
            Band("raster:wind-speed", "Wind speed", "relative", "speed"),
            Band("raster:wind-shelter", "Wind shelter", component="shelter"),
        ),
        (("climate", "Wind"),),
    ),
    Effect("ocean.surface", "ocean", vectors=(("oceans", "Currents"), ("oceans", "Pressure"))),
    Effect("ocean.storms", "ocean", vectors=(("climate", "Storms"), ("climate", "Pressure"))),
    Effect(
        "ocean.temperature_c",
        "ocean",
        (Band("raster:sea-temperature", "Sea surface temperature", "°C"),),
    ),
    Effect(
        "thermal.mean_c", "thermal", (Band("raster:temperature", "Mean air temperature", "°C"),)
    ),
    Effect(
        "thermal.seasonal_range_c",
        "thermal",
        (Band("raster:seasonal-range", "Seasonal range", "°C"),),
    ),
)


VECTOR_GROUPS = frozenset(pair for effect in PUBLIC for pair in effect.vectors)


def vector_owner(layer: str, group: str) -> str:
    owners = [effect.key for effect in PUBLIC if (layer, group) in effect.vectors]
    if len(owners) != 1:
        raise ValueError(f"Expected one public effect for {layer}/{group}, found {owners}")
    return owners[0]


BANDS = {effect.channel(band): band for effect in PUBLIC for band in effect.bands}
