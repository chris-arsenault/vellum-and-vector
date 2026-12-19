import json

import pytest
from pydantic import JsonValue, TypeAdapter

from atlas.contracts import RECORD
from atlas.generation.catalogues import CatalogueListing, ItemOdds, catalogues, query
from atlas.generation.materials.crust import Crust
from atlas.generation.materials.rock import Rock
from atlas.generation.processes import PROCESSES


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
    assert [item.id for item in owners["process"].items] == [process.owner for process in PROCESSES]
    for catalogue in listings:
        assert catalogue.items
        assert len({item.id for item in catalogue.items}) == len(catalogue.items)
        for item in catalogue.items:
            assert item.id
            assert item.facts.get("key") is not None
            name = item.facts.get("name")
            assert isinstance(name, str)
            assert name
    kinds = {item.id for item in owners["feature-kind"].items}
    for site in owners["local-magic-site"].items:
        assert f"magic:{site.id}" in kinds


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


def test_catalogue_references() -> None:
    keys = {c.key: constants(c.key_schema) for c in catalogues()}
    assert len(keys) == len(catalogues())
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


@pytest.mark.parametrize("catalogue", ["process", "rock", "crust"])
def test_unknown_weighing_is_rejected(catalogue: str) -> None:
    with pytest.raises(ValueError, match="not weighed by"):
        query(
            {
                "method": "odds",
                "request": {"catalogue": catalogue, "inputs": "unknown", "values": {}},
            }
        )
