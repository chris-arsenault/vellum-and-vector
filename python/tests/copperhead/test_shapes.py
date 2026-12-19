"""A trait of an outline changes evenly with each doubling of size."""

import pytest

from atlas.generation.copperhead.shapes import BySize


def test_a_trait_is_read_by_doublings_of_size_and_holds_beyond_its_ends() -> None:
    trait = BySize(((1000.0, 0.0), (4000.0, 2.0)))
    assert trait.value_at(2000.0) == pytest.approx(1.0)
    assert trait.value_at(10.0) == 0.0
    assert trait.value_at(1e6) == 2.0
    assert trait.times(3.0).value_at(2000.0) == pytest.approx(3.0)


def test_named_sizes_run_from_fine_to_grand() -> None:
    trait = BySize.across(fine=1.0, broad=3.0, grand=2.0)
    assert trait.value_at(100.0) == 1.0 < trait.value_at(3000.0) < 3.0
    assert trait.value_at(20000.0) == pytest.approx(3.0)
    assert trait.value_at(1e6) == 2.0


def test_a_survey_reads_both_maps_and_may_look_closer() -> None:
    near, far = (4.0, 3.0, 2.0, 1.0), (5.0, 6.0, 7.0)
    plain, closer = BySize.surveyed(near, far), BySize.surveyed(near, far, closest=9.0)
    assert plain.value_at(500.0) == closer.value_at(500.0) == pytest.approx(4.0)
    assert plain.value_at(256000.0) == pytest.approx(7.0)
    assert closer.value_at(125.0) == 9.0 > plain.value_at(125.0)


def test_sizes_out_of_order_are_refused() -> None:
    for points in ((), ((0.0, 1.0),), ((4000.0, 1.0), (1000.0, 2.0))):
        with pytest.raises(ValueError, match="increasing"):
            BySize(points)
