"""Occupations, building functions, 5-channel nuisance profiles and 22 trade specialties.

Links all 7 magical crafts to `Craft`, models directional smoke/foulness/noise/disorder/stigma
nuisance siting, and fixes V2's wrong-occupation Baker fallback.
"""

from __future__ import annotations

from dataclasses import dataclass
from types import MappingProxyType

from atlas.generation.copperhead.arrays import key
from atlas.generation.copperhead.catalogues.cultures.land import Craft
from atlas.generation.copperhead.catalogues.selection import Entry, unit
from atlas.generation.copperhead.catalogues.urban.districts import (
    DistrictTrait,
    SocialCharacter,
)
from atlas.generation.copperhead.chance import ranked

from .morphology import CityMorphology
from .site import (
    MorphologyBias,
    Occupation,
    ParcelSite,
    TradeSpecialty,
    TraitLift,
)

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
    """Smoke and ash plume intensity carried downwind [0, 1]."""
    foulness: float = 0.0
    """Effluent and stench intensity carried downstream [0, 1]."""
    noise: float = 0.0
    """Hammering, sawing or machinery sound pressure [0, 1]."""
    disorder: float = 0.0
    """Late-night transit rowdiness and crowd friction [0, 1]."""
    stigma: float = 0.0
    """Social prestige aversion on high-standing frontages [0, 1]."""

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


@dataclass(frozen=True)
class TradeGroundPull:
    """Declarative response of a trade specialty to local M1-M4 hydrology, earth and bazaar fields."""

    sea: float = 0.0
    """Gain from coastal sea or tidal harbor reach."""
    river: float = 0.0
    """Gain from perennial river frontage."""
    mill_head: float = 0.0
    """Gain from dropping river or cascade waterpower head."""
    metal: float = 0.0
    """Gain from local metal ore and industrial bazaar demand."""
    clay: float = 0.0
    """Gain from local pottery/brick clay availability."""
    wood: float = 0.0
    """Gain from local woodland, fungal canopy or medicinal springs."""
    food: float = 0.0
    """Gain from arable fertility and food bazaar demand."""
    transit: float = 0.0
    """Gain from incoming arrivals, travel flow and traveller contact."""
    prominence: float = 0.0
    """Gain from hilltop (+1) vs low valley (-1) elevation prominence."""

    def multiplier(self, site: ParcelSite) -> float:
        """Evaluate continuous M1-M4 physical site multiplier centered near 1.0."""
        g = site.ground
        raw = (
            1.0
            + self.sea * g.sea
            + self.river * g.river
            + self.mill_head * g.mill_head
            + self.metal * (0.70 * g.metal + 0.30 * (g.bazaar_industrial - 0.30))
            + self.clay * (g.clay - 0.25)
            + self.wood * (max(g.woodland, g.fungal, 0.70 * g.spring) - 0.20)
            + self.food * (0.55 * (g.fertility - 0.50) + 0.45 * (g.bazaar_food - 0.35))
            + self.transit * (max(g.arrivals, g.flow, g.contact) - 0.40)
            + self.prominence * g.prominence
        )
        return max(0.35, min(2.40, raw))


NEUTRAL_TRADE_PULL = TradeGroundPull()


@dataclass(frozen=True, kw_only=True)
class TradeSpec(Entry):
    """Authoritative declaration for one of the 22 trade/craft specialties."""

    key: TradeSpecialty
    """Serialized catalogue key for this trade specialty."""
    occupation: Occupation
    """Published building occupation hosting this trade."""
    nuisance: NuisanceProfile = CLEAN_NUISANCE
    """Five-channel directional nuisance profile."""
    ground_pull: TradeGroundPull = NEUTRAL_TRADE_PULL
    """Continuous M1-M4 hydrology, earth, relief and bazaar affinity."""
    standing_delta: float = 0.0
    """Regard shift propagated to neighboring street frontage."""
    standing_pref: float = 0.0
    """Minimum household standing preferred by genteel luxury trades."""
    trade_draw: float = 0.65
    """Intrinsic commercial custom draw [0, 1]."""
    residential_share: float = 0.35
    """Upper-storey household living share [0, 1]."""
    cluster_pull: float = 1.0
    """Strength of guild street-clustering with same-trade peers."""
    base_prevalence: float = 1.0
    """Baseline urban prevalence tier weight."""
    requires_water: bool = False
    """Whether this trade requires direct navigable sea, canal or river access."""
    craft: Craft | None = None
    """Magical craft medium harnessed by this trade, if magical."""
    economies: tuple[str, ...] = ()
    """Regional export and livelihood tokens feeding this trade."""
    morphologies: tuple[MorphologyBias, ...] = ()
    """Signature weight bonuses keyed by `CityMorphology`."""
    traits: tuple[TraitLift, ...] = ()
    """Signature weight bonuses keyed by `DistrictTrait`."""
    square_or_corner_mult: float = 1.0
    """Frontage multiplier on public squares and street corners."""
    elsewhere_mult: float = 1.0
    """Frontage multiplier on ordinary mid-block street fronts."""

    @property
    def published_as(self) -> str:
        """Published kebab-case trade tag derived from the specialty key."""
        return self.key.value

    def signature_weight(self, site: ParcelSite) -> float:
        """Evaluate weight for becoming one of a neighborhood's signature trades."""
        if not site.craft_open(self.craft):
            return 0.0
        if self.requires_water and not site.has_navigable_water():
            return 0.0
        ward = site.ward
        g = site.ground
        w = (
            SIGNATURE_CRAFT_WEIGHT * (0.65 + 0.70 * site.craft_strength(self.craft))
            if self.craft is not None
            else SIGNATURE_PLAIN_WEIGHT * self.base_prevalence
        )
        if any(e in self.economies for e in ward.economies):
            w += SIGNATURE_ECONOMY_ADD
        w += next((m.value for m in self.morphologies if m.morphology is ward.morphology), 0.0)
        if any(e in ("fish", "salt", "shipping", "timber") for e in self.economies):
            w += 1.50 * max(g.sea, g.river)
        if (
            self.nuisance.smoke > CRAFT_NUISANCE_THRESHOLD
            or self.nuisance.foulness > CRAFT_NUISANCE_THRESHOLD
        ):
            w += 1.25 * max(g.bazaar_industrial, g.mill_head, g.metal, g.clay)
        if (
            ward.social in (SocialCharacter.ESTATES, SocialCharacter.GUILD)
            and self.standing_pref >= GENTEEL_STANDING
        ):
            w += SIGNATURE_GENTEEL_ADD
        trait_set = frozenset(ward.traits)
        w += sum(item.addend for item in self.traits if item.trait in trait_set)
        return max(0.0, w * self.ground_pull.multiplier(site))

    def site_weight(self, site: ParcelSite) -> float:
        """Evaluate weight for siting this trade on `site` with M1-M4 physics and 5-channel nuisance."""
        ward = site.ward
        front = site.frontage
        g = site.ground
        if self.occupation not in ward.allowed_occupations or not site.craft_open(self.craft):
            return 0.0
        if self.requires_water and not site.has_navigable_water():
            return 0.0
        w = (TRADE_BASE_WEIGHT + TRADE_PER_DRAW * self.trade_draw) * self.base_prevalence
        if self.craft is not None:
            w *= 0.65 + 1.55 * site.craft_strength(self.craft)
        standing = front.effective_standing
        if standing < self.standing_pref:
            w *= BELOW_STANDING_TIMES
        elif self.standing_pref >= GENTEEL_STANDING:
            w *= 1.0 + GENTEEL_PER_STANDING * (standing - self.standing_pref)
        if self.key in ward.signatures:
            w *= SIGNATURE_TIMES
        if any(e in self.economies for e in ward.economies):
            w *= ECONOMY_TIMES
        peers = next(
            (item.peers for item in ward.street_trades if item.trade is self.key),
            0.0,
        )
        if peers > 0.0:
            w *= 1.0 + ward.clustering * self.cluster_pull * CLUSTER_PER_PEER * min(
                peers, CLUSTER_MOST_PEERS
            )
        w *= self.ground_pull.multiplier(site)
        w *= self.nuisance.site_multiplier(
            downwind=g.wind_alignment,
            downstream=g.downstream,
            standing=standing,
            segregation=ward.standing_segregation,
        )
        w *= self.square_or_corner_mult if front.square_or_corner else self.elsewhere_mult
        return max(TRADE_LEAST_WEIGHT, w)


_QUAYSIDE: tuple[MorphologyBias, ...] = (MorphologyBias(CityMorphology.CANAL_ARCHIPELAGO, 1.8),)
_HALLOWED: tuple[TraitLift, ...] = (TraitLift(DistrictTrait.HALLOWED_SANCTUARY, 1.6),)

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
        tuple[MorphologyBias, ...],
        tuple[TraitLift, ...],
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
        (),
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
        (),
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
        (),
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

_PREVALENCE_BY_TRADE: MappingProxyType[TradeSpecialty, tuple[float, bool]] = MappingProxyType(
    {
        # Tier 1: Ubiquitous daily livelihood trades across every neighborhood.
        TradeSpecialty.BAKER: (2.35, False),
        TradeSpecialty.PROVISIONER: (1.75, False),
        TradeSpecialty.TAVERN: (1.85, False),
        TradeSpecialty.CARPENTER: (1.55, False),
        TradeSpecialty.WEAVER: (1.50, False),
        TradeSpecialty.CHANDLER: (1.35, False),
        # Tier 2: Clustered guild & nuisance rows (dozens in major cities, tightly grouped).
        TradeSpecialty.SMITH: (1.15, False),
        TradeSpecialty.TANNER: (0.95, False),
        TradeSpecialty.POTTER: (0.95, False),
        TradeSpecialty.STABLES: (0.90, False),
        TradeSpecialty.MERCER: (0.85, False),
        TradeSpecialty.SHIPWRIGHT: (1.45, True),
        # Tier 3: High-standing specialists & evidenced magical crafts.
        TradeSpecialty.APOTHECARY: (0.46, False),
        TradeSpecialty.BOOKSELLER: (0.34, False),
        TradeSpecialty.JEWELER: (0.28, False),
        TradeSpecialty.FIRE_FORGE: (0.42, False),
        TradeSpecialty.AURORA_OBSERVATORY: (0.30, False),
        TradeSpecialty.PRESSURE_WORKS: (0.38, False),
        TradeSpecialty.SALT_REFINERY: (0.40, False),
        TradeSpecialty.GREENWOOD_CONSERVATORY: (0.36, False),
        TradeSpecialty.VEIL_CURIOSITY: (0.32, False),
        TradeSpecialty.HALLOWED_SCRIPTORIUM: (0.32, False),
    }
)

_PULL_BY_TRADE: MappingProxyType[TradeSpecialty, TradeGroundPull] = MappingProxyType(
    {
        TradeSpecialty.SMITH: TradeGroundPull(metal=0.95, mill_head=0.45),
        TradeSpecialty.CARPENTER: TradeGroundPull(wood=0.80, mill_head=0.35),
        TradeSpecialty.BAKER: TradeGroundPull(food=0.55, mill_head=0.25),
        TradeSpecialty.WEAVER: TradeGroundPull(food=0.30, river=0.25),
        TradeSpecialty.TANNER: TradeGroundPull(river=0.65, prominence=-0.35),
        TradeSpecialty.POTTER: TradeGroundPull(clay=1.15),
        TradeSpecialty.CHANDLER: TradeGroundPull(sea=0.85, river=0.35, transit=0.35),
        TradeSpecialty.APOTHECARY: TradeGroundPull(wood=0.60),
        TradeSpecialty.JEWELER: TradeGroundPull(metal=0.50, prominence=0.35),
        TradeSpecialty.BOOKSELLER: TradeGroundPull(prominence=0.35),
        TradeSpecialty.MERCER: TradeGroundPull(transit=0.40, prominence=0.25),
        TradeSpecialty.SHIPWRIGHT: TradeGroundPull(sea=1.15, river=0.65),
        TradeSpecialty.PROVISIONER: TradeGroundPull(food=0.65, sea=0.30, river=0.30, transit=0.35),
        TradeSpecialty.TAVERN: TradeGroundPull(transit=0.65),
        TradeSpecialty.STABLES: TradeGroundPull(transit=0.80),
        TradeSpecialty.FIRE_FORGE: TradeGroundPull(metal=0.85),
        TradeSpecialty.AURORA_OBSERVATORY: TradeGroundPull(prominence=0.75),
        TradeSpecialty.PRESSURE_WORKS: TradeGroundPull(sea=0.80, river=0.35),
        TradeSpecialty.SALT_REFINERY: TradeGroundPull(sea=0.75),
        TradeSpecialty.GREENWOOD_CONSERVATORY: TradeGroundPull(wood=0.85),
        TradeSpecialty.VEIL_CURIOSITY: TradeGroundPull(transit=0.45),
        TradeSpecialty.HALLOWED_SCRIPTORIUM: TradeGroundPull(prominence=0.55),
    }
)

TRADES: tuple[TradeSpec, ...] = tuple(
    TradeSpec(
        key=row[0],
        name=row[1],
        about=row[2],
        occupation=row[3],
        nuisance=row[4],
        ground_pull=_PULL_BY_TRADE[row[0]],
        standing_delta=row[5][0],
        standing_pref=row[5][1],
        trade_draw=row[5][2],
        residential_share=row[5][3],
        cluster_pull=row[5][4],
        base_prevalence=_PREVALENCE_BY_TRADE[row[0]][0],
        requires_water=_PREVALENCE_BY_TRADE[row[0]][1],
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
    site: ParcelSite,
    count: int = 3,
) -> tuple[TradeSpecialty, ...]:
    """Draw `count` distinct signature trades for a neighborhood via `atlas_native.weighted_ranks`."""
    if count <= 0:
        return ()
    options = {key(0, spec.key.value): (spec.key, spec.signature_weight(site)) for spec in TRADES}
    ordered = ranked(seed, "street.signature_trades", [(area_key, options)])
    if not ordered or not ordered[0]:
        return ()
    return tuple(ordered[0][:count])


def draw_trade_for_site(seed: int, lot_key: int, site: ParcelSite) -> TradeSpecialty | None:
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
