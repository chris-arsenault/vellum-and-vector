import json

import pytest
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import RECORD
from atlas.generation.catalogues import catalogues, query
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
