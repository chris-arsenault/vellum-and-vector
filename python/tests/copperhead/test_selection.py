"""Resolve requests against the real registry without a private draft or a database."""

from unittest.mock import Mock

import pytest

from atlas.generation import copperhead
from atlas.generation.engines import COPPERHEAD, GENERATORS, choose
from atlas.generation.requests import Source
from atlas.gis.database import Maps


def test_copperhead_selection_requires_its_own_generator() -> None:
    maps = Mock(spec_set=Maps)
    assert isinstance(maps, Maps)
    assert GENERATORS[copperhead.VERSION] == COPPERHEAD
    with pytest.raises(NotImplementedError, match=copperhead.NAME):
        choose(maps, Source(generator_version=copperhead.VERSION))
