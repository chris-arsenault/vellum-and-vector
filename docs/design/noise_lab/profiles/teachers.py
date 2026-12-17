"""Independent reference forms built from fractures, flows and erosion at successive scales."""

from math import atan2, pi, radians, sqrt, tan

from .reference import (
    SPANS,
    Builder,
    Run,
    along,
    at,
    disc,
    ellipse,
    flow,
    parallelogram,
    tapering_run,
)


def steam(b: Builder, span):
    turn = b.between(0.0, pi)
    families = [turn, turn + 1.1, turn + 2.2]
    for scale in span.octaves():
        cuts = []
        bays = b.count(scale / 0.2)
        for s in b.shore_points(bays):
            (i, j) = (b.unit() * 3.0, b.unit() * 2.0)
            (fa, fb) = (int(i) % 3, (int(i) + 1 + int(j)) % 3)
            (u, v) = (along(families[fa]), along(families[fb]))
            centre = at(s.p, s.sea, -0.25 * scale)
            (a, w) = (scale * b.between(0.6, 1.4), scale * b.between(0.6, 1.4))
            cuts.append(parallelogram(centre, u, a, v, w))
        channels = b.count(scale / 0.2)
        for s in b.shore_points(channels):
            f = families[int(b.unit() * 3.0) % 3]
            u = along(f)
            if u[0] * s.sea[0] + u[1] * s.sea[1] > 0.0:
                u = [-u[0], -u[1]]
            length = scale * b.between(1.0, 2.5)
            centre = at(s.p, u, length / 2.0 - 0.2 * scale)
            cuts.append(
                parallelogram(
                    centre,
                    u,
                    length,
                    along(f + (pi / 2)),
                    0.08 * scale,
                )
            )
        pits = b.count(scale / 0.05)
        for s in b.shore_points(pits):
            r = 0.15 * scale * b.between(0.7, 1.3)
            cuts.append(ellipse(at(s.p, s.sea, -0.3 * r), 2.0 * r, 2.0 * r, 0.0))
        b.overlay(cuts, add=False)


def breach(b: Builder, span):
    for scale in span.octaves():
        (cuts, rims) = ([], [])
        # Broad bowls stand close together. Fewer fine bowls keep the basins distinct.
        bowls = b.count(scale / (0.3 * sqrt(scale / span.broadest)))
        for s in b.shore_points(bowls):
            r = scale / 2.0 * b.between(0.7, 1.3)
            depth = r * b.between(0.55, 0.85)
            centre = at(s.p, s.sea, -depth)
            cuts.append(ellipse(centre, 2.0 * r, 2.0 * r, 0.0))
            if b.unit() < 0.6:
                # A second bowl behind the first, joined to it through a narrow gap.
                r2 = r * b.between(0.6, 1.0)
                away = s.bearing + pi + b.between(-1.0, 1.0)
                behind = at(centre, along(away), r + r2 - 0.12 * r2)
                cuts.append(ellipse(behind, 2.0 * r2, 2.0 * r2, 0.0))
            # The seaward rim, broken by the throat on the bowl's axis.
            axis = s.bearing
            for k in range(8):
                off = (float(k) - 3.5) / 3.5 * 1.2
                if abs(off) < 0.2 or b.unit() > 0.5 or r < 4.0 * span.finest:
                    continue
                theta = axis + off
                p = at(centre, along(theta), 1.08 * r)
                rims.append(ellipse(p, 0.25 * r, 0.06 * r, theta + (pi / 2)))
        b.overlay(cuts, add=False)
        b.overlay(rims, add=True)


def crystal(b: Builder, span):
    turn = b.between(0.0, pi)
    families = [turn, turn + radians(75)]
    for scale in span.octaves():
        (adds, cuts) = ([], [])
        prisms = b.count(scale / 0.12)
        for s in b.shore_points(prisms):
            # Out along the cleavage direction nearer the sea's.
            best = (-float("inf"), [0.0, 0.0], [0.0, 0.0])
            for i, f in enumerate(families):
                for sign in [1.0, -1.0]:
                    u = along(f)
                    u = [u[0] * sign, u[1] * sign]
                    dot = u[0] * s.sea[0] + u[1] * s.sea[1]
                    if dot > best[0]:
                        best = (dot, u, along(families[1 - i]))
            (_, u, v) = best
            length = 2.5 * scale * b.between(0.6, 1.4)
            centre = at(s.p, u, length / 2.0 - 0.3 * scale)
            adds.append(parallelogram(centre, u, length, v, 0.5 * scale))
        steps = b.count(scale / 0.12)
        for s in b.shore_points(steps):
            centre = at(s.p, s.sea, -0.2 * scale)
            (u, v) = (along(families[0]), along(families[1]))
            cuts.append(parallelogram(centre, u, scale, v, 0.8 * scale))
        needles = b.count(scale / 0.08)
        for s in b.shore_points(needles):
            centre = at(s.p, s.sea, scale * b.between(0.6, 1.5))
            f = int(b.unit() * 2.0) % 2
            adds.append(
                parallelogram(
                    centre,
                    along(families[f]),
                    1.2 * scale,
                    along(families[1 - f]),
                    0.12 * scale,
                )
            )
        b.overlay(adds, add=True)
        b.overlay(cuts, add=False)


def canyon(b: Builder, span):
    for scale in span.octaves():
        cuts = []
        # A canyon about five times as long as it is wide, one to every three widths of
        # scarp, so the spurs between them stand.
        for s in b.spaced(3.0 * scale):
            inland = s.bearing + pi + b.between(-0.3, 0.3)
            run = Run(
                steps=3,
                step=0.5 * scale * b.between(0.8, 1.2),
                width=0.3 * scale,
                taper=0.4,
                turn=0.35,
            )
            cuts.extend(tapering_run(b, at(s.p, s.sea, 0.1 * scale), inland, run))
        b.overlay(cuts, add=False)
        # Where canyons meet they cut off pieces of the plateau the small ones wear away.
        b.drop_smaller(4.0 * scale * scale)


def mesa(b: Builder, span):
    for scale in span.octaves():
        (cuts, remnants) = ([], [])
        for s in b.spaced(scale / 0.35):
            r = scale / 2.0 * b.between(0.7, 1.3)
            centre = at(s.p, s.sea, -0.4 * r)
            cuts.append(ellipse(centre, 2.0 * r, 1.6 * r, s.bearing))
            if b.unit() < 0.45 and r > 4.0 * span.finest:
                # A remnant of the ground the amphitheatre took, standing in its mouth.
                size = r * b.between(0.25, 0.45)
                p = at(centre, s.sea, r * b.between(0.7, 1.4))
                remnants.append(ellipse(p, 1.3 * size, size, b.between(0.0, pi)))
        b.overlay(cuts, add=False)
        b.overlay(remnants, add=True)


def lobate(b: Builder, span):
    for scale in span.octaves():
        lobes = []
        for s in b.spaced(scale / 0.3):
            theta = s.bearing + b.between(-0.4, 0.4)
            p = s.p
            steps = 4
            for i in range(steps):
                # Each lobe swells towards its tip, where the flow piled up as it stopped.
                r = 0.22 * scale * (0.7 + 0.6 * float(i) / float(steps))
                lobes.append(ellipse(p, 2.0 * r, 2.0 * r, 0.0))
                p = at(p, along(theta), 0.22 * scale)
                theta += b.between(-0.3, 0.3)
        b.overlay(lobes, add=True)


def sag(b: Builder, span):
    for scale in span.octaves():
        valleys = []
        for s in b.spaced(scale / 0.12):
            out = s.bearing + b.between(-0.3, 0.3)
            run = Run(
                steps=2,
                step=0.45 * scale,
                width=0.3 * scale,
                taper=0.4,
                turn=0.4,
            )
            valleys.extend(tapering_run(b, at(s.p, s.sea, -0.1 * scale), out, run))
        b.overlay(valleys, add=True)


def horseshoe_brink(b: Builder, span):
    for scale in span.octaves():
        cuts = []
        # The deepest flow is where the lip has retreated most: the plunge pool undercuts
        # the soft beds there, and the cap above it falls in an amphitheatre.
        keep = b.count(scale / 0.12)
        for s in sorted(
            b.shore_points(4 * keep), key=lambda point: point.p[1], reverse=True
        )[:keep]:
            r = scale / 2.0 * b.between(0.8, 1.2)
            centre = at(s.p, s.sea, -0.35 * r)
            cuts.append(ellipse(centre, 1.6 * r, 2.0 * r, s.bearing))
        # Blocks broken from a cap jointed in two square sets.
        if scale <= 8.0 * span.finest:
            for s in b.spaced(scale / 0.2):
                centre = at(s.p, s.sea, -0.15 * scale)
                (a, w) = (
                    scale * b.between(0.5, 1.0),
                    0.6 * scale * b.between(0.5, 1.0),
                )
                cuts.append(parallelogram(centre, along(0.0), a, along(pi / 2), w))
        b.overlay(cuts, add=False)
        b.drop_smaller(scale * scale)
    b.drop_smaller(0.01 * span.width**2)


def horseshoe_gorge(b: Builder, span):
    for scale in span.octaves():
        cuts = []
        # A rare broad alcove where the falls once paused or a buried valley crossed.
        if scale >= 16.0 * span.finest:
            for s in b.spaced(scale / 0.04):
                r = scale / 2.0 * b.between(0.7, 1.2)
                cuts.append(
                    ellipse(
                        at(s.p, s.sea, -0.3 * r),
                        1.4 * r,
                        2.0 * r,
                        s.bearing,
                    )
                )
        else:
            for s in b.spaced(scale / 0.15):
                centre = at(s.p, s.sea, -0.1 * scale)
                (a, w) = (
                    scale * b.between(0.5, 1.0),
                    0.5 * scale * b.between(0.5, 1.0),
                )
                cuts.append(parallelogram(centre, along(0.0), a, along(pi / 2), w))
        b.overlay(cuts, add=False)
        b.drop_smaller(scale * scale)
    b.drop_smaller(0.01 * span.width**2)


def curtain_brink(b: Builder, span):
    # The lip runs along one joint set a second runs sixty degrees off it.
    sets = [0.0, 1.05]
    for scale in span.octaves():
        cuts = []
        # Chutes like the Devil's Cataract, as wide as a few columns of the flow to a
        # tenth of the lip.
        if scale >= 4.0 * span.finest and scale <= span.broadest / 8.0:
            for s in b.spaced(scale / 0.04):
                u = along(sets[1])
                if u[0] * s.sea[0] + u[1] * s.sea[1] > 0.0:
                    u = [-u[0], -u[1]]
                length = scale * b.between(1.0, 2.0)
                centre = at(s.p, u, length / 2.0 - 0.1 * scale)
                cuts.append(
                    parallelogram(
                        centre,
                        u,
                        length,
                        along(sets[1] + (pi / 2)),
                        0.3 * scale,
                    )
                )
        # The lip stays straight at its broad lengths and steps back between the sets below.
        steps = b.count(scale / 0.15) if scale <= span.broadest / 4.0 else 0
        for s in b.shore_points(steps):
            centre = at(s.p, s.sea, -0.2 * scale)
            (a, w) = (scale * b.between(0.6, 1.2), 0.5 * scale * b.between(0.6, 1.2))
            cuts.append(parallelogram(centre, along(sets[0]), a, along(sets[1]), w))
        b.overlay(cuts, add=False)
        b.drop_smaller(scale * scale)
    b.drop_smaller(0.01 * span.width**2)


def curtain_gorge(b: Builder, span):
    # The two joint sets stand 0.6 radians either side of the wall.
    joint = 0.6
    for scale in span.octaves():
        (cuts, teeth) = ([], [])
        # The walls zigzag at the lengths of the gorge's own width and below.
        notches = b.count(scale / 0.8) if scale <= span.broadest / 4.0 else 0
        for s in b.shore_points(notches):
            wall = [-s.sea[1], s.sea[0]]
            half = scale / 2.0 * b.between(0.7, 1.3)
            deep = half * tan(joint)
            (a, c) = (at(s.p, wall, -half), at(s.p, wall, half))

            def sea(p, by, direction=s.sea):
                return at(p, direction, by)

            cuts.append([sea(a, 0.1 * scale), sea(s.p, -deep), sea(c, 0.1 * scale)])
            if b.unit() < 0.5:
                (a, c) = (at(s.p, wall, -half * 0.8), at(s.p, wall, half * 0.8))
                teeth.append(
                    [
                        sea(c, -0.1 * scale),
                        sea(s.p, 0.8 * deep),
                        sea(a, -0.1 * scale),
                    ]
                )
        if scale >= 4.0 * span.finest:
            for s in b.spaced(scale / 0.05):
                side = joint if b.unit() < 0.5 else pi - joint
                u = along(s.bearing + pi - (pi / 2) + side)
                length = 2.0 * scale * b.between(0.6, 1.2)
                centre = at(s.p, u, length / 2.0 - 0.1 * scale)
                cuts.append(
                    parallelogram(
                        centre,
                        u,
                        length,
                        along(s.bearing + side),
                        0.15 * scale,
                    )
                )
        b.overlay(cuts, add=False)
        b.overlay(teeth, add=True)
        b.drop_smaller(scale * scale)
    b.drop_smaller(0.01 * span.width**2)


def cataract_brink(b: Builder, span):
    for scale in span.octaves():
        (ribs, chutes) = ([], [])
        for s in b.spaced(scale / 0.25):
            length = scale * b.between(0.6, 1.2)
            theta = s.bearing + b.between(-0.6, 0.6)
            centre = at(s.p, along(theta), 0.3 * length)
            ribs.append(ellipse(centre, length, 0.5 * scale, theta))
        for s in b.spaced(scale / 0.25):
            inland = s.bearing + pi + b.between(-0.4, 0.4)
            run = Run(
                steps=2,
                step=0.5 * scale,
                width=0.35 * scale,
                taper=0.5,
                turn=0.4,
            )
            chutes.extend(tapering_run(b, at(s.p, s.sea, 0.1 * scale), inland, run))
        b.overlay(ribs, add=True)
        b.overlay(chutes, add=False)
        b.drop_smaller(scale * scale)
    b.drop_smaller(0.01 * span.width**2)


def cataract_gorge(b: Builder, span):
    for scale in span.octaves():
        (bays, spurs, islets) = ([], [], [])
        for s in b.spaced(scale / 0.2):
            r = scale / 2.0 * b.between(0.6, 1.2)
            theta = s.bearing + b.between(-0.5, 0.5)
            bays.append(ellipse(at(s.p, s.sea, -0.3 * r), 2.0 * r, 1.4 * r, theta))
        for s in b.spaced(scale / 0.2):
            r = scale / 2.0 * b.between(0.6, 1.2)
            theta = s.bearing + b.between(-0.5, 0.5)
            spurs.append(ellipse(at(s.p, s.sea, 0.3 * r), 2.0 * r, 1.4 * r, theta))
        # Islets of the hard rock the river has worked round, standing in the gorge.
        if scale <= span.broadest / 4.0 and scale >= 2.0 * span.finest:
            for s in b.spaced(scale / 0.08):
                centre = at(s.p, s.sea, scale * b.between(0.8, 2.0))
                wall = atan2(s.sea[0], -s.sea[1])
                islets.append(
                    ellipse(
                        centre,
                        0.5 * scale,
                        0.3 * scale,
                        wall + b.between(-0.4, 0.4),
                    )
                )
        b.overlay(bays, add=False)
        b.overlay(spurs, add=True)
        b.overlay(islets, add=True)
        b.drop_smaller(0.05 * scale * scale)


def rapids_brink(b: Builder, span):
    for scale in span.octaves():
        (ribs, chutes) = ([], [])
        # A ledge across the river is nearly straight at its broad lengths ribs and
        # chutes crowd it at the short ones.
        density = 0.35 * min(8 * span.finest / scale, 1)
        for s in b.spaced(scale / density):
            theta = s.bearing + b.between(-0.3, 0.3)
            ribs.append(
                ellipse(at(s.p, s.sea, 0.25 * scale), 1.2 * scale, 0.35 * scale, theta)
            )
        for s in b.spaced(scale / density):
            inland = s.bearing + pi + b.between(-0.3, 0.3)
            run = Run(
                steps=2,
                step=0.6 * scale,
                width=0.3 * scale,
                taper=0.4,
                turn=0.3,
            )
            chutes.extend(tapering_run(b, at(s.p, s.sea, 0.1 * scale), inland, run))
        b.overlay(ribs, add=True)
        b.overlay(chutes, add=False)
        b.drop_smaller(scale * scale)
    b.drop_smaller(0.01 * span.width**2)


def shield(b: Builder, span):
    for scale in span.octaves():
        flows = []
        for s in b.spaced(2.5 * scale):
            theta = s.bearing + b.between(-0.3, 0.3)
            w = 0.25 * scale * b.between(0.7, 1.3)
            steps = 3 + int(b.unit() * 5.0)
            digits = 1 + int(b.unit() * 3.0)
            flows.extend(flow(b, at(s.p, s.sea, -0.2 * w), theta, w, (steps, digits)))
        b.overlay(flows, add=True)


def gullied(b: Builder, span):
    broad = span.broadest
    for s in b.shore_points(1):
        r = 0.6 * broad
        axis = s.bearing
        b.overlay(
            [ellipse(at(s.p, s.sea, -0.5 * r), 2.0 * r, 1.6 * r, axis)],
            add=False,
        )
        hummocks = []
        for _ in range(12):
            theta = axis + b.between(-0.6, 0.6)
            p = at(s.p, along(theta), broad * b.between(0.4, 1.6))
            size = broad * b.between(0.03, 0.08)
            hummocks.append(ellipse(p, 1.4 * size, size, b.between(0.0, pi)))
        b.overlay(hummocks, add=True)
    for scale in span.octaves():
        (cuts, fans) = ([], [])
        for s in b.spaced(5.0 * scale):
            axis = s.bearing
            run = Run(
                steps=2,
                step=0.45 * scale * b.between(0.8, 1.2),
                width=0.2 * scale,
                taper=0.25,
                turn=0.08,
            )
            cuts.extend(tapering_run(b, at(s.p, s.sea, 0.1 * scale), axis + pi, run))
            if b.unit() < 0.4:
                fans.append(
                    ellipse(
                        at(s.p, s.sea, 0.2 * scale),
                        0.6 * scale,
                        0.35 * scale,
                        axis + (pi / 2),
                    )
                )
        b.overlay(cuts, add=False)
        b.overlay(fans, add=True)


def collapse(b: Builder, span):
    for scale in span.octaves():
        (bites, blocks) = ([], [])
        scallops = b.count(scale / (0.8 * sqrt(scale / span.broadest)))
        for s in b.shore_points(scallops):
            r = scale / 2.0 * b.between(0.7, 1.3)
            bites.append(disc(at(s.p, s.sea, 0.35 * r), r))
            if b.unit() < 0.35 and r > 4.0 * span.finest:
                axis = s.bearing
                blocks.append(
                    ellipse(
                        at(s.p, s.sea, -0.3 * r),
                        0.6 * r,
                        0.15 * r,
                        axis + (pi / 2),
                    )
                )
        b.overlay(bites, add=False)
        b.overlay(blocks, add=True)


def fissure(b: Builder, span):
    for scale in span.octaves():
        adds = []
        for s in b.spaced(scale):
            adds.append(
                disc(at(s.p, s.sea, 0.1 * scale), 0.3 * scale * b.between(0.7, 1.3))
            )
        for s in b.spaced(4.0 * scale):
            theta = s.bearing + b.between(-0.3, 0.3)
            adds.extend(flow(b, s.p, theta, 0.3 * scale, (2, 1)))
        for s in b.spaced(3.0 * scale):
            p = at(s.p, s.sea, scale * b.between(0.5, 1.0))
            p = at(p, [1.0, 0.0], scale * b.between(-0.3, 0.3))
            adds.append(ellipse(p, 1.2 * scale, 0.2 * scale, b.between(-0.1, 0.1)))
        b.overlay(adds, add=True)


def scoria(b: Builder, span):
    for scale in span.octaves():
        flows = []
        for s in b.spaced(10.0 * scale):
            theta = s.bearing + b.between(-0.3, 0.3)
            w = 0.25 * scale * b.between(0.8, 1.2)
            steps = 6 + int(b.unit() * 5.0)
            flows.extend(flow(b, at(s.p, s.sea, -0.2 * w), theta, w, (steps, 2)))
        b.overlay(flows, add=True)


def alpine(b: Builder, span):
    for scale in span.octaves():
        (cuts, spurs, bastions) = ([], [], [])
        if scale >= 4.0 * span.finest:
            for s in b.spaced(2.8 * scale):
                inland = s.bearing + pi + b.between(-0.22, 0.22)
                run = Run(
                    steps=3,
                    step=0.52 * scale * b.between(0.85, 1.15),
                    width=0.36 * scale,
                    taper=0.72,
                    turn=0.16,
                )
                cuts.extend(tapering_run(b, at(s.p, s.sea, 0.08 * scale), inland, run))
                if b.unit() < 0.35:
                    out = at(s.p, s.sea, scale * b.between(0.45, 0.95))
                    bastions.append(
                        ellipse(
                            out,
                            0.42 * scale,
                            0.26 * scale,
                            s.bearing + b.between(-0.3, 0.3),
                        )
                    )
        for s in b.spaced(1.6 * scale):
            r = 0.38 * scale * b.between(0.75, 1.25)
            cuts.append(
                ellipse(
                    at(s.p, s.sea, -0.35 * r),
                    1.7 * r,
                    1.9 * r,
                    s.bearing,
                )
            )
        for s in b.spaced(3.4 * scale):
            out = s.bearing + b.between(-0.25, 0.25)
            run = Run(
                steps=2,
                step=0.38 * scale,
                width=0.28 * scale,
                taper=0.28,
                turn=0.15,
            )
            spurs.extend(tapering_run(b, at(s.p, s.sea, -0.06 * scale), out, run))
        b.overlay(cuts, add=False)
        b.overlay(spurs, add=True)
        b.drop_smaller(2.5 * scale * scale)
        b.overlay(bastions, add=True)


def cordillera(b: Builder, span):
    for scale in span.octaves():
        (cuts, spurs, foothills) = ([], [], [])
        for s in b.spaced(2.6 * scale):
            inland = s.bearing + pi + b.between(-0.35, 0.35)
            run = Run(
                steps=3,
                step=0.55 * scale * b.between(0.8, 1.2),
                width=0.28 * scale,
                taper=0.32,
                turn=0.32,
            )
            cuts.extend(tapering_run(b, at(s.p, s.sea, 0.08 * scale), inland, run))
        for s in b.spaced(3.2 * scale):
            out = s.bearing + b.between(-0.3, 0.3)
            run = Run(
                steps=2,
                step=0.42 * scale * b.between(0.85, 1.15),
                width=0.32 * scale,
                taper=0.38,
                turn=0.24,
            )
            spurs.extend(tapering_run(b, at(s.p, s.sea, -0.08 * scale), out, run))
            if b.unit() < 0.22 and scale >= 4.0 * span.finest:
                p = at(s.p, s.sea, scale * b.between(0.75, 1.35))
                foothills.append(
                    ellipse(p, 0.55 * scale, 0.28 * scale, out + b.between(-0.35, 0.35))
                )
        b.overlay(cuts, add=False)
        b.overlay(spurs, add=True)
        b.drop_smaller(3.0 * scale * scale)
        b.overlay(foothills, add=True)


def fault_block(b: Builder, span):
    for scale in span.octaves():
        (steps, notches, slivers) = ([], [], [])
        if scale >= 4.0 * span.finest:
            for s in b.spaced(3.5 * scale):
                strike = [-s.sea[1], s.sea[0]]
                steps.append(
                    parallelogram(
                        at(s.p, s.sea, 0.14 * scale),
                        strike,
                        1.25 * scale * b.between(0.75, 1.25),
                        s.sea,
                        0.28 * scale,
                    )
                )
                if b.unit() < 0.28:
                    strike_angle = atan2(strike[1], strike[0])
                    slivers.append(
                        ellipse(
                            at(s.p, s.sea, 0.65 * scale),
                            0.75 * scale,
                            0.24 * scale,
                            strike_angle + b.between(-0.12, 0.12),
                        )
                    )
        for s in b.spaced(2.2 * scale):
            inland = s.bearing + pi + b.between(-0.12, 0.12)
            run = Run(
                steps=2,
                step=0.34 * scale * b.between(0.8, 1.15),
                width=0.20 * scale,
                taper=0.26,
                turn=0.08,
            )
            notches.extend(tapering_run(b, at(s.p, s.sea, 0.06 * scale), inland, run))
        b.overlay(steps, add=True)
        b.overlay(notches, add=False)
        b.drop_smaller(2.0 * scale * scale)
        b.overlay(slivers, add=True)


def fold_belt(b: Builder, span):
    for scale in span.octaves():
        (noses, coves, hogbacks) = ([], [], [])
        for s in b.spaced(1.8 * scale):
            strike = atan2(s.sea[0], -s.sea[1])
            plunge = strike + b.between(-0.22, 0.22)
            noses.append(
                ellipse(
                    at(s.p, s.sea, 0.16 * scale),
                    1.55 * scale * b.between(0.8, 1.25),
                    0.34 * scale,
                    plunge,
                )
            )
            if b.unit() < 0.35 and scale >= 2.0 * span.finest:
                off = at(s.p, s.sea, scale * b.between(0.48, 0.95))
                hogbacks.append(
                    ellipse(
                        off,
                        1.15 * scale * b.between(0.75, 1.2),
                        0.24 * scale,
                        strike + b.between(-0.1, 0.1),
                    )
                )
        for s in b.spaced(2.4 * scale):
            strike = atan2(s.sea[0], -s.sea[1])
            coves.append(
                ellipse(
                    at(s.p, s.sea, -0.14 * scale),
                    1.35 * scale * b.between(0.8, 1.2),
                    0.30 * scale,
                    strike + b.between(-0.2, 0.2),
                )
            )
        b.overlay(noses, add=True)
        b.overlay(coves, add=False)
        b.drop_smaller(1.5 * scale * scale)
        b.overlay(hogbacks, add=True)


def massif(b: Builder, span):
    for scale in span.octaves():
        (swells, bights, tors) = ([], [], [])
        for s in b.spaced(4.5 * scale):
            r = 0.42 * scale * b.between(0.8, 1.2)
            swells.append(
                ellipse(
                    at(s.p, s.sea, 0.22 * r),
                    2.1 * r,
                    1.5 * r,
                    s.bearing,
                )
            )
        for s in b.spaced(4.5 * scale):
            r = 0.38 * scale * b.between(0.8, 1.2)
            bights.append(
                ellipse(
                    at(s.p, s.sea, -0.22 * r),
                    2.0 * r,
                    1.4 * r,
                    s.bearing,
                )
            )
            if b.unit() < 0.28 and scale >= 2.0 * span.finest:
                p = at(s.p, s.sea, scale * b.between(0.55, 1.25))
                sz = 0.22 * scale * b.between(0.75, 1.25)
                tors.append(ellipse(p, 1.35 * sz, sz, b.between(0.0, pi)))
        b.overlay(swells, add=True)
        b.overlay(bights, add=False)
        b.drop_smaller(2.5 * scale * scale)
        b.overlay(tors, add=True)


def spreading_ridge(b: Builder, span):
    for scale in span.octaves():
        (blocks, transforms, hills) = ([], [], [])
        for s in b.spaced(3.0 * scale):
            strike = [-s.sea[1], s.sea[0]]
            blocks.append(
                parallelogram(
                    at(s.p, s.sea, 0.16 * scale),
                    strike,
                    1.2 * scale * b.between(0.8, 1.25),
                    s.sea,
                    0.38 * scale,
                )
            )
            if b.unit() < 0.32 and scale >= 4.0 * span.finest:
                angle = atan2(strike[1], strike[0])
                hills.append(
                    ellipse(
                        at(s.p, s.sea, 0.72 * scale),
                        0.95 * scale,
                        0.24 * scale,
                        angle + b.between(-0.08, 0.08),
                    )
                )
        for s in b.spaced(3.4 * scale):
            strike = [-s.sea[1], s.sea[0]]
            transforms.append(
                parallelogram(
                    at(s.p, s.sea, -0.18 * scale),
                    s.sea,
                    0.68 * scale * b.between(0.8, 1.2),
                    strike,
                    0.34 * scale,
                )
            )
        b.overlay(blocks, add=True)
        b.overlay(transforms, add=False)
        b.drop_smaller(2.0 * scale * scale)
        b.overlay(hills, add=True)


def trench(b: Builder, span):
    for scale in span.octaves():
        (scars, bulges, slivers) = ([], [], [])
        for s in b.spaced(6.5 * scale):
            r = 0.36 * scale * b.between(0.8, 1.2)
            scars.append(disc(at(s.p, s.sea, 0.25 * r), r))
        for s in b.spaced(8.0 * scale):
            strike = atan2(s.sea[0], -s.sea[1])
            bulges.append(
                ellipse(at(s.p, s.sea, 0.08 * scale), 1.4 * scale, 0.24 * scale, strike)
            )
            if b.unit() < 0.18 and scale >= 4.0 * span.finest:
                slivers.append(
                    ellipse(
                        at(s.p, s.sea, 0.52 * scale),
                        0.85 * scale,
                        0.20 * scale,
                        strike + b.between(-0.08, 0.08),
                    )
                )
        b.overlay(bulges, add=True)
        b.overlay(scars, add=False)
        b.drop_smaller(2.0 * scale * scale)
        b.overlay(slivers, add=True)


def fresh_crater(b: Builder, span):
    for scale in span.octaves():
        (lobes, secondaries) = ([], [])
        for s in b.spaced(2.8 * scale):
            theta = s.bearing + b.between(-0.25, 0.25)
            w = 0.24 * scale * b.between(0.8, 1.2)
            steps = 2 + int(b.unit() * 4.0)
            lobes.extend(flow(b, at(s.p, s.sea, -0.15 * w), theta, w, (steps, 2)))
            if b.unit() < 0.28 and scale <= span.broadest / 2.0:
                p = at(s.p, along(theta), scale * b.between(0.65, 1.45))
                r = 0.14 * scale * b.between(0.7, 1.3)
                secondaries.append(disc(p, r))
        b.overlay(lobes, add=True)
        b.overlay(secondaries, add=True)


def complex_crater(b: Builder, span):
    for scale in span.octaves():
        (scallops, blocks) = ([], [])
        for s in b.spaced(2.2 * scale):
            r = 0.42 * scale * b.between(0.75, 1.25)
            scallops.append(disc(at(s.p, s.sea, 0.30 * r), r))
            if b.unit() < 0.32 and scale >= 4.0 * span.finest:
                strike = atan2(s.sea[0], -s.sea[1])
                blocks.append(
                    ellipse(
                        at(s.p, s.sea, 0.48 * scale),
                        0.68 * scale,
                        0.24 * scale,
                        strike + b.between(-0.12, 0.12),
                    )
                )
        for s in b.spaced(4.5 * scale):
            inland = s.bearing + pi + b.between(-0.15, 0.15)
            run = Run(
                steps=2,
                step=0.32 * scale,
                width=0.18 * scale,
                taper=0.35,
                turn=0.1,
            )
            scallops.extend(tapering_run(b, at(s.p, s.sea, 0.06 * scale), inland, run))
        b.overlay(scallops, add=False)
        b.drop_smaller(1.8 * scale * scale)
        b.overlay(blocks, add=True)


def peak_ring_basin(b: Builder, span):
    """Unroll the terraced basin margin with a broken inner collar on the basin side."""
    complex_crater(b, span)
    count = 4 + int(b.unit() * 3)
    radius = span.width / (2 * pi)
    inner = radius * b.between(0.39, 0.46)
    spacing = span.width / count
    arcs = []
    for i in range(count):
        x = (i + 0.5) * spacing - b.half
        offset = radius - inner * b.between(0.84, 1.16)
        length = spacing * b.between(0.45, 0.92)
        arcs.append(
            ellipse((x, -offset), length / 2, 0.05 * radius, b.between(-0.08, 0.10))
        )
    b.overlay(arcs, add=True)


def astrobleme(b: Builder, span):
    for scale in span.octaves():
        (breaches, remnants) = ([], [])
        for s in b.spaced(2.4 * scale):
            inland = s.bearing + pi + b.between(-0.4, 0.4)
            run = Run(
                steps=3,
                step=0.52 * scale * b.between(0.8, 1.25),
                width=0.36 * scale,
                taper=0.62,
                turn=0.35,
            )
            breaches.extend(tapering_run(b, at(s.p, s.sea, 0.08 * scale), inland, run))
            if b.unit() < 0.42 and scale >= 2.0 * span.finest:
                strike = atan2(s.sea[0], -s.sea[1])
                p = at(s.p, s.sea, scale * b.between(0.45, 1.15))
                remnants.append(
                    ellipse(
                        p,
                        0.78 * scale * b.between(0.75, 1.25),
                        0.30 * scale,
                        strike + b.between(-0.25, 0.25),
                    )
                )
        b.overlay(breaches, add=False)
        b.drop_smaller(2.0 * scale * scale)
        b.overlay(remnants, add=True)


BUILDERS = {
    "horseshoe-brink": horseshoe_brink,
    "horseshoe-gorge": horseshoe_gorge,
    "curtain-brink": curtain_brink,
    "curtain-gorge": curtain_gorge,
    "cataract-brink": cataract_brink,
    "cataract-gorge": cataract_gorge,
    "rapids-brink": rapids_brink,
    "steam": steam,
    "breach": breach,
    "crystal": crystal,
    "canyon": canyon,
    "mesa": mesa,
    "lobate": lobate,
    "sag": sag,
    "shield": shield,
    "gullied": gullied,
    "collapse": collapse,
    "fissure": fissure,
    "scoria": scoria,
    "alpine": alpine,
    "cordillera": cordillera,
    "fault-block": fault_block,
    "fold-belt": fold_belt,
    "massif": massif,
    "spreading-ridge": spreading_ridge,
    "trench": trench,
    "fresh-crater": fresh_crater,
    "complex-crater": complex_crater,
    "peak-ring-basin": peak_ring_basin,
    "astrobleme": astrobleme,
}


def build(form: str, extent: str, seed: int = 1):
    b = Builder(form, extent, seed)
    BUILDERS[form](b, SPANS[extent])
    shore = {
        "profile": form,
        "extent": extent,
        "about": "synthetic",
        "courses": [],
        "rings": [],
        "reefs": [],
    }
    for closed, line in b.shoreline():
        shore["rings" if closed else "courses"].append(line)
    from . import lines

    if lines.COPPERHEAD:
        from atlas.generation.copperhead.catalogues.landforms.profiles import BY_KEY

        shore["about"] = BY_KEY[lines.forms()[form].key].teachers
    return shore
