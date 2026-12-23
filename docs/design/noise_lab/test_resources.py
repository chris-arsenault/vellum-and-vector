"""Relationships on supplied ground, independent of world placement."""

from dataclasses import replace

import numpy as np
from atlas.generation.copperhead.catalogues.resources.forms import (
    COAL,
    COPPER,
    HARDWOOD,
    HERBS,
    OIL,
    SHELLS,
    Habitat,
    Window,
)
from scipy import ndimage as ndi

from .features.resource_study import coast, valley


def test_sections_and_exposure_respond_to_ground_height():
    w = Window.at(7, 96)
    g = valley(w)
    sheet = COAL.body.draw(w, g, 0.0)
    buried = replace(g, height=g.height + 400)
    cut = replace(g, height=g.height - 400)
    assert sheet.exposed(g).mean() > 0.02
    assert not sheet.exposed(buried).any()
    assert sheet.remaining(buried).mean() > sheet.remaining(g).mean()
    assert not sheet.remaining(cut).any()


def test_strands_have_different_cross_sections_and_composition():
    w = Window.at(7, 128)
    g = valley(w)
    vein = COPPER.body.draw(w, g, 0.0)
    seam = COAL.body.draw(w, g, 0.0)
    pool = OIL.body.draw(w, g, 0.0)
    assert (vein.profile > 0).mean() < (seam.profile > 0).mean() / 2
    assert (vein.roof - vein.base).max() > 2 * (seam.roof - seam.base).max()
    labels, _ = ndi.label(pool.profile > 0)
    assert np.count_nonzero(np.bincount(labels.ravel())[1:] > 0.01 * labels.size) >= 2
    main, other = COPPER.compose(w, g, vein)
    assert (main > other).any() and (other > main).any()
    assert not (main + other)[vein.remaining(g) == 0].any()


def test_living_resources_respond_to_their_surroundings():
    w = Window.at(7, 96)
    h = coast(w)
    wood = HARDWOOD.draw(w, h, 0.0)
    shell = SHELLS.draw(w, h, 0.0)
    assert wood.density.max() > 0.5 and not wood.density[h.water].any()
    assert shell.density.max() > 0.5 and not shell.density[~h.water].any()
    young = replace(h, age=np.zeros_like(h.age))
    assert wood.yield_field.mean() > 2 * HARDWOOD.draw(w, young, 0.0).yield_field.mean()
    herbs = HERBS.draw(w, h, 0.0)
    assert herbs.density[h.wet > 0.7].mean() > 3 * herbs.density[h.wet < 0.4].mean()


def test_population_has_its_own_geography_on_uniform_ground():
    w = Window.at(7, 96)
    plain = np.ones_like(w.x)
    h = Habitat(plain, plain < 0, 0.4 * plain, plain, plain)
    density = HARDWOOD.draw(w, h, 0.0).density
    assert np.percentile(density, 90) > 0.5
    assert np.percentile(density, 25) < 0.1


def test_mother_lode_changes_geometry_with_the_same_draws():
    w = Window.at(7, 128)
    g = valley(w)
    plain, strong, great = (COPPER.body.draw(w, g, t) for t in (0, 0.5, 1))
    assert (
        great.remaining(g).mean()
        > strong.remaining(g).mean()
        > plain.remaining(g).mean()
    )
    assert great.remaining(g).max() > 1.25 * plain.remaining(g).max()
    assert (great.profile > 0).mean() > 1.3 * (plain.profile > 0).mean()
    copper, silver = COPPER.compose(w, g, great)
    heart = great.core > 0.65
    assert copper[heart].mean() > 3 * silver[heart].mean()
    assert (
        copper[heart].mean()
        > 1.5 * copper[(great.core < 0.1) & (great.profile > 0)].mean()
    )


def test_heartwood_joins_stands_and_requires_maturity():
    w = Window.at(7, 128)
    h = coast(w)
    ordinary = HARDWOOD.draw(w, h, 0.0)
    heart = HARDWOOD.heart(w, h)
    grove = HARDWOOD.draw(w, h, 1.0, heart)
    assert (grove.density > 0.9).mean() > 2 * (ordinary.density > 0.9).mean()
    assert grove.core.mean() > 0.005
    assert not grove.core[h.water].any()
    young = replace(h, age=np.zeros_like(h.age))
    assert not HARDWOOD.draw(w, young, 1.0, heart).core.any()
    # The same heart survives a narrower view even if its neighbours are outside.
    y, x = np.unravel_index(grove.core.argmax(), grove.core.shape)
    child = Window.at(w.seed, 96, (w.x[y, x], w.y[y, x]), 25)
    closer = HARDWOOD.draw(child, coast(child), 1.0, heart)
    assert closer.core.mean() > 5 * grove.core.mean()
