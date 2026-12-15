import atlas_native

from atlas.generation.catalogues import CATALOGUES, WEIGHTS, Odds
from atlas.generation.processes import PROCESSES


def test_catalogue_contracts() -> None:
    catalogues = CATALOGUES.validate_json(atlas_native.catalogue_items(), strict=True)
    owners = {row.id: row for row in catalogues}
    assert len(owners) == len(catalogues)
    assert [item.id for item in owners["process"].items] == [process.owner for process in PROCESSES]
    for catalogue in catalogues:
        for inputs in catalogue.weighed_by:
            request = Odds(catalogue=catalogue.id, inputs=inputs.id, values=inputs.typical)
            weights = WEIGHTS.validate_json(
                atlas_native.catalogue_odds(request.model_dump_json()), strict=True
            )
            assert {row.id for row in weights} == {item.id for item in catalogue.items}
