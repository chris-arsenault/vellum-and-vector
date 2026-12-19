"""A small active coast, ridge, current source and cross-shore magical patches."""

from dataclasses import replace
from uuid import UUID

import numpy as np
from atlas.generation.copperhead.catalogues.magic.fields import Aurora, Locus, Pressure
from atlas.generation.copperhead.catalogues.magic.fire import FIRE
from atlas.generation.copperhead.catalogues.magic.greenwood import GREENWOOD
from atlas.generation.copperhead.catalogues.magic.hallowed import HALLOWED
from atlas.generation.copperhead.catalogues.magic.medium import Pattern
from atlas.generation.copperhead.catalogues.magic.salt import SALT
from atlas.generation.copperhead.controls import Controls
from atlas.generation.copperhead.families.resolution import Family, Radii, Subject
from atlas.generation.copperhead.processes import geology as geo
from atlas.generation.copperhead.products.continents import Continents, Landmass
from atlas.generation.copperhead.products.magic import (
    FireLayer,
    Layer,
    Magic,
    Occurrence,
    Source,
    VeilLayer,
)
from atlas.generation.copperhead.scale import Scale
from atlas.generation.copperhead.transport import Arrivals
from shapely import Point, box


def basin(regional=False, *, contact=False):
    planet = Scale(cylindrical=False)
    scale = (
        planet.model_copy(update={"bounds": (2.72e6, 1.8e6, 3.28e6, 2.08e6)})
        if regional
        else planet
    )
    if contact:
        scale = planet.model_copy(update={"bounds": (2.98e6, 1.90e6, 3.02e6, 1.94e6)})
    land = Continents(3, scale, (Landmass(UUID(int=1), box(3e6, 0, 6e6, 3e6)),))
    grid = geo.Grid.cover(scale.bounds, 250 if contact else scale.height / 56)
    x, y = grid.points()
    coast = x - 3e6
    dry = coast > 0
    ridge = np.exp(-(((coast / scale.width - 0.18) / 0.045) ** 2))
    surface = geo.Surface(
        grid, np.where(dry, 220 + 1800 * ridge, np.maximum(-3500, -80 + coast * 0.004))
    )
    shore = geo.Coast(surface, coast, dry.astype(float))
    zero = np.zeros_like(x)
    controls = Controls.standard()
    forms = geo.Landforms(3, scale, controls.landforms, {})
    st = geo.Structure(3, scale, planet, Family(), Family())
    ids = zero.astype(int).ravel()
    samples = geo.Samples(ids, ids, ids, zero.ravel())
    centre = scale.bounds[1] + scale.height * 0.55

    def patch(offset):
        return np.exp(
            -(((coast / scale.width - offset) / 0.12) ** 2)
            - ((y - centre) / (0.18 * scale.height)) ** 2
        )

    def occurrence(model, values, **extra):
        uid = UUID(int=8 + (FIRE, HALLOWED, SALT, GREENWOOD).index(model))
        source = Source(model, 3, (0, 0, 0), ())
        subject = Subject(
            uid,
            Point(3e6, centre),
            Radii(scale.height / 3, scale.height / 3),
            source,
            body=grid.above(values, model.boundary),
        )
        pattern = Pattern({model.quantity: values, **extra}, values)
        return Layer(
            Family(subjects=(subject,)), {uid: Occurrence(subject, grid, pattern)}, None
        )

    heat = occurrence(FIRE, patch(0.1) * 2, hardening=zero)
    cold = patch(-0.04)
    power = patch(-0.12)
    row, col = np.unravel_index(power.argmax(), power.shape)
    site = Locus(UUID(int=73), (x[row, col], y[row, col]), 1.0, grid.step, (0.0,))
    rows = np.array([[power.argmax(), 0.0, 1.0, 0.8, 0.6, 0.0, 0.0]])
    pressure = Pressure(
        (site,),
        Arrivals(grid, wraps=False, rows=rows),
        power,
        0.8 * power,
        0.6 * power,
        power * 0.4,
        zero,
    )
    magic = Magic(
        FireLayer(heat.family, heat.occurrences, None, ()),
        occurrence(GREENWOOD, patch(0.15)),
        occurrence(SALT, patch(0.06), dissolved=power),
        occurrence(HALLOWED, patch(0.0)),
        Aurora(grid, False, cold, cold, cold, zero, zero, ids.reshape(x.shape)),
        pressure,
        VeilLayer(Family(), {}, None, ()),
    )
    if contact:
        from atlas.generation.copperhead.products.landforms import (
            Formation,
            Group,
            Section,
        )
        from atlas.generation.materials.rock import Rock
        from shapely import LineString

        # Three incompatible pairs crossing the coast, using test_veil's front width.
        a = np.exp(-(((coast + 3700) / 5000) ** 2))
        b = np.exp(-(((coast - 3700) / 5000) ** 2))
        heat = occurrence(FIRE, a * (y < centre), hardening=zero)
        magic = replace(
            magic,
            fire=FireLayer(heat.family, heat.occurrences, None, ()),
            greenwood=occurrence(GREENWOOD, a * (y > centre + 5000)),
            salt=occurrence(SALT, b * (y > centre + 5000), dissolved=zero),
            pressure=replace(pressure, intensity=a * (y >= centre)),
            aurora=replace(magic.aurora, retained=b),
        )
        loads = geo.Contacts(
            grid,
            {"energy": magic.fire, "vitality": magic.greenwood, "deposit": magic.salt},
            {
                "retained": b,
                "pressure": geo.veil.coastal(magic.pressure.intensity, coast),
            },
            magic.hallowed,
        )
        tears = geo.tears(3, scale, loads, None)
        magic = replace(magic, veil=tears)
        east = tears.signed(grid, "east")
        index = np.unravel_index(east.argmax(), east.shape)
        pos = Point(x[index], y[index])
        uid = UUID(int=81)
        shape = Formation(
            Group.STRUCTURE,
            "ridge",
            uid,
            Rock.BASALT,
            0,
            6000,
            2000,
            800,
            Section.RIDGE,
            None,
            LineString([(0, -3000), (0, 3000)]),
        )
        forms = replace(
            forms,
            sections=(
                Subject(uid, pos, Radii(6000, 2000), shape, body=pos.buffer(2400)),
            ),
        )
        surface = geo.Surface(
            grid, 150 + 800 * np.exp(-((x - pos.x) ** 2 + (y - pos.y) ** 2) / 800**2)
        )
    return geo.Geology(
        3,
        controls,
        geo.EMPTY,
        land,
        shore,
        st,
        samples,
        surface,
        forms,
        magic,
        surface,
        surface,
        zero,
        zero,
        zero,
        zero,
        zero,
        zero,
        forms,
        surface,
        None,
        surface,
        geo.Summits(np.empty((0, 4)), {}),
    )
