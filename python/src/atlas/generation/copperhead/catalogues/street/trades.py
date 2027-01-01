"""Occupations, building functions, 5-channel nuisance profiles and 22 trade specialties.

Links all 7 magical crafts to `Craft`, models directional smoke/foulness/noise/disorder/stigma
nuisance siting, and fixes V2's wrong-occupation Baker fallback.
"""

from __future__ import annotations

from dataclasses import dataclass
from enum import StrEnum
from types import MappingProxyType

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    SocialCharacter,
    district_trait_spec,
)
from atlas.generation.copperhead.chance import ranked

from .morphology import DEFAULT_URBAN_FIELD, CityMorphology, UrbanFieldPoint

# Trade weighing calibration constants.
GENTEEL_STANDING = 0.30
SIGNATURE_CRAFT_WEIGHT = 3.2
SIGNATURE_PLAIN_WEIGHT = 0.25
CRAFT_NUISANCE_THRESHOLD = 0.25
SIGNATURE_ECONOMY_ADD = 1.65
SIGNATURE_GENTEEL_ADD = 1.25
TRADE_BASE_WEIGHT = 0.35
TRADE_PER_DRAW = 0.45
BELOW_STANDING_TIMES = 0.20
GENTEEL_PER_STANDING = 1.40
SIGNATURE_TIMES = 2.35
ECONOMY_TIMES = 1.45
CLUSTER_PER_PEER = 4.5
CLUSTER_MOST_PEERS = 2.5
TRADE_LEAST_WEIGHT = 0.02
NUISANCE_LEAST_TIMES = 0.10


class Occupation(StrEnum):
    """Six published building occupations matching `catalogue.json` `buildings` feature kinds."""

    HOUSE = "house"
    SHOP = "shop"
    WORKSHOP = "workshop"
    WAREHOUSE = "warehouse"
    INN = "inn"
    INSTITUTION = "institution"


class BuildingFunction(StrEnum):
    """Three frontend roof-colouring categories matching `realScaleStyles.ts`."""

    RESIDENTIAL = "residential"
    ECONOMIC = "economic"
    CIVIC = "civic"


OCCUPATION_FUNCTION: MappingProxyType[Occupation, BuildingFunction] = MappingProxyType(
    {
        Occupation.HOUSE: BuildingFunction.RESIDENTIAL,
        Occupation.SHOP: BuildingFunction.ECONOMIC,
        Occupation.WORKSHOP: BuildingFunction.ECONOMIC,
        Occupation.WAREHOUSE: BuildingFunction.ECONOMIC,
        Occupation.INN: BuildingFunction.ECONOMIC,
        Occupation.INSTITUTION: BuildingFunction.CIVIC,
    }
)


def occupation_function(occupation: Occupation) -> BuildingFunction:
    """Return the frontend roof-colouring function for `occupation`."""
    return OCCUPATION_FUNCTION[occupation]


@dataclass(frozen=True)
class NuisanceProfile:
    """Five directional neighborhood nuisance channels evaluated in one siting pass.

    - `smoke`: carried downwind along prevailing M1-M4 wind (forges, kilns, bakeries).
    - `foulness`: carried downstream along local water (tanneries, brine pans, stables).
    - `noise`: radial sound pressure (smithies, shipwrights, pressure works).
    - `disorder`: late-night rowdiness on transit routes (taverns, docks).
    - `stigma`: frontage prestige drag under standing segregation (tanneries, foundries).
    """

    smoke: float = 0.0
    foulness: float = 0.0
    noise: float = 0.0
    disorder: float = 0.0
    stigma: float = 0.0

    def total(self) -> float:
        """Combined scalar nuisance intensity [0, 1]."""
        return unit(
            0.28 * self.smoke
            + 0.28 * self.foulness
            + 0.20 * self.noise
            + 0.10 * self.disorder
            + 0.14 * self.stigma
        )

    def site_multiplier(
        self,
        *,
        downwind: float,
        downstream: float,
        standing: float,
        segregation: float,
    ) -> float:
        """Evaluate directional siting multiplier at a candidate lot.

        `downwind` in `[-1, +1]` (`+1` = downwind of core, `-1` = upwind).
        `downstream` in `[-1, +1]` (`+1` = downstream of core, `-1` = upstream).
        """
        upwind_drag = max(0.0, -downwind) * self.smoke * 0.65
        downwind_lift = max(0.0, downwind) * self.smoke * 0.35
        upstream_drag = max(0.0, -downstream) * self.foulness * 0.70
        downstream_lift = max(0.0, downstream) * self.foulness * 0.35
        prestige_pressure = max(0.0, standing - 0.45) * segregation
        frontage_drag = prestige_pressure * (
            0.55 * self.stigma + 0.45 * self.noise + 0.35 * self.disorder + 0.40 * self.foulness
        )
        raw = 1.0 + downwind_lift + downstream_lift - upwind_drag - upstream_drag - frontage_drag
        return max(NUISANCE_LEAST_TIMES, min(1.55, raw))


CLEAN_NUISANCE = NuisanceProfile()


class TradeSpecialty(StrEnum):
    """Twenty-two TTRPG trade and magical-craft specialties (15 mundane + 7 magic crafts)."""

    SMITH = "smith"
    CARPENTER = "carpenter"
    BAKER = "baker"
    WEAVER = "weaver"
    TANNER = "tanner"
    POTTER = "potter"
    CHANDLER = "chandler"
    APOTHECARY = "apothecary"
    JEWELER = "jeweler"
    BOOKSELLER = "bookseller"
    MERCER = "mercer"
    SHIPWRIGHT = "shipwright"
    PROVISIONER = "provisioner"
    TAVERN = "tavern-inn"
    STABLES = "stables"
    FIRE_FORGE = "fire-forge"
    AURORA_OBSERVATORY = "aurora-observatory"
    PRESSURE_WORKS = "pressure-works"
    SALT_REFINERY = "salt-refinery"
    GREENWOOD_CONSERVATORY = "greenwood-conservatory"
    VEIL_CURIOSITY = "veil-curiosity"
    HALLOWED_SCRIPTORIUM = "hallowed-scriptorium"


@dataclass(frozen=True)
class SignatureGround:
    """Neighborhood inputs weighed when drawing its signature trades."""

    practised_crafts: tuple[Craft, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    economies: tuple[str, ...] = ()
    morphology: CityMorphology = CityMorphology.ORGANIC_WEB
    fields: UrbanFieldPoint = DEFAULT_URBAN_FIELD
    social: SocialCharacter | None = SocialCharacter.GUILD


@dataclass(frozen=True)
class TradeSite:
    """Lot-level context weighed when assigning a trade specialty to one commercial/work site."""

    allowed: tuple[Occupation, ...] = (Occupation.SHOP, Occupation.INN)
    standing: float = 0.50
    clustering: float = 0.56
    practised_crafts: tuple[Craft, ...] = ()
    traits: tuple[DistrictTrait, ...] = ()
    signatures: tuple[TradeSpecialty, ...] = ()
    economies: tuple[str, ...] = ()
    street_trades: tuple[tuple[TradeSpecialty, float], ...] = ()
    standing_segregation: float = 0.50
    square_or_corner: bool = False
    downwind: float = 0.0
    downstream: float = 0.0

    def peer_count(self, trade: TradeSpecialty) -> float:
        return next((count for item, count in self.street_trades if item is trade), 0.0)


@dataclass(frozen=True, kw_only=True)
class TradeSpec:
    """Authoritative declaration for one of the 22 trade/craft specialties."""

    key: TradeSpecialty
    name: str
    about: str
    occupation: Occupation
    nuisance: NuisanceProfile = CLEAN_NUISANCE
    standing_delta: float = 0.0
    standing_pref: float = 0.0
    trade_draw: float = 0.65
    residential_share: float = 0.35
    cluster_pull: float = 1.0
    craft: Craft | None = None
    economies: tuple[str, ...] = ()
    morphologies: tuple[tuple[CityMorphology, float], ...] = ()
    traits: tuple[tuple[DistrictTrait, float], ...] = ()
    square_or_corner_mult: float = 1.0
    elsewhere_mult: float = 1.0

    @property
    def published_as(self) -> str:
        """Published kebab-case trade tag derived from the specialty key."""
        return self.key.value

    def craft_open(
        self,
        practised_crafts: tuple[Craft, ...],
        traits: tuple[DistrictTrait, ...],
    ) -> bool:
        """True when this trade requires no craft, or its craft is practised/evidenced locally."""
        if self.craft is None:
            return True
        if self.craft in practised_crafts:
            return True
        return any(district_trait_spec(trait).craft is self.craft for trait in traits)

    def signature_weight(self, ground: SignatureGround) -> float:
        """Evaluate weight for becoming one of a neighborhood's signature trades."""
        if not self.craft_open(ground.practised_crafts, ground.traits):
            return 0.0
        w = SIGNATURE_CRAFT_WEIGHT if self.craft is not None else SIGNATURE_PLAIN_WEIGHT
        if any(e in self.economies for e in ground.economies):
            w += SIGNATURE_ECONOMY_ADD
        w += next((val for m, val in self.morphologies if m is ground.morphology), 0.0)
        if any(e in ("fish", "salt", "shipping", "timber") for e in self.economies):
            w += 1.50 * ground.fields.freight_pull
        if (
            self.nuisance.smoke > CRAFT_NUISANCE_THRESHOLD
            or self.nuisance.foulness > CRAFT_NUISANCE_THRESHOLD
        ):
            w += 1.40 * ground.fields.craft_pull
        if (
            ground.social in (SocialCharacter.ESTATES, SocialCharacter.GUILD)
            and self.standing_pref >= GENTEEL_STANDING
        ):
            w += SIGNATURE_GENTEEL_ADD
        trait_set = frozenset(ground.traits)
        w += sum(val for trait, val in self.traits if trait in trait_set)
        return max(0.0, w)

    def site_weight(self, site: TradeSite) -> float:
        """Evaluate weight for siting this trade on `site` with 5-channel directional nuisance."""
        if self.occupation not in site.allowed or not self.craft_open(
            site.practised_crafts, site.traits
        ):
            return 0.0
        w = TRADE_BASE_WEIGHT + TRADE_PER_DRAW * self.trade_draw
        if site.standing < self.standing_pref:
            w *= BELOW_STANDING_TIMES
        elif self.standing_pref >= GENTEEL_STANDING:
            w *= 1.0 + GENTEEL_PER_STANDING * (site.standing - self.standing_pref)
        if self.key in site.signatures:
            w *= SIGNATURE_TIMES
        if any(e in self.economies for e in site.economies):
            w *= ECONOMY_TIMES
        peers = site.peer_count(self.key)
        if peers > 0.0:
            w *= 1.0 + site.clustering * self.cluster_pull * CLUSTER_PER_PEER * min(
                peers, CLUSTER_MOST_PEERS
            )
        w *= self.nuisance.site_multiplier(
            downwind=site.downwind,
            downstream=site.downstream,
            standing=site.standing,
            segregation=site.standing_segregation,
        )
        w *= self.square_or_corner_mult if site.square_or_corner else self.elsewhere_mult
        return max(TRADE_LEAST_WEIGHT, w)


_QUAYSIDE: tuple[tuple[CityMorphology, float], ...] = ((CityMorphology.CANAL_ARCHIPELAGO, 1.8),)
_YARDSIDE: tuple[tuple[CityMorphology, float], ...] = ()
_HALLOWED: tuple[tuple[DistrictTrait, float], ...] = ((DistrictTrait.HALLOWED_SANCTUARY, 1.6),)

# Compact table of all 22 trade specialties (15 mundane + 7 magic crafts).
_TRADE_ROWS: tuple[
    tuple[
        TradeSpecialty,
        str,
        str,
        Occupation,
        NuisanceProfile,
        tuple[float, float, float, float, float],
        Craft | None,
        tuple[str, ...],
        tuple[tuple[CityMorphology, float], ...],
        tuple[tuple[DistrictTrait, float], ...],
        tuple[float, float],
    ],
    ...,
] = (
    (
        TradeSpecialty.SMITH,
        "Smith",
        "Blacksmith forge hammering tools, nails, hinges and harness iron.",
        Occupation.WORKSHOP,
        NuisanceProfile(smoke=0.65, noise=0.75, stigma=0.15),
        (-0.06, 0.0, 0.70, 0.34, 1.15),
        None,
        ("ore", "craft"),
        _YARDSIDE,
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.CARPENTER,
        "Carpenter",
        "Joiner and timber-wright shaping beams, shutters, carts and casks.",
        Occupation.WORKSHOP,
        NuisanceProfile(noise=0.45),
        (-0.02, 0.0, 0.55, 0.36, 1.05),
        None,
        ("timber", "craft"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.BAKER,
        "Baker",
        "Neighborhood oven-house firing loaves and pies from dawn.",
        Occupation.SHOP,
        NuisanceProfile(smoke=0.22),
        (0.02, 0.0, 0.80, 0.42, 0.70),
        None,
        ("grain", "service"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.WEAVER,
        "Weaver",
        "Loom-house and cloth shop spinning wool, flax and dyed bolts.",
        Occupation.SHOP,
        NuisanceProfile(noise=0.14),
        (0.05, 0.12, 0.72, 0.44, 1.25),
        None,
        ("livestock", "cloth", "craft"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.TANNER,
        "Tanner",
        "Lime-pit and bark-vat tannery curing hides downstream of residential quarters.",
        Occupation.WORKSHOP,
        NuisanceProfile(foulness=0.95, stigma=0.85, smoke=0.15),
        (-0.22, 0.0, 0.35, 0.24, 1.40),
        None,
        ("livestock", "hunting"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.POTTER,
        "Potter",
        "Kiln yard turning jars, roof tiles and glazed kitchenware.",
        Occupation.WORKSHOP,
        NuisanceProfile(smoke=0.55, noise=0.20),
        (-0.04, 0.0, 0.52, 0.36, 1.20),
        None,
        ("ore", "craft"),
        _YARDSIDE,
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.CHANDLER,
        "Chandler",
        "Lamp-oil, tallow, cordage and vessel outfitter beside busy markets and quays.",
        Occupation.SHOP,
        NuisanceProfile(foulness=0.20, smoke=0.12),
        (0.03, 0.08, 0.76, 0.40, 1.00),
        None,
        ("fish", "transport", "service"),
        _QUAYSIDE,
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.APOTHECARY,
        "Apothecary",
        "Herbarium, salve-shop and compounding counter trading remedies and pigments.",
        Occupation.SHOP,
        NuisanceProfile(smoke=0.08),
        (0.11, 0.25, 0.82, 0.40, 0.95),
        None,
        ("service", "timber", "peat"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.JEWELER,
        "Jeweler",
        "Goldsmith and lapidary bench clustered on high-standing squares and arcades.",
        Occupation.SHOP,
        CLEAN_NUISANCE,
        (0.18, 0.46, 0.90, 0.36, 1.45),
        None,
        ("ore", "craft", "service"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.BOOKSELLER,
        "Bookseller",
        "Stationer, binder and scroll-dealer anchored near academies and sacred courts.",
        Occupation.SHOP,
        CLEAN_NUISANCE,
        (0.16, 0.40, 0.84, 0.38, 1.35),
        None,
        ("service", "craft"),
        (),
        _HALLOWED,
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.MERCER,
        "Mercer",
        "Fine-textile and silk merchant lining prime commercial corners.",
        Occupation.SHOP,
        CLEAN_NUISANCE,
        (0.14, 0.34, 0.92, 0.38, 1.40),
        None,
        ("transport", "service", "livestock", "cloth"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.SHIPWRIGHT,
        "Shipwright",
        "Boat-shed, caulking slip and oar-yard hugging river and harbor frontages.",
        Occupation.WORKSHOP,
        NuisanceProfile(smoke=0.25, noise=0.65),
        (0.02, 0.0, 0.62, 0.28, 1.30),
        None,
        ("fish", "timber", "transport"),
        _QUAYSIDE,
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.PROVISIONER,
        "Provisioner",
        "Bulk granary, salt-fish storehouse and wagon-factoring warehouse.",
        Occupation.WAREHOUSE,
        NuisanceProfile(noise=0.24, foulness=0.15),
        (0.01, 0.0, 0.65, 0.18, 1.15),
        None,
        ("grain", "fish", "transport"),
        _QUAYSIDE,
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.TAVERN,
        "Tavern and inn",
        "Taproom and travellers' lodgings drawing corners, gates and market squares.",
        Occupation.INN,
        NuisanceProfile(noise=0.30, disorder=0.55),
        (0.06, 0.0, 0.95, 0.68, 0.75),
        None,
        ("transport", "service", "grain"),
        (),
        (),
        (1.65, 0.45),
    ),
    (
        TradeSpecialty.STABLES,
        "Stables",
        "Livery barn, hayloft and pack-animal yard serving caravan gates.",
        Occupation.WAREHOUSE,
        NuisanceProfile(foulness=0.55, noise=0.35, stigma=0.25),
        (-0.05, 0.0, 0.58, 0.16, 1.10),
        None,
        ("transport", "livestock"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.FIRE_FORGE,
        "Fire forge",
        "Geothermal crucible and ember-flue foundry tapping Fire magic veins.",
        Occupation.WORKSHOP,
        NuisanceProfile(smoke=0.85, noise=0.75, stigma=0.10),
        (0.06, 0.15, 0.85, 0.30, 1.35),
        Craft.FIRE,
        ("ore", "craft"),
        _YARDSIDE,
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.AURORA_OBSERVATORY,
        "Aurora observatory",
        "Glazed crystal archive and light-measuring gallery tuned to Aurora curtains.",
        Occupation.INSTITUTION,
        CLEAN_NUISANCE,
        (0.22, 0.35, 0.72, 0.25, 1.20),
        Craft.AURORA,
        ("service",),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.PRESSURE_WORKS,
        "Pressure works",
        "Wind-baffled vault, pneumatic hoist and ballast workshop harnessing Pressure.",
        Occupation.WORKSHOP,
        NuisanceProfile(noise=0.65, disorder=0.15),
        (0.04, 0.10, 0.78, 0.26, 1.30),
        Craft.PRESSURE,
        ("craft", "transport"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.SALT_REFINERY,
        "Salt refinery",
        "Brine-evaporation yard, crystal curing house and witness vault of Salt craft.",
        Occupation.WORKSHOP,
        NuisanceProfile(foulness=0.50, stigma=0.30, smoke=0.15),
        (0.05, 0.10, 0.76, 0.26, 1.35),
        Craft.SALT,
        ("water", "salt", "ore", "craft"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.GREENWOOD_CONSERVATORY,
        "Greenwood conservatory",
        "Living-wood shaping house, grafted greenhouse and sap-wright shop.",
        Occupation.SHOP,
        CLEAN_NUISANCE,
        (0.18, 0.25, 0.80, 0.38, 1.25),
        Craft.GREENWOOD,
        ("timber", "service"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.VEIL_CURIOSITY,
        "Veil curiosity",
        "Bonded threshold warehouse and recovery broker trading Veil-borne goods.",
        Occupation.SHOP,
        NuisanceProfile(disorder=0.25, stigma=0.35),
        (0.08, 0.20, 0.86, 0.34, 1.25),
        Craft.VEIL,
        ("service", "craft"),
        (),
        (),
        (1.0, 1.0),
    ),
    (
        TradeSpecialty.HALLOWED_SCRIPTORIUM,
        "Hallowed scriptorium",
        "Votive chancery, relic bindery and sanctuary archive on Hallowed ground.",
        Occupation.INSTITUTION,
        CLEAN_NUISANCE,
        (0.24, 0.30, 0.75, 0.28, 1.20),
        Craft.HALLOWED,
        ("service",),
        (),
        _HALLOWED,
        (1.0, 1.0),
    ),
)

TRADES: tuple[TradeSpec, ...] = tuple(
    TradeSpec(
        key=row[0],
        name=row[1],
        about=row[2],
        occupation=row[3],
        nuisance=row[4],
        standing_delta=row[5][0],
        standing_pref=row[5][1],
        trade_draw=row[5][2],
        residential_share=row[5][3],
        cluster_pull=row[5][4],
        craft=row[6],
        economies=row[7],
        morphologies=row[8],
        traits=row[9],
        square_or_corner_mult=row[10][0],
        elsewhere_mult=row[10][1],
    )
    for row in _TRADE_ROWS
)

TRADE_BY_KEY: MappingProxyType[TradeSpecialty, TradeSpec] = MappingProxyType(
    {spec.key: spec for spec in TRADES}
)


def trade_spec(specialty: TradeSpecialty) -> TradeSpec:
    """Return the authoritative specification for one `TradeSpecialty`."""
    return TRADE_BY_KEY[specialty]


def draw_signature_trades(
    seed: int,
    area_key: int,
    ground: SignatureGround,
    count: int = 3,
) -> tuple[TradeSpecialty, ...]:
    """Draw `count` distinct signature trades for a neighborhood via `atlas_native.weighted_ranks`."""
    if count <= 0:
        return ()
    options = {key(0, spec.key.value): (spec.key, spec.signature_weight(ground)) for spec in TRADES}
    ordered = ranked(seed, "street.signature_trades", [(area_key, options)])
    if not ordered or not ordered[0]:
        return ()
    return tuple(ordered[0][:count])


def draw_trade_for_site(seed: int, lot_key: int, site: TradeSite) -> TradeSpecialty | None:
    """Draw a compatible trade specialty for `site`, or None when no trade is craft-eligible."""
    options: dict[int, tuple[TradeSpecialty, float]] = {}
    for spec in TRADES:
        weight = spec.site_weight(site)
        if weight > 0.0:
            options[key(0, spec.key.value)] = (spec.key, weight)
    if not options:
        return None
    ordered = ranked(seed, "street.site_trade", [(lot_key, options)])
    if ordered and ordered[0]:
        return ordered[0][0]
    return next(iter(options.values()))[0]
