"""Exercise the generator boundary on both wheel configurations."""

from pathlib import Path
from unittest.mock import Mock

import pytest
from pydantic import ValidationError

from atlas.generation.drafts import Session
from atlas.generation.engines import COPPERHEAD, GENERATORS, V2, choose
from atlas.generation.packs import Disk
from atlas.generation.requests import Job, Source
from atlas.gis.database import Maps


@pytest.fixture
def session(tmp_path: Path) -> Session:
    # A fresh world has no database lookup or checkpoint before engine selection.
    maps = Mock(spec_set=Maps)
    assert isinstance(maps, Maps)
    return Session(maps, Disk(tmp_path))


def test_new_world_engine_selection(session: Session) -> None:
    assert choose(session.maps, Source()) == COPPERHEAD
    assert choose(session.maps, Source(generator_version=3)) == COPPERHEAD
    source = Job(name="World", generator_version=2)
    if V2.unavailable_reason:
        with pytest.raises(NotImplementedError, match="V2"):
            choose(session.maps, source)
    else:
        assert choose(session.maps, source) == V2
    assert [g.version for g in GENERATORS.values()] == [2, 3]
    with pytest.raises(ValidationError):
        Source.model_validate({"generatorVersion": 4})


def test_world_estimate_and_stage_limit(session: Session) -> None:
    source = Source(generator_version=3, adaptive=1)
    assert session.estimate(source)["adaptive"] == 1
    draft = session.open(source)
    assert draft.schedule.limit == 0
    assert len(draft.schedule.geology.owners) == 4
    assert draft.progress.empty
    with pytest.raises(ValueError, match="regional"):
        session.estimate(Source.model_validate({"local": {"kind": "city"}}))
