import json

import pytest
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import RECORD
from atlas.generation.catalogues import catalogues, query
from atlas.generation.copperhead.catalogues import realms, settlements, street, urban
from atlas.generation.copperhead.catalogues.cultures import domains
from atlas.generation.copperhead.catalogues.kinds import CoastKind
from atlas.generation.materials.crust import Crust
from atlas.generation.materials.rock import MagicSystem, Rock
from atlas.generation.tables import CatalogueListing, ItemOdds


def constants(schema: JsonValue) -> set[str]:
    """A named key definition must accept the same values as the referred catalogue."""
    values: set[str] = set()
    if isinstance(schema, dict):
        for key, value in schema.items():
            if key == "const":
                values.add(json.dumps(value))
            elif key == "enum" and isinstance(value, list):
                values.update(json.dumps(item) for item in value)
            elif key not in ("$defs", "description", "title"):
                values.update(constants(value))
    elif isinstance(schema, list):
        for value in schema:
            values.update(constants(value))
    return values


def test_catalogue_contracts() -> None:
    listings = TypeAdapter(list[CatalogueListing]).validate_python(query({"method": "list"}))
    owners = {row.id: row for row in listings}
    assert len(owners) == len(listings)
    for catalogue in listings:
        assert catalogue.items
        assert len({item.id for item in catalogue.items}) == len(catalogue.items)
        for item in catalogue.items:
            assert item.id
            assert item.facts.get("key") is not None
            name = item.facts.get("name")
            assert isinstance(name, str)
            assert name


def test_bedrock_catalogues_keep_public_keys_and_references() -> None:
    rock, crust = catalogues()[:2]
    assert (rock.id, crust.id) == ("rock", "crust")
    assert rock.group == crust.group == "ground"
    assert [item.id for item in rock.items] == list(Rock)
    assert [item.id for item in crust.items] == list(Crust)
    rocks = {item.id: item.facts for item in rock.items}
    assert rocks["sandstone"]["underHeat"] == "quartzite"
    ocean = next(item.facts for item in crust.items if item.id == "OceanBasalt")
    assert ocean["marine"]
    assert "escarpmentScale" not in ocean


def weighed(catalogue: str, inputs: str, values: JsonValue) -> dict[str, float]:
    request: JsonValue = {"catalogue": catalogue, "inputs": inputs, "values": values}
    results = TypeAdapter(list[ItemOdds]).validate_python(
        query({"method": "odds", "request": request})
    )
    return {row.id: row.share for row in results}


def test_copperhead_tables_list_their_own_facts() -> None:
    listings = {c.id: c for c in catalogues()}
    coasts = {item.id: item.facts for item in listings["coast"].items}
    assert list(coasts) == list(CoastKind)
    assert coasts["fjord"]["children"] == {
        "fjord": 0.6,
        "skerry-strandflat": 0.25,
        "headland-and-bay": 0.15,
    }
    assert coasts["breached"]["wonder"] == "breach"
    assert "wonder" not in coasts["fjord"]
    assert "construction" not in coasts["fjord"]
    assert [item.id for item in listings["magic"].items] == list(MagicSystem)
    definitions = RECORD.validate_python(listings["coast"].definition["$defs"])
    wonder = RECORD.validate_python(definitions["WonderCoast"])
    lowland = RECORD.validate_python(RECORD.validate_python(wonder["properties"])["lowland"])
    assert lowland["description"], "A field keeps the meaning given by the kind it extends."


def test_odds_come_from_the_generators_own_rules() -> None:
    coast: dict[str, JsonValue] = {"coldC": -24.0, "margin": "rifted", "reliefM": 1200.0}
    cold = weighed("coast", "Causes", coast)
    warm = weighed("coast", "Causes", {**coast, "coldC": 15.0})
    assert cold["fjord"] > 0.3
    assert warm["fjord"] == 0.0
    torn = weighed("coast", "Causes", {**coast, "wonders": {"steam": 0.9}})
    assert torn["steam-fractured"] > 0.5
    with pytest.raises(ValueError, match="rainfall"):
        weighed("coast", "Causes", {**coast, "rainfall": 2.0})


def positional(schema: JsonValue) -> bool:
    """Whether a schema holds a list of bare numbers, whose order alone gives their meaning."""
    if isinstance(schema, list):
        return any(map(positional, schema))
    if not isinstance(schema, dict):
        return False
    places = schema.get("prefixItems")
    entries = [schema.get("items"), *(places if isinstance(places, list) else [])]
    bare = any(isinstance(e, dict) and e.get("type") in ("number", "integer") for e in entries)
    return bare or any(map(positional, schema.values()))


def test_no_fact_is_a_number_known_only_by_its_place() -> None:
    for catalogue in catalogues():
        assert not positional(catalogue.definition), catalogue.id
        for inputs in catalogue.weighed_by:
            assert not positional(inputs.definition), (catalogue.id, inputs.id)


def test_catalogue_references() -> None:
    keyed = [c for c in catalogues() if c.key is not None]
    keys = {c.key: constants(c.key_schema) for c in keyed if c.key is not None}
    assert len(keys) == len(keyed)
    for catalogue in catalogues():
        definitions = RECORD.validate_python(catalogue.definition.get("$defs", {}))
        for name in keys.keys() & definitions.keys():
            assert constants(definitions[name]) == keys[name], (catalogue.id, name)


def test_every_weighing_includes_excluded_items() -> None:
    weights = TypeAdapter(list[ItemOdds])
    for catalogue in catalogues():
        for inputs in catalogue.weighed_by:
            request = {"catalogue": catalogue.id, "inputs": inputs.id, "values": inputs.typical}
            results = weights.validate_python(query({"method": "odds", "request": request}))
            assert [row.id for row in results] == [item.id for item in catalogue.items]
            assert any(row.weight > 0 for row in results)
            for row in results:
                assert row.share == pytest.approx(row.weight / sum(item.weight for item in results))


@pytest.mark.parametrize("catalogue", ["layer", "rock", "coast"])
def test_unknown_weighing_is_rejected(catalogue: str) -> None:
    with pytest.raises(ValueError, match="not weighed by"):
        query(
            {
                "method": "odds",
                "request": {"catalogue": catalogue, "inputs": "unknown", "values": {}},
            }
        )


def test_civilization_catalogues_and_groups() -> None:
    listings = {c.id: c for c in catalogues()}
    expected_groups = {
        "livelihoods": "peoples",
        "magicTraditions": "peoples",
        "settlementRoles": "towns",
        "settlementTiers": "towns",
        "biomeAdaptations": "towns",
        "wayKinds": "realms",
        "polityForms": "realms",
    }
    for catalogue_id, group in expected_groups.items():
        assert catalogue_id in listings
        assert listings[catalogue_id].group == group

    assert [item.id for item in listings["livelihoods"].items] == [w.key for w in domains.LIVINGS]
    assert [item.id for item in listings["magicTraditions"].items] == [
        str(t.key) for t in domains.MAGIC_TRADITIONS
    ]
    assert [item.id for item in listings["settlementRoles"].items] == list(
        settlements.SettlementRole
    )
    assert [item.id for item in listings["settlementTiers"].items] == list(
        settlements.SettlementTier
    )
    assert len(listings["biomeAdaptations"].items) == len(settlements.BIOME_ADAPTATIONS)
    assert [item.id for item in listings["wayKinds"].items] == list(realms.WayKind)
    assert [item.id for item in listings["polityForms"].items] == list(realms.PolityForm)


def test_civilization_catalogue_odds_respond_to_inputs() -> None:
    listings = {c.id: c for c in catalogues()}

    def typical(catalogue_id: str) -> tuple[str, dict[str, JsonValue]]:
        (entry,) = listings[catalogue_id].weighed_by
        return entry.id, RECORD.validate_python(entry.typical)

    live_inputs, live_base = typical("livelihoods")
    cool = weighed("livelihoods", live_inputs, {**live_base, "warmthC": 10.0})
    tropical = weighed("livelihoods", live_inputs, {**live_base, "warmthC": 27.0, "rainM": 2.0})
    assert tropical["roots"] > cool["roots"]
    ore_rich = weighed(
        "livelihoods",
        live_inputs,
        {**live_base, "metal": 0.95, "stone": 0.9, "elevationBias": 0.9},
    )
    assert ore_rich["mining"] > cool["mining"]

    magic_inputs, magic_base = typical("magicTraditions")
    cold_aurora = weighed(
        "magicTraditions",
        magic_inputs,
        {
            **magic_base,
            "warmthC": -8.0,
            "media": {
                "fire": 0.0,
                "aurora": 0.95,
                "pressure": 0.0,
                "greenwood": 0.0,
                "salt": 0.0,
                "veil": 0.0,
                "hallowed": 0.0,
            },
        },
    )
    assert cold_aurora["aurora"] > cold_aurora["fire"]

    role_inputs, role_base = typical("settlementRoles")
    harbor = weighed("settlementRoles", role_inputs, {**role_base, "harbor": 1.0, "farmland": 0.0})
    assert harbor["harbor"] > harbor["market"]

    way_inputs, way_base = typical("wayKinds")
    ocean = weighed(
        "wayKinds",
        way_inputs,
        {**way_base, "landShare": 0.0, "riverShare": 0.0, "oceanShare": 0.95},
    )
    assert ocean["ocean-lane"] > ocean["coastal-lane"]
    assert ocean["trade-road"] == 0.0

    polity_inputs, polity_base = typical("polityForms")
    league = weighed(
        "polityForms",
        polity_inputs,
        {**polity_base, "commerce": 0.95, "maritimeShare": 0.9, "sanctity": 0.0},
    )
    assert league["merchant-league"] > league["theocratic-domain"]


def test_urban_and_street_catalogues_and_odds() -> None:
    """All 13 M5 urban and M6 street tables register under `towns` and respond to `SiteGround`."""
    listings = {c.id: c for c in catalogues()}
    expected_tables = {
        "civicOrders": list(urban.CivicOrder),
        "districtRoles": list(urban.EconomicRole),
        "socialCharacters": list(urban.SocialCharacter),
        "districtTraits": list(urban.DistrictTrait),
        "urbanWorks": list(urban.UrbanWorkKind),
        "urbanHotspots": list(urban.HotspotKind),
        "cityMorphologies": list(street.CityMorphology),
        "streetTiers": list(street.StreetKind),
        "holdingUses": list(street.HoldingUse),
        "premisesKinds": list(street.PremisesKind),
        "setPieceCompounds": list(street.SetPieceKind),
        "tradeSpecialties": list(street.TradeSpecialty),
        "localServices": list(street.ServiceKind),
    }
    for table_id, expected_keys in expected_tables.items():
        assert table_id in listings
        assert listings[table_id].group == "towns"
        assert [item.id for item in listings[table_id].items] == expected_keys

    def typical(catalogue_id: str) -> tuple[str, dict[str, JsonValue]]:
        (entry,) = listings[catalogue_id].weighed_by
        return entry.id, RECORD.validate_python(entry.typical)

    # M5 urbanWorks: sea harbor vs inland river differentiation
    work_in, work_base = typical("urbanWorks")
    work_site = RECORD.validate_python(work_base["site"])
    inland_river = weighed(
        "urbanWorks",
        work_in,
        {**work_base, "site": {**work_site, "sea": 0.0, "river": 0.85}},
    )
    maritime_coast = weighed(
        "urbanWorks",
        work_in,
        {**work_base, "site": {**work_site, "sea": 0.90, "river": 0.10}},
    )
    assert inland_river["grand-harbor"] == 0.0
    assert maritime_coast["grand-harbor"] > 0.0

    # M5 socialCharacters: hilltop prominence lifts estates, low valley lifts tenements
    soc_in, soc_base = typical("socialCharacters")
    soc_site = RECORD.validate_python(soc_base["site"])
    hilltop_soc = weighed(
        "socialCharacters",
        soc_in,
        {**soc_base, "site": {**soc_site, "prominence": 0.90}},
    )
    valley_soc = weighed(
        "socialCharacters",
        soc_in,
        {**soc_base, "site": {**soc_site, "prominence": -0.85, "downstream": 0.70}},
    )
    assert hilltop_soc[urban.SocialCharacter.ESTATES] > valley_soc[urban.SocialCharacter.ESTATES]
    assert (
        valley_soc[urban.SocialCharacter.TENEMENTS] > hilltop_soc[urban.SocialCharacter.TENEMENTS]
    )

    # M6 tradeSpecialties: earth metal/clay & live magic tracers shift odds
    tr_in, tr_base = typical("tradeSpecialties")
    tr_ground = RECORD.validate_python(tr_base["ground"])
    tr_magic = RECORD.validate_python(tr_ground["magic"])
    ore_fire = weighed(
        "tradeSpecialties",
        tr_in,
        {
            **tr_base,
            "ground": {
                **tr_ground,
                "metal": 0.95,
                "clay": 0.05,
                "magic": {**tr_magic, "fire": 0.85},
            },
        },
    )
    clay_mundane = weighed(
        "tradeSpecialties",
        tr_in,
        {
            **tr_base,
            "ground": {
                **tr_ground,
                "metal": 0.05,
                "clay": 0.95,
                "magic": {**tr_magic, "fire": 0.0},
            },
        },
    )
    assert ore_fire["smith"] > clay_mundane["smith"]
    assert ore_fire["fire-forge"] > 0.0
    assert clay_mundane["fire-forge"] == 0.0
    assert clay_mundane["potter"] > ore_fire["potter"]
