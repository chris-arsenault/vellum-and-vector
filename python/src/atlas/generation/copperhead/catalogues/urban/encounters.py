"""Exhaustive urban site-encounter profiles for pre-city Copperhead geography.

Every upstream Copperhead feature encountered within a city window resolves through a
strict typed table to an immutable `EncounterProfile`. Unrecognized upstream kinds raise
`UnhandledUrbanEncounterError` rather than falling back silently.
"""

from collections.abc import Mapping
from dataclasses import dataclass, replace
from enum import StrEnum
from types import MappingProxyType
from typing import override

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.selection import unit


@dataclass(frozen=True)
class UnhandledUrbanEncounterError(ValueError):
    """Raised when an upstream Copperhead feature kind has no registered urban response."""

    category: str
    kind: str

    @override
    def __str__(self) -> str:
        return (
            f"Unhandled urban site encounter for category {self.category!r} and kind {self.kind!r}"
        )


class GlacierRegime(StrEnum):
    """Settlement posture relative to an encountered glacier or ice cap."""

    NONE = "none"
    TERMINUS = "terminus"
    ON_ICE = "on-ice"
    SUBGLACIAL = "subglacial"


@dataclass(frozen=True)
class BodyModifier:
    """How an encountered feature shapes buildable footprint growth, exclusion and preservation."""

    favor_mult: float = 1.0
    hard_exclude: bool = False
    preserve_grove: bool = False
    reach_m: float = 0.0
    cause: str = ""

    def allows_building(self) -> bool:
        """True when urban lots may occupy ground covered by this feature."""
        return not self.hard_exclude

    def effective_favor(self, intensity: float = 1.0) -> float:
        """Intensity-weighted buildability multiplier, collapsing to zero on hard exclusions."""
        if self.hard_exclude:
            return 0.0
        return 1.0 + (self.favor_mult - 1.0) * unit(intensity)

    def facts(self) -> Record:
        """Compact JSON-safe record of body growth modifiers."""
        return {
            "favorMult": round(self.favor_mult, 3),
            "hardExclude": self.hard_exclude,
            "preserveGrove": self.preserve_grove,
            "reachM": round(self.reach_m, 1),
            "cause": self.cause or None,
        }


@dataclass(frozen=True)
class CivicModifier:
    """How an encountered feature pulls civic, working, garden and fortification posture."""

    working_pull: float = 0.0
    sacred_pull: float = 0.0
    garden_pull: float = 0.0
    fortify_pull: float = 0.0
    wall_anchor: bool = False

    def scaled(self, intensity: float) -> "CivicModifier":
        """Scale continuous pulls by feature intensity while preserving wall-anchor eligibility."""
        scale = unit(intensity)
        return CivicModifier(
            working_pull=self.working_pull * scale,
            sacred_pull=self.sacred_pull * scale,
            garden_pull=self.garden_pull * scale,
            fortify_pull=self.fortify_pull * scale,
            wall_anchor=self.wall_anchor,
        )

    def has_pull(self) -> bool:
        """True when this modifier shifts any civic axis or anchors defensive walls."""
        return self.wall_anchor or any(
            value != 0.0
            for value in (
                self.working_pull,
                self.sacred_pull,
                self.garden_pull,
                self.fortify_pull,
            )
        )

    def facts(self) -> Record:
        """Compact JSON-safe record of civic posture modifiers."""
        return {
            "workingPull": round(self.working_pull, 3),
            "sacredPull": round(self.sacred_pull, 3),
            "gardenPull": round(self.garden_pull, 3),
            "fortifyPull": round(self.fortify_pull, 3),
            "wallAnchor": self.wall_anchor,
        }


@dataclass(frozen=True)
class WayModifier:
    """How an encountered feature alters thoroughfare routing cost and alignment."""

    road_cost_mult: float = 1.0
    alignment_rad: float | None = None
    avoid_core: bool = False

    def effective_cost(self, intensity: float = 1.0) -> float:
        """Intensity-weighted road traversal cost multiplier across this feature."""
        return 1.0 + (self.road_cost_mult - 1.0) * unit(intensity)

    def guides_alignment(self) -> bool:
        """True when this feature imparts a preferred street or processional bearing."""
        return self.alignment_rad is not None

    def facts(self) -> Record:
        """Compact JSON-safe record of street-routing modifiers."""
        return {
            "roadCostMult": round(self.road_cost_mult, 3),
            "alignmentRad": round(self.alignment_rad, 4)
            if self.alignment_rad is not None
            else None,
            "avoidCore": self.avoid_core,
        }


@dataclass(frozen=True)
class EncounterProfile:
    """Resolved urban response to one upstream Copperhead feature."""

    body: BodyModifier
    civic: CivicModifier
    way: WayModifier
    summary: str

    @property
    def is_hard_exclusion(self) -> bool:
        """True when urban construction is barred over the feature footprint."""
        return self.body.hard_exclude

    @property
    def is_preserved_grove(self) -> bool:
        """True when living canopy or oasis gardens should be reserved inside the city."""
        return self.body.preserve_grove

    @property
    def anchors_walls(self) -> bool:
        """True when the feature provides a natural scarp, rim or margin anchor for walls."""
        return self.civic.wall_anchor

    @property
    def cause_label(self) -> str:
        """Canonical short cause label recorded on affected urban products."""
        return self.body.cause

    @property
    def alignment_rad(self) -> float | None:
        """Optional street/axis orientation in radians imposed by this encounter."""
        return self.way.alignment_rad

    @property
    def avoids_core(self) -> bool:
        """True when principal thoroughfares should detour around the feature's core."""
        return self.way.avoid_core

    def with_alignment(self, alignment_rad: float | None) -> "EncounterProfile":
        """Return a copy of this profile carrying a localized bearing in radians."""
        return replace(self, way=replace(self.way, alignment_rad=alignment_rad))

    def facts(self) -> Record:
        """Compact JSON-safe inspection record of the encounter profile."""
        return {
            "body": self.body.facts(),
            "civic": self.civic.facts(),
            "way": self.way.facts(),
            "summary": self.summary,
        }


def _require[K](
    table: Mapping[K, EncounterProfile],
    key: K,
    category: str,
    kind_label: str,
) -> EncounterProfile:
    """Return a registered profile or fail loudly with `UnhandledUrbanEncounterError`."""
    try:
        return table[key]
    except KeyError as exc:
        raise UnhandledUrbanEncounterError(category, kind_label) from exc


# --- 1. Glaciers & Ice Caps ---

_GLACIER_TERMINUS_PROFILE = EncounterProfile(
    body=BodyModifier(hard_exclude=True, cause="glacier-terminus"),
    civic=CivicModifier(fortify_pull=0.35, wall_anchor=True),
    way=WayModifier(road_cost_mult=2.5, avoid_core=True),
    summary="Urban growth halts at the moraine edge and anchors defenses along the ice front.",
)
_GLACIER_ON_ICE_PROFILE = EncounterProfile(
    body=BodyModifier(favor_mult=0.90, hard_exclude=False, cause="glacier-top"),
    civic=CivicModifier(fortify_pull=0.25),
    way=WayModifier(road_cost_mult=1.15),
    summary="Glacier-adapted quarters stand atop thick stable ice with reinforced causeways.",
)
_GLACIER_SUBGLACIAL_PROFILE = EncounterProfile(
    body=BodyModifier(favor_mult=1.25, hard_exclude=False, cause="subglacial-cavern"),
    civic=CivicModifier(sacred_pull=0.20, fortify_pull=0.45, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.20),
    summary="Subglacial chambers cluster around geothermal and basal meltwater portals under ice.",
)

GLACIER_PROFILES: Mapping[tuple[str, GlacierRegime], EncounterProfile] = MappingProxyType(
    {
        (form_key, regime): profile
        for form_key in ("glacier", "ice-cap")
        for regime, profile in (
            (GlacierRegime.NONE, _GLACIER_TERMINUS_PROFILE),
            (GlacierRegime.TERMINUS, _GLACIER_TERMINUS_PROFILE),
            (GlacierRegime.ON_ICE, _GLACIER_ON_ICE_PROFILE),
            (GlacierRegime.SUBGLACIAL, _GLACIER_SUBGLACIAL_PROFILE),
        )
    }
)


def glacier_profile(form_key: str, regime: GlacierRegime) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead glacier form under `regime`."""
    return _require(GLACIER_PROFILES, (form_key, regime), "glacier", f"{form_key}:{regime}")


# --- 2. Cascades, Waterfalls & Rapids ---

CASCADE_PROFILES: Mapping[str, EncounterProfile] = MappingProxyType(
    {
        "waterfall": EncounterProfile(
            body=BodyModifier(hard_exclude=True, cause="waterfall-brink"),
            civic=CivicModifier(working_pull=0.55, garden_pull=0.25),
            way=WayModifier(road_cost_mult=3.0, avoid_core=True),
            summary="Plunge pool bars construction while mills and scenic overlooks ring the brink.",
        ),
        "cataract": EncounterProfile(
            body=BodyModifier(hard_exclude=True, cause="cataract-portage"),
            civic=CivicModifier(working_pull=0.55, garden_pull=0.25),
            way=WayModifier(road_cost_mult=3.0, avoid_core=True),
            summary="Stepped cataract forces river portage yards, watermills and banked overlooks.",
        ),
        "rapids": EncounterProfile(
            body=BodyModifier(cause="rapids-portage"),
            civic=CivicModifier(working_pull=0.35),
            way=WayModifier(road_cost_mult=1.4),
            summary="Broken rapids spur mill races and portage lanes along the riverbanks.",
        ),
    }
)


def cascade_profile(drop_kind: str) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead river cascade drop kind."""
    return _require(CASCADE_PROFILES, drop_kind, "cascade", drop_kind)


# --- 3. Springs & Desert Oases ---


def _spring_entry(summary: str, *, greenwood: bool) -> EncounterProfile:
    return EncounterProfile(
        body=BodyModifier(favor_mult=1.45, preserve_grove=True, cause="oasis-spring"),
        civic=CivicModifier(garden_pull=0.65, sacred_pull=0.25 if greenwood else 0.10),
        way=WayModifier(road_cost_mult=0.95),
        summary=summary,
    )


SPRING_PROFILES: Mapping[tuple[str, bool], EncounterProfile] = MappingProxyType(
    {
        ("resurgence", False): _spring_entry(
            "Karst resurgence anchors shaded fountain courts, bathhouses and oasis gardens.",
            greenwood=False,
        ),
        ("resurgence", True): _spring_entry(
            "Greenwood-fed resurgence anchors sacred living-root courts and lush oasis groves.",
            greenwood=True,
        ),
        ("seep", False): _spring_entry(
            "Aquifer seep feeds cistern terraces, palm groves and sheltered commons.",
            greenwood=False,
        ),
        ("seep", True): _spring_entry(
            "Greenwood seep sustains revered root-shaded gardens and spring sanctuaries.",
            greenwood=True,
        ),
    }
)


def spring_profile(spring_form: str, *, greenwood: bool = False) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead spring form."""
    return _require(SPRING_PROFILES, (spring_form, bool(greenwood)), "spring", spring_form)


# --- 4. River Valleys, Floodplains, Gorges & Canyons ---

VALLEY_PROFILES: Mapping[str, EncounterProfile] = MappingProxyType(
    {
        "alluvial-plain": EncounterProfile(
            body=BodyModifier(favor_mult=1.15, cause="alluvial-valley"),
            civic=CivicModifier(garden_pull=0.45),
            way=WayModifier(road_cost_mult=0.92),
            summary="Broad alluvial plain fosters sprawling garden wards and orchard commons.",
        ),
        "river-valley": EncounterProfile(
            body=BodyModifier(favor_mult=1.15, cause="river-valley"),
            civic=CivicModifier(garden_pull=0.45),
            way=WayModifier(road_cost_mult=0.95),
            summary="Sheltered river valley encourages fertile terraces and open residential greens.",
        ),
        "gorge": EncounterProfile(
            body=BodyModifier(cause="gorge-floor"),
            civic=CivicModifier(fortify_pull=0.55, wall_anchor=True),
            way=WayModifier(road_cost_mult=1.20),
            summary="Steep gorge walls channel streets and provide ready cliff anchors for curtains.",
        ),
        "canyon": EncounterProfile(
            body=BodyModifier(cause="canyon-floor"),
            civic=CivicModifier(fortify_pull=0.55, wall_anchor=True),
            way=WayModifier(road_cost_mult=1.15),
            summary="Bedded canyon benches anchor defensive walls and tiered terrace quarters.",
        ),
    }
)


def valley_profile(valley_kind: str) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead river valley earthwork kind."""
    return _require(VALLEY_PROFILES, valley_kind, "valley", valley_kind)


# --- 5. All 5 Landform Groups ---

_OROGEN_RANGE = EncounterProfile(
    body=BodyModifier(cause="mountain-flank"),
    civic=CivicModifier(fortify_pull=0.40, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.35),
    summary="Orogenic ridges anchor upper wall curtains and force switchback approaches.",
)
_OROGEN_UPLAND = EncounterProfile(
    body=BodyModifier(cause="upland-ridge"),
    civic=CivicModifier(fortify_pull=0.35, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.25),
    summary="Foothill spurs and upland domes supply defensible acropolis perches.",
)
_OROGEN_PASS = EncounterProfile(
    body=BodyModifier(favor_mult=1.10, cause="mountain-pass"),
    civic=CivicModifier(fortify_pull=0.50, wall_anchor=True),
    way=WayModifier(road_cost_mult=0.90),
    summary="Mountain pass funnels caravan traffic through fortified toll-gates.",
)
_PLATFORM_SCARP = EncounterProfile(
    body=BodyModifier(cause="plateau-scarp"),
    civic=CivicModifier(fortify_pull=0.45, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.30),
    summary="Mesa and scarp cliffs form natural battlements and terraced approaches.",
)
_PLATFORM_BENCH = EncounterProfile(
    body=BodyModifier(cause="tableland-bench"),
    civic=CivicModifier(fortify_pull=0.35, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.10),
    summary="Elevated tableland benches support defensible rim quarters.",
)
_PLATFORM_BASIN = EncounterProfile(
    body=BodyModifier(favor_mult=1.08, cause="platform-basin"),
    civic=CivicModifier(garden_pull=0.20),
    way=WayModifier(road_cost_mult=0.96),
    summary="Sheltered platform basin collects runoff and eases level urban expansion.",
)
_VOLCANIC_RIM = EncounterProfile(
    body=BodyModifier(cause="volcanic-rim"),
    civic=CivicModifier(working_pull=0.45, fortify_pull=0.50, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.40),
    summary="Caldera and stratocone rims combine fortress heights with geothermal and glass craft.",
)
_VOLCANIC_SLOPE = EncounterProfile(
    body=BodyModifier(cause="volcanic-slope"),
    civic=CivicModifier(working_pull=0.35, fortify_pull=0.35, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.25),
    summary="Volcanic flanks furnish basalt quarries, obsidian works and terraced ramparts.",
)
_VOLCANIC_SEAMOUNT = EncounterProfile(
    body=BodyModifier(cause="volcanic-seamount"),
    civic=CivicModifier(working_pull=0.25, fortify_pull=0.40, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.25),
    summary="Volcanic seamount shoals and headlands anchor coastal citadels and breakwater works.",
)
_IMPACT_RING = EncounterProfile(
    body=BodyModifier(cause="impact-ring"),
    civic=CivicModifier(sacred_pull=0.45, fortify_pull=0.35, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.25),
    summary="Concentric impact rims inspire revered circular precincts and natural outer curtains.",
)
_STRUCTURAL_RIFT = EncounterProfile(
    body=BodyModifier(cause="structural-rift"),
    civic=CivicModifier(working_pull=0.25, fortify_pull=0.30, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.20),
    summary="Fault scarps and rift shoulders expose vein stone and anchor linear fortifications.",
)
_STRUCTURAL_TROUGH = EncounterProfile(
    body=BodyModifier(cause="structural-trough"),
    civic=CivicModifier(working_pull=0.25, fortify_pull=0.25, wall_anchor=True),
    way=WayModifier(road_cost_mult=1.15),
    summary="Structural troughs guide arterial corridors alongside steep bounding scarps.",
)

LANDFORM_PROFILES: Mapping[tuple[str, str], EncounterProfile] = MappingProxyType(
    {
        # Orogens
        ("orogens", "fold belt"): _OROGEN_RANGE,
        ("orogens", "fault block"): _OROGEN_RANGE,
        ("orogens", "cordillera"): _OROGEN_RANGE,
        ("orogens", "upland dome"): _OROGEN_UPLAND,
        ("orogens", "foothill spur"): _OROGEN_UPLAND,
        ("orogens", "mountain"): _OROGEN_UPLAND,
        ("orogens", "ridge"): _OROGEN_UPLAND,
        ("orogens", "pass"): _OROGEN_PASS,
        # Platforms
        ("platforms", "rim scarp"): _PLATFORM_SCARP,
        ("platforms", "mesa"): _PLATFORM_SCARP,
        ("platforms", "cuesta"): _PLATFORM_SCARP,
        ("platforms", "butte"): _PLATFORM_SCARP,
        ("platforms", "outcrop"): _PLATFORM_SCARP,
        ("platforms", "tableland"): _PLATFORM_BENCH,
        ("platforms", "lava plateau"): _PLATFORM_BENCH,
        ("platforms", "plateau"): _PLATFORM_BENCH,
        ("platforms", "basin"): _PLATFORM_BASIN,
        # Volcanics
        ("volcanics", "stratocone"): _VOLCANIC_RIM,
        ("volcanics", "caldera"): _VOLCANIC_RIM,
        ("volcanics", "stratovolcano"): _VOLCANIC_RIM,
        ("volcanics", "ring"): _VOLCANIC_RIM,
        ("volcanics", "shield"): _VOLCANIC_SLOPE,
        ("volcanics", "cinder cone"): _VOLCANIC_SLOPE,
        ("volcanics", "scoria_cone"): _VOLCANIC_SLOPE,
        ("volcanics", "cone"): _VOLCANIC_SLOPE,
        ("volcanics", "dome"): _VOLCANIC_SLOPE,
        ("volcanics", "scoria"): _VOLCANIC_SLOPE,
        ("volcanics", "seamount"): _VOLCANIC_SEAMOUNT,
        # Impacts
        ("impacts", "peak_ring"): _IMPACT_RING,
        ("impacts", "terraced_complex"): _IMPACT_RING,
        ("impacts", "simple_bowl"): _IMPACT_RING,
        ("impacts", "crater"): _IMPACT_RING,
        ("impacts", "simple"): _IMPACT_RING,
        ("impacts", "complex"): _IMPACT_RING,
        # Structural
        ("structural", "rift"): _STRUCTURAL_RIFT,
        ("structural", "rift valley"): _STRUCTURAL_RIFT,
        ("structural", "fault"): _STRUCTURAL_RIFT,
        ("structural", "graben"): _STRUCTURAL_RIFT,
        ("structural", "horst"): _STRUCTURAL_RIFT,
        ("structural", "escarpment"): _STRUCTURAL_RIFT,
        ("structural", "spreading ridge"): _STRUCTURAL_RIFT,
        ("structural", "trough"): _STRUCTURAL_TROUGH,
        ("structural", "transform trough"): _STRUCTURAL_TROUGH,
        ("structural", "subduction trench"): _STRUCTURAL_TROUGH,
        ("structural", "structural basin"): _STRUCTURAL_TROUGH,
    }
)


def landform_profile(group_key: str, kind: str) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead landform `(group_key, kind)`."""
    return _require(LANDFORM_PROFILES, (group_key, kind), "landform", f"{group_key}:{kind}")


# --- 6. All 7 Magic Systems & Structured Sub-Features ---

MAGIC_PROFILES: Mapping[tuple[str, str], EncounterProfile] = MappingProxyType(
    {
        ("fire", "vent"): EncounterProfile(
            body=BodyModifier(hard_exclude=True, cause="ember-vent"),
            civic=CivicModifier(working_pull=0.70),
            way=WayModifier(road_cost_mult=4.0, avoid_core=True),
            summary="Open volcanic fire vent excludes building while drawing foundry rings around it.",
        ),
        ("fire", "geothermal"): EncounterProfile(
            body=BodyModifier(favor_mult=1.25, cause="ember-geothermal"),
            civic=CivicModifier(working_pull=0.55),
            way=WayModifier(),
            summary="Warm geothermal veins attract kilns, bathhouses and winter-proof hearthworks.",
        ),
        ("veil", "opening"): EncounterProfile(
            body=BodyModifier(hard_exclude=True, cause="veil-opening"),
            civic=CivicModifier(sacred_pull=0.65, fortify_pull=0.45),
            way=WayModifier(road_cost_mult=5.0, avoid_core=True),
            summary="Unstable Veil opening enforces a warded exclusion ring and fortified precincts.",
        ),
        ("veil", "tear"): EncounterProfile(
            body=BodyModifier(favor_mult=0.85, cause="veil-ward"),
            civic=CivicModifier(sacred_pull=0.40, fortify_pull=0.30),
            way=WayModifier(road_cost_mult=1.35),
            summary="Veil discontinuity demands warded customs courts and vigilant inner watches.",
        ),
        ("greenwood", "grove"): EncounterProfile(
            body=BodyModifier(favor_mult=0.58, preserve_grove=True, cause="greenwood-grove"),
            civic=CivicModifier(garden_pull=0.90, working_pull=-0.35),
            way=WayModifier(road_cost_mult=1.85),
            summary="Living Greenwood grove resists clearing, preserving woven canopy reserves.",
        ),
        ("salt", "crust"): EncounterProfile(
            body=BodyModifier(favor_mult=0.62, cause="salt-pans"),
            civic=CivicModifier(working_pull=0.65, sacred_pull=0.30, garden_pull=-0.55),
            way=WayModifier(road_cost_mult=1.25),
            summary="Crystalline salt crust suppresses gardens while supporting brine and curing works.",
        ),
        ("hallowed", "sanctuary"): EncounterProfile(
            body=BodyModifier(favor_mult=1.35, cause="hallowed-sanctuary"),
            civic=CivicModifier(sacred_pull=1.05, garden_pull=0.25, working_pull=-0.45),
            way=WayModifier(road_cost_mult=0.95),
            summary="Hallowed ground draws serene cloisters and temples while quieting heavy industry.",
        ),
        ("aurora", "crystal"): EncounterProfile(
            body=BodyModifier(favor_mult=1.20, cause="aurora-crystal"),
            civic=CivicModifier(sacred_pull=0.55, working_pull=0.35),
            way=WayModifier(),
            summary="Aurora crystal outcrop anchors radiant observatories and glass-craft guilds.",
        ),
        ("aurora", "ley"): EncounterProfile(
            body=BodyModifier(cause="aurora-ley"),
            civic=CivicModifier(sacred_pull=0.25),
            way=WayModifier(),
            summary="Aurora ley axis subtly aligns civic processional ways and luminous plazas.",
        ),
        ("pressure", "locus"): EncounterProfile(
            body=BodyModifier(hard_exclude=True, cause="pressure-locus"),
            civic=CivicModifier(working_pull=0.40, fortify_pull=0.55),
            way=WayModifier(road_cost_mult=3.5, avoid_core=True),
            summary="Volatile Pressure locus bars its eye while driving baffled vaults and windworks.",
        ),
        ("pressure", "flux"): EncounterProfile(
            body=BodyModifier(cause="pressure-flux"),
            civic=CivicModifier(fortify_pull=0.25),
            way=WayModifier(road_cost_mult=1.15),
            summary="Ambient Pressure flux steers sheltered street alignments and braced masonry.",
        ),
    }
)


def magic_profile(craft_key: str, feature_kind: str) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead magic `(craft_key, feature_kind)`."""
    return _require(
        MAGIC_PROFILES, (craft_key, feature_kind), "magic", f"{craft_key}:{feature_kind}"
    )


# --- 7. All 32 Resources from catalogues.resources.sources.SOURCES ---

_METAL_ORE = EncounterProfile(
    body=BodyModifier(favor_mult=1.10, cause="metal-ore"),
    civic=CivicModifier(working_pull=0.65, fortify_pull=0.20),
    way=WayModifier(road_cost_mult=1.05),
    summary="Metalliferous vein draws smelters, assay yards and guarded mineheads.",
)
_STONE_QUARRY = EncounterProfile(
    body=BodyModifier(favor_mult=1.05, cause="stone-quarry"),
    civic=CivicModifier(working_pull=0.55),
    way=WayModifier(road_cost_mult=1.10),
    summary="Workable stone, clay or gem bed anchors mason yards and quarry roads.",
)
_FUEL_MINERAL = EncounterProfile(
    body=BodyModifier(favor_mult=1.05, cause="fuel-mineral"),
    civic=CivicModifier(working_pull=0.60, garden_pull=-0.15),
    way=WayModifier(road_cost_mult=1.05),
    summary="Fuel or industrial mineral deposit intensifies kiln, dye and chemical quarters.",
)
_TIMBER_STAND = EncounterProfile(
    body=BodyModifier(favor_mult=1.02, preserve_grove=True, cause="timber-stand"),
    civic=CivicModifier(working_pull=0.45, garden_pull=0.30),
    way=WayModifier(road_cost_mult=1.10),
    summary="Managed timber stand balances sawmills and shipwright yards with preserved groves.",
)
_BOTANICAL_HARVEST = EncounterProfile(
    body=BodyModifier(favor_mult=1.08, cause="botanical-harvest"),
    civic=CivicModifier(working_pull=0.35, garden_pull=0.40),
    way=WayModifier(road_cost_mult=0.98),
    summary="Specialty botanical stand nurtures apothecary gardens, dye beds and spice courts.",
)
_FUNGAL_HARVEST = EncounterProfile(
    body=BodyModifier(favor_mult=1.05, cause="fungal-harvest"),
    civic=CivicModifier(working_pull=0.40, garden_pull=0.25),
    way=WayModifier(road_cost_mult=1.05),
    summary="Rich fungal beds sustain shaded spore-cellars and market harvest lanes.",
)
_MARINE_HARVEST = EncounterProfile(
    body=BodyModifier(favor_mult=1.10, cause="marine-harvest"),
    civic=CivicModifier(working_pull=0.50),
    way=WayModifier(),
    summary="Nearshore shell or coral bank intensifies coastal processing quays and artisan stalls.",
)

RESOURCE_PROFILES: Mapping[str, EncounterProfile] = MappingProxyType(
    {
        # Metals
        "Copper": _METAL_ORE,
        "Iron": _METAL_ORE,
        "Tin": _METAL_ORE,
        "Lead": _METAL_ORE,
        "Gold": _METAL_ORE,
        "Silver": _METAL_ORE,
        "Mercury": _METAL_ORE,
        # Stone, clay and gems
        "Gems": _STONE_QUARRY,
        "Marble": _STONE_QUARRY,
        "Obsidian": _STONE_QUARRY,
        "Fine clay": _STONE_QUARRY,
        # Fuel and industrial minerals
        "Sulphur": _FUEL_MINERAL,
        "Salt": _FUEL_MINERAL,
        "Graphite": _FUEL_MINERAL,
        "Coal": _FUEL_MINERAL,
        "Oil": _FUEL_MINERAL,
        "Peat": _FUEL_MINERAL,
        # Timber and enchanted timber
        "Hardwood": _TIMBER_STAND,
        "Straight timber": _TIMBER_STAND,
        "Sandalwood": _TIMBER_STAND,
        "Ironwood": _TIMBER_STAND,
        "Greenwood timber": _TIMBER_STAND,
        # Botanicals
        "Resin": _BOTANICAL_HARVEST,
        "Medicinal plants": _BOTANICAL_HARVEST,
        "Dye plants": _BOTANICAL_HARVEST,
        "Spices": _BOTANICAL_HARVEST,
        "Fibres": _BOTANICAL_HARVEST,
        # Fungi
        "Edible fungi": _FUNGAL_HARVEST,
        "Healing fungi": _FUNGAL_HARVEST,
        # Marine
        "Pearl shell": _MARINE_HARVEST,
        "Dye shell": _MARINE_HARVEST,
        "Coral": _MARINE_HARVEST,
    }
)


def resource_profile(material: str) -> EncounterProfile:
    """Resolve the urban encounter profile for one of the 32 Copperhead resource materials."""
    return _require(RESOURCE_PROFILES, material, "resource", material)


# --- 8. All 7 Ecosystem Families + Strange Flora + Ancient Groves ---

ECOSYSTEM_PROFILES: Mapping[str, EncounterProfile] = MappingProxyType(
    {
        "mushroom": EncounterProfile(
            body=BodyModifier(favor_mult=0.72, preserve_grove=True, cause="fungal-clearings"),
            civic=CivicModifier(garden_pull=0.35),
            way=WayModifier(road_cost_mult=1.45),
            summary="Giant fungal canopy carves sheltered clearings around towering mycelium caps.",
        ),
        "forest": EncounterProfile(
            body=BodyModifier(preserve_grove=True, cause="woodland-clearings"),
            civic=CivicModifier(garden_pull=0.45),
            way=WayModifier(road_cost_mult=1.08),
            summary="Mature woodland leaves greenbelts and shady timbered commons inside the city.",
        ),
        "jungle": EncounterProfile(
            body=BodyModifier(preserve_grove=True, cause="jungle-clearings"),
            civic=CivicModifier(garden_pull=0.45),
            way=WayModifier(road_cost_mult=1.20),
            summary="Dense rainforest canopy keeps wet green clearings woven between raised wards.",
        ),
        "grassland": EncounterProfile(
            body=BodyModifier(favor_mult=1.10, cause="verdant-meadow"),
            civic=CivicModifier(garden_pull=0.35),
            way=WayModifier(road_cost_mult=0.95),
            summary="Open meadow country welcomes broad garden quarters and level approach roads.",
        ),
        "swamp": EncounterProfile(
            body=BodyModifier(favor_mult=0.78, cause="wetland-margin"),
            civic=CivicModifier(garden_pull=0.15),
            way=WayModifier(road_cost_mult=1.35),
            summary="Wetland margin constrains footing and pushes principal ways onto causeways.",
        ),
        "desert": EncounterProfile(
            body=BodyModifier(favor_mult=0.80, cause="arid-margin"),
            civic=CivicModifier(garden_pull=-0.35),
            way=WayModifier(road_cost_mult=1.10),
            summary="Arid country compresses housing into shaded dense lanes around water conduits.",
        ),
        "moor": EncounterProfile(
            body=BodyModifier(favor_mult=0.90, cause="moorland-heath"),
            civic=CivicModifier(),
            way=WayModifier(road_cost_mult=1.08),
            summary="Windswept moor and tundra encourage compact stone wards along firmer rises.",
        ),
        "strange": EncounterProfile(
            body=BodyModifier(favor_mult=0.82, preserve_grove=True, cause="strange-flora"),
            civic=CivicModifier(sacred_pull=0.35),
            way=WayModifier(road_cost_mult=1.25),
            summary="Otherworldly tear-borne flora becomes a guarded curiosity and sacred botanical park.",
        ),
        "ancient-grove": EncounterProfile(
            body=BodyModifier(favor_mult=0.60, preserve_grove=True, cause="ancient-grove"),
            civic=CivicModifier(garden_pull=0.60),
            way=WayModifier(road_cost_mult=1.7),
            summary="Old-growth stand resists felling and anchors civic parks and forest sanctuaries.",
        ),
    }
)


def ecosystem_profile(family: str) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead ecosystem family or special stand."""
    return _require(ECOSYSTEM_PROFILES, family, "ecosystem", family)


# --- 9. All Wildlife Sites & Magic Silences ---


def _wildlife_hazard_entry(*, dangerous: bool, summary: str) -> EncounterProfile:
    return EncounterProfile(
        body=BodyModifier(hard_exclude=dangerous, cause="wildlife-hazard"),
        civic=CivicModifier(fortify_pull=0.55),
        way=WayModifier(road_cost_mult=2.5, avoid_core=True),
        summary=summary,
    )


_WILDLIFE_SILENCE = EncounterProfile(
    body=BodyModifier(favor_mult=0.80, cause="magic-silence"),
    civic=CivicModifier(sacred_pull=0.25, fortify_pull=0.20),
    way=WayModifier(road_cost_mult=1.10),
    summary="Animal-free silence evokes solemn vigilance, shrines and guarded outer watches.",
)
_WILDLIFE_REEF = EncounterProfile(
    body=BodyModifier(favor_mult=1.05, cause="living-reef"),
    civic=CivicModifier(working_pull=0.40, garden_pull=0.15),
    way=WayModifier(),
    summary="Living reef shelters harbor basins while supporting pearl, shell and fishery craft.",
)
_WILDLIFE_BENIGN = EncounterProfile(
    body=BodyModifier(cause="wildlife-site"),
    civic=CivicModifier(working_pull=0.20, garden_pull=0.15),
    way=WayModifier(),
    summary="Benign animal grounds encourage taming yards, pastures and green buffers.",
)
_WILDLIFE_RIVER_WORK = EncounterProfile(
    body=BodyModifier(cause="wildlife-site"),
    civic=CivicModifier(working_pull=0.20, garden_pull=0.15),
    way=WayModifier(road_cost_mult=1.15),
    summary="Beast-altered river reaches shape sluiceworks, ferries and waterside margins.",
)
_DANGEROUS_SITE_PROFILE = _wildlife_hazard_entry(
    dangerous=True,
    summary="Dangerous beast territory bars urban encroachment and drives fortified perimeter watches.",
)
_HAZARD_WORK_SAFE_PROFILE = _wildlife_hazard_entry(
    dangerous=False,
    summary="Beast-carved lair or scar draws defensive works and cautious road detours.",
)

WILDLIFE_PROFILES: Mapping[tuple[str, bool], EncounterProfile] = MappingProxyType(
    {
        # Hazard-prone wildlife works
        ("eaten-pass", False): _HAZARD_WORK_SAFE_PROFILE,
        ("eaten-pass", True): _DANGEROUS_SITE_PROFILE,
        ("bone-hills", False): _HAZARD_WORK_SAFE_PROFILE,
        ("bone-hills", True): _DANGEROUS_SITE_PROFILE,
        ("hoard", False): _HAZARD_WORK_SAFE_PROFILE,
        ("hoard", True): _DANGEROUS_SITE_PROFILE,
        ("beast-well", False): _HAZARD_WORK_SAFE_PROFILE,
        ("beast-well", True): _DANGEROUS_SITE_PROFILE,
        # Silence
        ("silence", False): _WILDLIFE_SILENCE,
        ("silence", True): _WILDLIFE_SILENCE,
        # Living reef
        ("living-reef", False): _WILDLIFE_REEF,
        ("living-reef", True): _DANGEROUS_SITE_PROFILE,
        # River-altering works
        ("drowned-valley", False): _WILDLIFE_RIVER_WORK,
        ("drowned-valley", True): _DANGEROUS_SITE_PROFILE,
        ("failing-river", False): _WILDLIFE_RIVER_WORK,
        ("failing-river", True): _DANGEROUS_SITE_PROFILE,
        # General habitat sites
        ("home", False): _WILDLIFE_BENIGN,
        ("home", True): _DANGEROUS_SITE_PROFILE,
        ("road", False): _WILDLIFE_BENIGN,
        ("road", True): _DANGEROUS_SITE_PROFILE,
        ("far", False): _WILDLIFE_BENIGN,
        ("far", True): _DANGEROUS_SITE_PROFILE,
        ("young", False): _WILDLIFE_BENIGN,
        ("young", True): _DANGEROUS_SITE_PROFILE,
    }
)


def wildlife_profile(site_kind: str, *, dangerous: bool = False) -> EncounterProfile:
    """Resolve the urban encounter profile for a Copperhead wildlife site or silence."""
    return _require(WILDLIFE_PROFILES, (site_kind, bool(dangerous)), "wildlife", site_kind)


# --- 10. Climate Extremes, Ocean Regimes & Summits ---

CLIMATE_OCEAN_PROFILES: Mapping[str, EncounterProfile] = MappingProxyType(
    {
        "storm-coast": EncounterProfile(
            body=BodyModifier(favor_mult=0.88, cause="storm-coast"),
            civic=CivicModifier(fortify_pull=0.45, wall_anchor=True),
            way=WayModifier(road_cost_mult=1.25),
            summary="Storm-lashed coast drives heavy sea-walls and sheltered inner harbor basins.",
        ),
        "upwelling": EncounterProfile(
            body=BodyModifier(favor_mult=1.12, cause="upwelling-fishery"),
            civic=CivicModifier(working_pull=0.50),
            way=WayModifier(),
            summary="Nutrient upwelling fuels dense fisheries, curing wharves and maritime trade.",
        ),
        "heavy-fog": EncounterProfile(
            body=BodyModifier(favor_mult=0.92, cause="fog-coast"),
            civic=CivicModifier(working_pull=0.20),
            way=WayModifier(road_cost_mult=1.15),
            summary="Persistent sea fog encourages beacon towers, bell-ways and tight lane grids.",
        ),
        "extreme-winter": EncounterProfile(
            body=BodyModifier(favor_mult=0.85, cause="extreme-winter"),
            civic=CivicModifier(fortify_pull=0.30, garden_pull=-0.35),
            way=WayModifier(road_cost_mult=1.20),
            summary="Severe winters compress urban fabric into wind-breaking blocks and heated cores.",
        ),
        "monsoon": EncounterProfile(
            body=BodyModifier(favor_mult=0.92, cause="monsoon-drainage"),
            civic=CivicModifier(garden_pull=0.30),
            way=WayModifier(road_cost_mult=1.20),
            summary="Monsoon cloudbursts carve retention basins, elevated roads and lush green drains.",
        ),
        "warm-plume": EncounterProfile(
            body=BodyModifier(favor_mult=1.18, cause="warm-plume"),
            civic=CivicModifier(garden_pull=0.35),
            way=WayModifier(road_cost_mult=0.95),
            summary="Warm current or geothermal microclimate extends open gardens and mild waterfronts.",
        ),
        "saline-lake": EncounterProfile(
            body=BodyModifier(favor_mult=0.90, cause="saline-lake"),
            civic=CivicModifier(working_pull=0.45, garden_pull=-0.30),
            way=WayModifier(road_cost_mult=1.10),
            summary="Saline lake shores draw evaporation pans and caravan saltworks over gardens.",
        ),
        "summit": EncounterProfile(
            body=BodyModifier(favor_mult=0.75, cause="high-summit"),
            civic=CivicModifier(sacred_pull=0.35, fortify_pull=0.55, wall_anchor=True),
            way=WayModifier(road_cost_mult=1.60),
            summary="Commanding peak anchors high citadels, beacon shrines and terraced switchbacks.",
        ),
    }
)


def climate_ocean_profile(kind: str) -> EncounterProfile:
    """Resolve the urban encounter profile for a climate extreme, ocean regime or summit."""
    return _require(CLIMATE_OCEAN_PROFILES, kind, "climate-ocean", kind)


__all__ = [
    "CASCADE_PROFILES",
    "CLIMATE_OCEAN_PROFILES",
    "ECOSYSTEM_PROFILES",
    "GLACIER_PROFILES",
    "LANDFORM_PROFILES",
    "MAGIC_PROFILES",
    "RESOURCE_PROFILES",
    "SPRING_PROFILES",
    "VALLEY_PROFILES",
    "WILDLIFE_PROFILES",
    "BodyModifier",
    "CivicModifier",
    "EncounterProfile",
    "GlacierRegime",
    "UnhandledUrbanEncounterError",
    "WayModifier",
    "cascade_profile",
    "climate_ocean_profile",
    "ecosystem_profile",
    "glacier_profile",
    "landform_profile",
    "magic_profile",
    "resource_profile",
    "spring_profile",
    "valley_profile",
    "wildlife_profile",
]
