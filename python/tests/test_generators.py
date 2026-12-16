"""Exercise the real switches before a Copperhead production process exists."""

from pathlib import Path
from unittest.mock import Mock

import pytest
from pydantic import ValidationError

from atlas.generation.drafts import Session
from atlas.generation.engines import GENERATORS, V2, choose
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
    assert choose(session.maps, Source()) == V2
    assert choose(session.maps, Job(name="World", generator_version=2)) == V2
    assert [g.version for g in GENERATORS.values()] == [2, 3]
    with pytest.raises(ValidationError):
        Source.model_validate({"generatorVersion": 4})


def test_copperhead_cannot_open_a_native_v2_draft(session: Session) -> None:
    source = Source(generator_version=3)
    with pytest.raises(NotImplementedError, match="Copperhead"):
        session.open(source)
    with pytest.raises(NotImplementedError, match="Copperhead"):
        session.estimate(source)
