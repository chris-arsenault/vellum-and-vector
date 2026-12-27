"""Copperhead science harness.

Run scripts/science test to check Copperhead and shared operations.
Use scripts/science --v2 for V2 studies and coast and chain calibration.
"""

from __future__ import annotations

import argparse
import sys
import time
from pathlib import Path

from . import topo

DEFAULT_OUT = topo.REPO_ROOT / ".artifacts" / "noise-lab" / "out"


def register_landforms(sub):
    water = sub.add_parser(
        "water", help="Inspect drainage and compare production channel and shore forms"
    )
    water.add_argument("--seed", type=int, default=7)
    water.add_argument("--out", type=Path, default=DEFAULT_OUT / "water")
    water.add_argument("--bounds", type=float, nargs=4)
    water.add_argument(
        "--resume", action="store_true", help="Reuse the local pre-water terrain"
    )
    mouths = sub.add_parser(
        "mouths", help="Compare river mouths, lake margins and former waterlines"
    )
    mouths.add_argument("--seed", type=int, default=7)
    mouths.add_argument(
        "--checkpoint",
        type=Path,
        help="Inspect a generated Copperhead Water checkpoint",
    )
    mouths.add_argument("--out", type=Path, default=DEFAULT_OUT / "mouths")
    ecosystems = sub.add_parser(
        "ecosystems", help="Settle soil and living cover together"
    )
    ecosystems.add_argument("--seed", type=int, default=7)
    ecosystems.add_argument("--out", type=Path, default=DEFAULT_OUT / "ecosystems")
    places = sub.add_parser(
        "places", help="Draw the landscapes of a finished Copperhead world"
    )
    places.add_argument(
        "--checkpoint",
        type=Path,
        required=True,
        help="Read a finished Copperhead world",
    )
    places.add_argument(
        "--region", type=Path, help="Compare a finished map refined from that world"
    )
    places.add_argument(
        "--finer",
        type=Path,
        nargs=2,
        metavar=("THROUGH", "STRAIGHT"),
        help="Two finer maps of one piece of the region: refined from it, and straight from the world",
    )
    places.add_argument("--out", type=Path, default=DEFAULT_OUT / "ecosystems")
    resources = sub.add_parser(
        "resources", help="Study mineral bodies and living concentrations"
    )
    resources.add_argument("--seed", type=int, default=7)
    resources.add_argument(
        "--checkpoint",
        type=Path,
        help="Add comparisons on a Copperhead landscape with living cover",
    )
    resources.add_argument("--out", type=Path, default=DEFAULT_OUT / "resources")
    wildlife = sub.add_parser(
        "wildlife", help="Draw the animal populations of a finished Copperhead world"
    )
    wildlife.add_argument(
        "--checkpoint",
        type=Path,
        required=True,
        help="Read a finished Copperhead world",
    )
    wildlife.add_argument(
        "--region", type=Path, help="Add a finished map refined from that world"
    )
    wildlife.add_argument("--out", type=Path, default=DEFAULT_OUT / "wildlife")
    rivers = sub.add_parser(
        "river-work",
        help="Compare constructed reaches with generated valleys and falls",
    )
    rivers.add_argument("--seed", type=int, default=7)
    rivers.add_argument("--out", type=Path, default=DEFAULT_OUT / "river-work")
    rivers.add_argument(
        "--resume", action="store_true", help="Reuse the saved Water study terrain"
    )
    study = sub.add_parser("ice", help="Inspect generated ice on a world and region")
    study.add_argument("--seed", type=int, default=7)
    study.add_argument("--out", type=Path, default=DEFAULT_OUT / "ice")
    study.add_argument(
        "--bounds", type=float, nargs=4, default=[3780000, 2570000, 4060000, 2850000]
    )
    study.add_argument(
        "--resume",
        action="store_true",
        help="Reuse the pre-ice world and regional terrain",
    )

    placement = sub.add_parser(
        "ice-placement", help="Compare Aurora and Fire on two seed 7 regions"
    )
    placement.add_argument("--out", type=Path, default=DEFAULT_OUT / "ice")
    placement.add_argument(
        "--resume", action="store_true", help="Reuse saved terrain and weather"
    )

    ice = sub.add_parser(
        "glaciers", help="Compare three glacier forms on matched mountain terrain"
    )
    ice.add_argument("--seed", type=int, default=7)
    ice.add_argument("--out", type=Path, default=DEFAULT_OUT / "glaciers")

    p_mtn = sub.add_parser(
        "mountains",
        help="Render 9-type Latin-square mountain sheets + stages + 1x/5x/25x zoom",
    )
    p_mtn.add_argument("--seed", type=int, default=7)
    p_mtn.add_argument("--out", type=Path, default=DEFAULT_OUT)
    p_mtn.add_argument("--stages", type=int, nargs=2, metavar=("ROW", "COL"))
    p_mtn.add_argument(
        "--scales-only",
        action="store_true",
        help="Render only the 1x -> 5x -> 25x multi-scale sheet",
    )
    p_mtn.add_argument(
        "--no-scales",
        action="store_true",
        help="Skip 1x -> 5x -> 25x multi-scale zoom sheet",
    )
    p_mtn.add_argument(
        "--cube",
        action="store_true",
        help="Also render full 27-combination plan sheets",
    )

    p_plt = sub.add_parser(
        "plateaus",
        help="Render 9-type Latin-square plateaus, escarpments, cuestas & mesas",
    )
    p_plt.add_argument("--seed", type=int, default=7)
    p_plt.add_argument("--out", type=Path, default=DEFAULT_OUT)
    p_plt.add_argument("--stages", type=int, nargs=2, metavar=("ROW", "COL"))

    p_vlc = sub.add_parser(
        "volcanics",
        help="Render 9-type Latin-square volcanoes, sector breaches & calderas",
    )
    p_vlc.add_argument("--seed", type=int, default=7)
    p_vlc.add_argument("--out", type=Path, default=DEFAULT_OUT)
    p_vlc.add_argument("--stages", type=int, nargs=2, metavar=("ROW", "COL"))

    p_imp = sub.add_parser(
        "impacts",
        help="Render 9-type Latin-square impact craters, terraced basins & astroblemes + 1x/5x/25x zoom",
    )
    p_imp.add_argument("--seed", type=int, default=7)
    p_imp.add_argument("--out", type=Path, default=DEFAULT_OUT)
    p_imp.add_argument("--stages", type=int, nargs=2, metavar=("ROW", "COL"))
    p_imp.add_argument("--no-scales", action="store_true")


def register_civilization(sub):
    for name, help_text, out_name in (
        (
            "cultures",
            "Inspect M1 cultural domain space, faiths, origins and scale consistency",
            "cultures",
        ),
        (
            "settlements",
            "Inspect M2 settlement roles, Zipf hierarchy and 1x/5x/25x density",
            "settlements",
        ),
        (
            "realms",
            "Inspect M3 realms, multimodal ways, demographic mix and 1x/5x/25x borders",
            "realms",
        ),
    ):
        p = sub.add_parser(name, help=help_text)
        p.add_argument(
            "--checkpoint",
            type=Path,
            required=True,
            help="Read a finished Copperhead world",
        )
        p.add_argument(
            "--region", type=Path, help="Compare a 5x region refined from that world"
        )
        p.add_argument(
            "--finer",
            type=Path,
            nargs=2,
            metavar=("THROUGH", "STRAIGHT"),
            help="Two 25x maps of one piece of the region: nested through it, and direct from the world",
        )
        p.add_argument("--out", type=Path, default=DEFAULT_OUT / out_name)
        if name == "realms":
            p.add_argument(
                "--prepare-scales",
                action="store_true",
                help="Build or resume the canonical 1x/5x/25x (nested & direct) pyramid from --checkpoint",
            )
            p.add_argument(
                "--scales-out",
                type=Path,
                help="Cache directory for prepared multi-scale checkpoints (defaults to --out/scales)",
            )
            p.add_argument("--focus", type=float, nargs=2, metavar=("X_M", "Y_M"))
            p.add_argument(
                "--resume", action="store_true", help="Reuse cached scale checkpoints"
            )

    scales = sub.add_parser(
        "civilization-scales",
        help="Build and cache the canonical 1x / 5x / 25x (nested & direct) checkpoint pyramid",
    )
    scales.add_argument(
        "--checkpoint",
        type=Path,
        required=True,
        help="Finished Copperhead world checkpoint",
    )
    scales.add_argument("--out", type=Path, default=DEFAULT_OUT / "civilization-scales")
    scales.add_argument("--focus", type=float, nargs=2, metavar=("X_M", "Y_M"))
    scales.add_argument(
        "--resume",
        action="store_true",
        help="Reuse cached scale checkpoints when present",
    )


def register_v2(sub):
    p_crv = sub.add_parser(
        "curves", help="Preview six catalogue shore profiles and descriptors"
    )
    p_crv.add_argument("--seed", type=int, default=7)
    p_crv.add_argument("--out", type=Path, default=DEFAULT_OUT)

    sweep = sub.add_parser(
        "study", help="Measure incision on matched ridges across seeds"
    )
    sweep.add_argument("--out", type=Path, default=DEFAULT_OUT / "study")
    sweep.add_argument("--revision", required=True)
    sweep.add_argument("--seeds", nargs="+", type=int, default=[7, 42, 73])
    sweep.add_argument("--samples", type=int, default=12)
    sweep.add_argument("--design-seed", type=int, default=1)
    sweep.add_argument("--hardness", type=float, nargs=2, default=[0.0, 1.0])
    sweep.add_argument("--diffusion", type=float, nargs=2, default=[0.0, 0.08])
    sweep.add_argument("--incision-m", type=float, nargs=2, default=[1.0, 8.0])


def main():
    parser = argparse.ArgumentParser(
        prog="scripts/science",
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument(
        "--v2", action="store_true", help="Use the V2 lab and host bindings"
    )
    sub = parser.add_subparsers(dest="cmd", required=True)
    register_landforms(sub)
    register_civilization(sub)

    from . import continents, geology, landforms, magic, provinces, wind

    continents.register(sub, DEFAULT_OUT / "continents")
    provinces.register(sub, DEFAULT_OUT / "provinces")
    landforms.register(sub, DEFAULT_OUT / "landforms")
    geology.register(sub, DEFAULT_OUT / "geology")
    wind.register(sub, DEFAULT_OUT / "wind")
    wind.register(sub, DEFAULT_OUT / "ocean", name="ocean")
    wind.register(sub, DEFAULT_OUT / "temperature", name="temperature")
    wind.register(sub, DEFAULT_OUT / "moisture", name="moisture")
    magic.register(sub, DEFAULT_OUT / "magic")

    p_cst = sub.add_parser(
        "coasts",
        help="Render 16 3D coastal margins, fjords, rias & barrier lagoons + 1x/5x/25x zoom",
    )
    p_cst.add_argument("--seed", type=int, default=7)
    p_cst.add_argument("--out", type=Path, default=DEFAULT_OUT / "coasts")
    p_cst.add_argument("--stages", type=int, nargs=2, metavar=("ROW", "COL"))
    p_cst.add_argument("--no-scales", action="store_true")

    p_sys = sub.add_parser(
        "systems",
        help="Render 9 coupled coast-bay-island systems (San Fran, Long Island, Florida Keys) + 1x/5x/25x zoom",
    )
    p_sys.add_argument("--seed", type=int, default=7)
    p_sys.add_argument("--out", type=Path, default=DEFAULT_OUT / "systems")
    p_sys.add_argument("--no-scales", action="store_true")

    p_isl = sub.add_parser(
        "islands",
        help="Render 9-type Latin-square islands, strait archipelagos & atolls + 1x/5x/25x zoom",
    )
    p_isl.add_argument("--seed", type=int, default=7)
    p_isl.add_argument("--out", type=Path, default=DEFAULT_OUT / "islands")
    p_isl.add_argument("--stages", type=int, nargs=2, metavar=("ROW", "COL"))
    p_isl.add_argument("--no-scales", action="store_true")

    p_fld = sub.add_parser(
        "fields",
        help="Render native and experimental spatial field, spectral, and GP conditioning sheets",
    )
    p_fld.add_argument("--seed", type=int, default=42)
    p_fld.add_argument("--out", type=Path, default=DEFAULT_OUT)

    p_top = sub.add_parser(
        "topo",
        help="Render topographic contour, 3D surface & metric cross-section sheets from published local-atlas maps",
    )
    p_top.add_argument(
        "--maps",
        nargs="+",
        help="Exported map folder names under .artifacts/local-atlas/maps/",
    )
    p_top.add_argument("--maps-dir", type=Path, default=topo.DEFAULT_MAPS_DIR)
    p_top.add_argument("--out", type=Path, default=topo.DEFAULT_TOPO_OUT)
    p_top.add_argument(
        "--window",
        action="append",
        metavar="MAP:NAME:CX_KM,CY_KM,HALF_KM[:TX_KM,TY_KM]",
        help="Render explicit coordinate window(s) instead of the automatic multi-family suite",
    )

    image = sub.add_parser(
        "image", help="Analyze an image or compare registered renders"
    )
    image.add_argument("path", type=Path)
    image.add_argument("--compare", type=Path)
    image.add_argument(
        "--crop", nargs=4, type=int, metavar=("X", "Y", "WIDTH", "HEIGHT")
    )
    image.add_argument(
        "--channel", choices=("luma", "r", "g", "b", "a"), default="luma"
    )
    image.add_argument("--threshold", type=float, default=0.5)
    image.add_argument("--out", type=Path, default=DEFAULT_OUT)

    compare = sub.add_parser(
        "conditioning", help="Compare sparse points and patch conditioning"
    )
    compare.add_argument("--terrain", type=Path)
    compare.add_argument("--reference", type=int, nargs=2, default=(288, 136))
    compare.add_argument("--exemplar", type=int, nargs=2, default=(152, 136))
    compare.add_argument("--out", type=Path, default=DEFAULT_OUT)
    sub.add_parser(
        "dynamics", help="Compare dynamics on fixed input fields"
    ).add_argument("--out", type=Path, default=DEFAULT_OUT)

    from .profiles import commands

    commands.register(sub, DEFAULT_OUT / "profiles")
    if sys.argv[1:2] == ["--v2"]:
        register_v2(sub)
    args = parser.parse_args()
    t0 = time.time()
    if args.cmd == "profiles":
        try:
            paths = commands.run(args)
        except (OSError, ValueError, KeyError, TypeError) as error:
            parser.error(str(error))
    elif args.cmd == "continents":
        paths = continents.run(args)
    elif args.cmd == "magic":
        paths = magic.run(args)
    elif args.cmd == "temperature":
        paths = wind.temperature(args)
    elif args.cmd == "moisture":
        paths = wind.moisture(args)
    elif args.cmd == "ocean":
        paths = wind.ocean(args)
    elif args.cmd == "wind":
        paths = wind.run(args)
    elif args.cmd == "geology":
        paths = geology.run(args)
    elif args.cmd == "landforms":
        paths = landforms.run(args)
    elif args.cmd == "provinces":
        paths = provinces.run(args)
    elif args.cmd == "conditioning":
        from .comparisons import render

        paths = render(args)
    elif args.cmd == "dynamics":
        from .comparisons import dynamics

        paths = dynamics(args.out)
    elif args.cmd == "study":
        from .study import study

        try:
            paths = study(
                args.out,
                args.revision,
                args.seeds,
                args.samples,
                args.design_seed,
                [args.hardness, args.diffusion, args.incision_m],
            )
        except ValueError as error:
            parser.error(str(error))
    elif args.cmd == "image":
        from .images import inspect_image

        try:
            paths = inspect_image(
                args.path,
                args.out,
                args.compare,
                args.crop,
                args.channel,
                args.threshold,
            )
        except (OSError, ValueError) as error:
            parser.error(str(error))
    elif args.cmd == "mouths":
        from .features import mouth_gallery

        if args.checkpoint:
            from .features import mouth_maps

            paths = mouth_maps.render(args.out, args.checkpoint)
        else:
            paths = mouth_gallery.render(args.out, args.seed)
    elif args.cmd == "ecosystems":
        from .features import ecosystem_gallery

        paths = ecosystem_gallery.render(args.out, args.seed)
    elif args.cmd == "places":
        from .features import ecosystem_place_gallery

        paths = ecosystem_place_gallery.render(
            args.out,
            args.checkpoint,
            args.region,
            tuple(args.finer) if args.finer else None,
        )
    elif args.cmd == "resources":
        from .features import resource_gallery

        paths = resource_gallery.render(args.out, args.seed, args.checkpoint)
    elif args.cmd == "wildlife":
        from .features import wildlife_gallery

        paths = wildlife_gallery.render(args.out, args.checkpoint, args.region)
    elif args.cmd == "cultures":
        from .features import civilization_gallery

        paths = civilization_gallery.render_cultures(
            args.out,
            args.checkpoint,
            args.region,
            tuple(args.finer) if args.finer else None,
        )
    elif args.cmd == "settlements":
        from .features import civilization_gallery

        paths = civilization_gallery.render_settlements(
            args.out,
            args.checkpoint,
            args.region,
            tuple(args.finer) if args.finer else None,
        )
    elif args.cmd == "realms":
        from .features import civilization_gallery

        scales_dir = args.scales_out or (
            args.out / "scales" if args.prepare_scales else None
        )
        paths = civilization_gallery.render_realms(
            args.out,
            args.checkpoint,
            args.region,
            tuple(args.finer) if args.finer else None,
            prepare_scales_dir=scales_dir,
            focus=tuple(args.focus) if args.focus else None,
            resume=args.resume,
        )
    elif args.cmd == "civilization-scales":
        from .features import civilization_gallery

        paths = civilization_gallery.run_scales(
            args.out,
            args.checkpoint,
            focus=tuple(args.focus) if args.focus else None,
            resume=args.resume,
        )
    elif args.cmd == "river-work":
        from .features import river_gallery

        paths = river_gallery.render(
            args.out, args.seed, DEFAULT_OUT / "water" if args.resume else None
        )
    elif args.cmd == "water":
        from .features import water

        paths = water.render(args.out, args.seed, args.bounds, args.resume)
    elif args.cmd == "ice":
        from .features import ice

        paths = ice.render(args.out, args.seed, args.bounds, args.resume)
    elif args.cmd == "ice-placement":
        from .features import ice_placement

        paths = ice_placement.render(args.out, args.resume)
    elif args.cmd == "glaciers":
        from .features import glacier_gallery

        paths = glacier_gallery.render(args.out, args.seed)
    elif args.cmd == "mountains":
        from .features import mountains

        if args.scales_only:
            paths = [mountains.render_multiscale_sheet(args.out, seed=args.seed)]
        else:
            stages_cell = tuple(args.stages) if args.stages is not None else None
            paths = mountains.render_all(
                args.out,
                seed=args.seed,
                stages_cell=stages_cell,
                include_scales=not args.no_scales,
                include_cube=args.cube,
            )
    elif args.cmd == "plateaus":
        from .features import plateaus

        stages_cell = tuple(args.stages) if args.stages is not None else None
        paths = plateaus.render_all(args.out, seed=args.seed, stages_cell=stages_cell)
    elif args.cmd == "volcanics":
        from .features import volcanics

        stages_cell = tuple(args.stages) if args.stages is not None else None
        paths = volcanics.render_all(args.out, seed=args.seed, stages_cell=stages_cell)
    elif args.cmd == "islands":
        from .features import islands

        stages_cell = tuple(args.stages) if args.stages is not None else None
        paths = islands.render_all(
            args.out,
            seed=args.seed,
            stages_cell=stages_cell,
            include_scales=not args.no_scales,
        )
    elif args.cmd == "coasts":
        from .features import coasts

        stages_cell = tuple(args.stages) if args.stages is not None else None
        paths = coasts.render_all(
            args.out,
            seed=args.seed,
            stages_cell=stages_cell,
            include_scales=not args.no_scales,
        )
    elif args.cmd == "impacts":
        from .features import impacts

        stages_cell = tuple(args.stages) if args.stages is not None else None
        paths = impacts.render_all(
            args.out,
            seed=args.seed,
            stages_cell=stages_cell,
            include_scales=not args.no_scales,
        )
    elif args.cmd == "systems":
        from .features import coastal_systems

        paths = coastal_systems.render_all(
            args.out, seed=args.seed, include_scales=not args.no_scales
        )
    elif args.cmd == "fields":
        from . import fields

        paths = fields.render_field_gallery(args.out, seed=args.seed)
    elif args.cmd == "curves":
        from . import curves

        paths = [curves.render_curve_gallery(args.out, seed=args.seed)]
    elif args.cmd == "topo":
        paths = topo.render_topo_suite(
            map_names=args.maps,
            out_dir=args.out,
            maps_dir=args.maps_dir,
            windows=args.window,
        )
    else:
        raise ValueError(f"Unknown command {args.cmd}")

    print(f"Completed in {time.time() - t0:.2f}s:")
    for p in paths:
        print(f"  {topo.rel_path(p)}")


if __name__ == "__main__":
    main()
