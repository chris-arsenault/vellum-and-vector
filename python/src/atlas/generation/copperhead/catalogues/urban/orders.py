"""Civic orders, spatial governance postures and continuous M1-M4 civic weighing for M5 Urban.

A city's civic order governs its spatial posture (fortification, planning, standing segregation,
wealth spread, use mixing and citadel focus) independently of how its districts earn a living.
"""

from dataclasses import dataclass
from enum import StrEnum

from atlas.contracts import Record
from atlas.generation.copperhead.catalogues.realms import PolityForm
from atlas.generation.copperhead.catalogues.selection import Entry, unit

CIVIC_BASE_WEIGHT = 0.08
POLITY_FORM_BONUS = 0.85
POSTURE_DIRECT_SHARE = 0.25


class CivicOrder(StrEnum):
    """Orthogonal city-wide governance order shaping walls, planning and social sorting."""

    PRINCELY_SEAT = "princely-seat"
    COUNCIL_OF_ELDERS = "council-of-elders"
    AUTOCRACY = "autocracy"
    SLAVE_HOLDING = "slave-holding"
    FREEHOLD = "freehold"
    DEMOCRACY = "democracy"
    MERCHANT_COUNCIL = "merchant-council"
    THEOCRACY = "theocracy"


@dataclass(frozen=True)
class OrderPosture:
    """Continuous spatial posture [0, 1] consumed downstream without enum dispatch."""

    fortification: float = 0.55
    """Propensity to fortify and enclose urban ground behind walls."""
    planned_order: float = 0.50
    """Preference for axial, surveyed layouts over organic lane networks."""
    standing_segregation: float = 0.50
    """Strength of residential sorting by household standing and wealth."""
    wealth_spread: float = 0.50
    """Evenness of wealth across households (0 = stark disparity, 1 = broad commons)."""
    use_mixing: float = 0.65
    """Degree to which trade, craft workshops and housing share frontage."""
    citadel_focus: float = 0.45
    """Tendency to concentrate inner walls around a ruling citadel, palace or temple core."""

    def blend(self, other: "OrderPosture", share: float) -> "OrderPosture":
        """Interpolate smoothly toward another posture by `share` in [0, 1]."""
        t = unit(share)
        keep = 1.0 - t
        return OrderPosture(
            fortification=keep * self.fortification + t * other.fortification,
            planned_order=keep * self.planned_order + t * other.planned_order,
            standing_segregation=(
                keep * self.standing_segregation + t * other.standing_segregation
            ),
            wealth_spread=keep * self.wealth_spread + t * other.wealth_spread,
            use_mixing=keep * self.use_mixing + t * other.use_mixing,
            citadel_focus=keep * self.citadel_focus + t * other.citadel_focus,
        )

    def scaled_by(self, factor: float) -> "OrderPosture":
        """Scale every posture axis by a non-negative weight before normalization."""
        return OrderPosture(
            fortification=self.fortification * factor,
            planned_order=self.planned_order * factor,
            standing_segregation=self.standing_segregation * factor,
            wealth_spread=self.wealth_spread * factor,
            use_mixing=self.use_mixing * factor,
            citadel_focus=self.citadel_focus * factor,
        )

    def facts(self) -> Record:
        """Rounded camelCase posture values for city inspection records."""
        return {
            "fortification": round(self.fortification, 3),
            "plannedOrder": round(self.planned_order, 3),
            "standingSegregation": round(self.standing_segregation, 3),
            "wealthSpread": round(self.wealth_spread, 3),
            "useMixing": round(self.use_mixing, 3),
            "citadelFocus": round(self.citadel_focus, 3),
        }


def blend_postures(weighted: tuple[tuple[OrderPosture, float], ...]) -> OrderPosture:
    """Compute the normalized weighted mean of a sequence of `(posture, weight)` pairs."""
    total = sum(max(0.0, weight) for _, weight in weighted)
    if total <= 0.0:
        return OrderPosture()
    fortification = sum(p.fortification * max(0.0, w) for p, w in weighted) / total
    planned_order = sum(p.planned_order * max(0.0, w) for p, w in weighted) / total
    segregation = sum(p.standing_segregation * max(0.0, w) for p, w in weighted) / total
    wealth_spread = sum(p.wealth_spread * max(0.0, w) for p, w in weighted) / total
    use_mixing = sum(p.use_mixing * max(0.0, w) for p, w in weighted) / total
    citadel_focus = sum(p.citadel_focus * max(0.0, w) for p, w in weighted) / total
    return OrderPosture(
        fortification=unit(fortification),
        planned_order=unit(planned_order),
        standing_segregation=unit(segregation),
        wealth_spread=unit(wealth_spread),
        use_mixing=unit(use_mixing),
        citadel_focus=unit(citadel_focus),
    )


@dataclass(frozen=True)
class CivicGround:
    """Continuous M1-M4 institutional, commercial, sacred and security signals at a city."""

    council_check: float = 0.50
    """Strength of council checks and collective governance from M1 cultures [0, 1]."""
    hierarchy: float = 0.50
    """Administrative depth, lordship and dynastic authority from M1 cultures [0, 1]."""
    inequality: float = 0.35
    """Household stratification and bound-labor prevalence from M1 authority [0, 1]."""
    fortification_habit: float = 0.40
    """Cultural fortification tradition and martial mobilization from M1 war [0, 1]."""
    trade_openness: float = 0.50
    """Commercial openness, brokerage and market orientation from M1/M3 trade [0, 1]."""
    maritime_share: float = 0.25
    """Share of trade and realm links carried over sea or navigable rivers [0, 1]."""
    clergy_standing: float = 0.20
    """Faith holdings, pilgrimage pull and temple presence from M1/M2 [0, 1]."""
    wealth: float = 0.50
    """City and realm economic prosperity from M3 trade ledgers [0, 1]."""
    rival_pressure: float = 0.30
    """Border contestation and martial rivalry from M3 realms [0, 1]."""
    danger: float = 0.20
    """Local beast, frontier and raw-magic hazard from M4 civilization [0, 1]."""
    realm_capital: float = 0.0
    """Degree to which this city anchors a sovereign realm capital [0, 1]."""
    polity_form: PolityForm | None = None
    """Sovereign realm institutional form from M3, if claimed."""

    def weighted_orders(self) -> tuple[tuple["CivicOrderSpec", float], ...]:
        """Evaluate every catalogued civic order against this city's ground."""
        return tuple((spec, spec.weight(self)) for spec in CIVIC_ORDERS)

    def order_scores(self) -> tuple[tuple[CivicOrder, float], ...]:
        """Rank all catalogued civic orders from highest to lowest weight."""
        pairs = tuple((spec.key, score) for spec, score in self.weighted_orders())
        return tuple(sorted(pairs, key=lambda item: (-item[1], item[0].value)))

    def primary_order(self) -> CivicOrder:
        """Return the highest-weighted civic order for this ground."""
        return self.order_scores()[0][0]

    def security_pressure(self) -> float:
        """Combined fortification demand from war habit, realm rivals and local danger."""
        return unit(
            0.45 * self.fortification_habit + 0.35 * self.rival_pressure + 0.20 * self.danger
        )

    def blended_posture(self) -> OrderPosture:
        """Continuous governance posture blended across weighted orders and direct pressure."""
        weighted = tuple((spec.posture, score) for spec, score in self.weighted_orders())
        base = blend_postures(weighted)
        direct = OrderPosture(
            fortification=self.security_pressure(),
            planned_order=unit(0.55 * self.hierarchy + 0.45 * self.wealth),
            standing_segregation=unit(0.60 * self.inequality + 0.40 * self.hierarchy),
            wealth_spread=unit(1.0 - self.inequality),
            use_mixing=unit(0.55 * self.trade_openness + 0.45 * self.council_check),
            citadel_focus=unit(
                0.45 * self.hierarchy + 0.30 * self.realm_capital + 0.25 * self.security_pressure()
            ),
        )
        return base.blend(direct, POSTURE_DIRECT_SHARE)

    def posture_for(self, order: CivicOrder, blend_share: float = 0.35) -> OrderPosture:
        """Blend a chosen order's signature posture with the continuous pressure of this ground."""
        return civic_order_spec(order).posture.blend(self.blended_posture(), blend_share)


TYPICAL_CIVIC_GROUND = CivicGround()


@dataclass(frozen=True, kw_only=True)
class CivicOrderSpec(Entry):
    """One authored civic order with its spatial posture and continuous M1-M4 weights."""

    key: CivicOrder
    """Serialized catalogue key for this civic order."""
    name: str
    """Human-readable civic order title."""
    about: str
    """How this order governs urban ground, walls, plazas and standing."""
    posture: OrderPosture
    """Default spatial posture expressed by cities under this order."""
    polity_forms: tuple[PolityForm, ...] = ()
    """Sovereign M3 polity forms that reinforce this civic order."""
    council_weight: float = 0.0
    """Contribution of collective council governance."""
    hierarchy_weight: float = 0.0
    """Contribution of multi-tier authority and lordship."""
    inequality_weight: float = 0.0
    """Contribution of social stratification and bound labor (negative favors egalitarianism)."""
    fortification_weight: float = 0.0
    """Contribution of cultural fortification habit."""
    trade_weight: float = 0.0
    """Contribution of commercial openness and brokerage."""
    maritime_weight: float = 0.0
    """Contribution of maritime and riverine commercial connectivity."""
    clergy_weight: float = 0.0
    """Contribution of clergy holdings and sacred centrality."""
    wealth_weight: float = 0.0
    """Contribution of settlement and realm prosperity."""
    rival_weight: float = 0.0
    """Contribution of external military rivalry."""
    danger_weight: float = 0.0
    """Contribution of frontier and wildlife danger."""
    capital_weight: float = 0.0
    """Contribution of sovereign capital standing."""

    def weight(self, ground: CivicGround) -> float:
        """Score how strongly M1-M4 city signals draw the city toward this civic order."""
        score = (
            CIVIC_BASE_WEIGHT
            + self.council_weight * ground.council_check
            + self.hierarchy_weight * ground.hierarchy
            + self.inequality_weight * ground.inequality
            + self.fortification_weight * ground.fortification_habit
            + self.trade_weight * ground.trade_openness
            + self.maritime_weight * ground.maritime_share
            + self.clergy_weight * ground.clergy_standing
            + self.wealth_weight * ground.wealth
            + self.rival_weight * ground.rival_pressure
            + self.danger_weight * ground.danger
            + self.capital_weight * ground.realm_capital
        )
        if ground.polity_form is not None and ground.polity_form in self.polity_forms:
            score += POLITY_FORM_BONUS
        return max(CIVIC_BASE_WEIGHT, score)


CIVIC_ORDERS: tuple[CivicOrderSpec, ...] = (
    CivicOrderSpec(
        key=CivicOrder.PRINCELY_SEAT,
        name="Princely seat",
        about=(
            "Dynastic court and noble quarter organized around a commanding palace, "
            "parade avenues and layered defensive rings."
        ),
        posture=OrderPosture(
            fortification=0.84,
            planned_order=0.66,
            standing_segregation=0.82,
            wealth_spread=0.30,
            use_mixing=0.52,
            citadel_focus=0.88,
        ),
        polity_forms=(PolityForm.FEUDAL_KINGDOM, PolityForm.IMPERIAL_BUREAUCRACY),
        hierarchy_weight=1.35,
        fortification_weight=0.72,
        wealth_weight=0.65,
        rival_weight=0.45,
        capital_weight=1.25,
        inequality_weight=0.35,
    ),
    CivicOrderSpec(
        key=CivicOrder.COUNCIL_OF_ELDERS,
        name="Council of elders",
        about=(
            "Lineage assembly of house heads and regional notables balancing customary "
            "precincts with shared defense and market oversight."
        ),
        posture=OrderPosture(
            fortification=0.58,
            planned_order=0.44,
            standing_segregation=0.54,
            wealth_spread=0.58,
            use_mixing=0.70,
            citadel_focus=0.40,
        ),
        polity_forms=(PolityForm.STEPPE_CONFEDERACY, PolityForm.FEUDAL_KINGDOM),
        council_weight=1.10,
        hierarchy_weight=0.65,
        inequality_weight=-0.25,
        trade_weight=0.20,
    ),
    CivicOrderSpec(
        key=CivicOrder.AUTOCRACY,
        name="Autocracy",
        about=(
            "Commanded garrison city governed from a fortified citadel with axial "
            "military arteries, muster yards and strict ward control."
        ),
        posture=OrderPosture(
            fortification=0.92,
            planned_order=0.78,
            standing_segregation=0.85,
            wealth_spread=0.22,
            use_mixing=0.46,
            citadel_focus=0.94,
        ),
        polity_forms=(PolityForm.IMPERIAL_BUREAUCRACY, PolityForm.FRONTIER_MARCH),
        hierarchy_weight=1.30,
        fortification_weight=1.25,
        rival_weight=1.15,
        danger_weight=0.65,
        council_weight=-0.55,
        capital_weight=0.45,
    ),
    CivicOrderSpec(
        key=CivicOrder.SLAVE_HOLDING,
        name="Slave-holding oligarchy",
        about=(
            "Stratified compound city where walled estates, labor barracks and guarded "
            "workyards enforce sharp spatial separation by standing."
        ),
        posture=OrderPosture(
            fortification=0.76,
            planned_order=0.54,
            standing_segregation=0.95,
            wealth_spread=0.12,
            use_mixing=0.38,
            citadel_focus=0.72,
        ),
        polity_forms=(PolityForm.IMPERIAL_BUREAUCRACY, PolityForm.FEUDAL_KINGDOM),
        inequality_weight=2.25,
        hierarchy_weight=0.70,
        wealth_weight=0.40,
        council_weight=-0.45,
    ),
    CivicOrderSpec(
        key=CivicOrder.FREEHOLD,
        name="Freehold",
        about=(
            "Self-governing town of independent householders, guild charters and "
            "permeable commons with modest fortifications and open lanes."
        ),
        posture=OrderPosture(
            fortification=0.46,
            planned_order=0.36,
            standing_segregation=0.28,
            wealth_spread=0.82,
            use_mixing=0.84,
            citadel_focus=0.20,
        ),
        polity_forms=(PolityForm.CITY_STATE, PolityForm.STEPPE_CONFEDERACY),
        council_weight=2.15,
        inequality_weight=-1.05,
        hierarchy_weight=-0.65,
        trade_weight=0.15,
        wealth_weight=-0.45,
    ),
    CivicOrderSpec(
        key=CivicOrder.DEMOCRACY,
        name="Civic assembly",
        about=(
            "Broad citizen assembly organizing public plazas, shared halls and open "
            "mixed-use quarters around civic debate and mutual trade."
        ),
        posture=OrderPosture(
            fortification=0.52,
            planned_order=0.52,
            standing_segregation=0.25,
            wealth_spread=0.85,
            use_mixing=0.86,
            citadel_focus=0.24,
        ),
        polity_forms=(PolityForm.CITY_STATE,),
        council_weight=1.35,
        inequality_weight=-0.85,
        trade_weight=0.70,
        wealth_weight=0.95,
        hierarchy_weight=-0.25,
    ),
    CivicOrderSpec(
        key=CivicOrder.MERCHANT_COUNCIL,
        name="Merchant council",
        about=(
            "Commercial republic of trading houses, shipowners and brokerage guilds "
            "centering urban life on exchanges, quays and caravan gates."
        ),
        posture=OrderPosture(
            fortification=0.64,
            planned_order=0.58,
            standing_segregation=0.62,
            wealth_spread=0.48,
            use_mixing=0.80,
            citadel_focus=0.45,
        ),
        polity_forms=(PolityForm.MERCHANT_LEAGUE, PolityForm.CITY_STATE),
        trade_weight=1.45,
        maritime_weight=1.20,
        wealth_weight=0.80,
        council_weight=0.45,
    ),
    CivicOrderSpec(
        key=CivicOrder.THEOCRACY,
        name="Theocracy",
        about=(
            "Sacred city ruled through clergy estates and pilgrim orders, orienting "
            "processional axes and inner enclosures around hallowed precincts."
        ),
        posture=OrderPosture(
            fortification=0.70,
            planned_order=0.72,
            standing_segregation=0.70,
            wealth_spread=0.45,
            use_mixing=0.56,
            citadel_focus=0.76,
        ),
        polity_forms=(PolityForm.THEOCRATIC_DOMAIN,),
        clergy_weight=2.40,
        hierarchy_weight=0.45,
        wealth_weight=0.25,
    ),
)


def civic_order_spec(order: CivicOrder) -> CivicOrderSpec:
    """Return the authored specification for a civic order."""
    return next(spec for spec in CIVIC_ORDERS if spec.key is order)
