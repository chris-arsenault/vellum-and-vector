# Local atlas

The Python harness in [tools/local_atlas](../python/tools/local_atlas/) sends requests to the Python LAN service over
HTTP. It can create candidates and accept one for publication. **Generate**
in the LAN editor publishes the initial map directly. Both clients use the
same Python process selection, Rust computation and PostGIS publication path.
The [process sampling guide](process-noise.md) describes field and event algorithms
and how to compare them on a saved terrain raster. Start with the focused tests.

```sh
make test
make test-postgis
```

## Inspect supplied maps

With Docker running, build the native wheel after checkout or native changes.
Run the harness against the same four linked maps used in browser and GIS tests.

```sh
make native-wheel
scripts/local-atlas.sh supplied
scripts/local-atlas.sh supplied glen village
```

The command publishes the island, its unsaved coastal reach and two saved
local maps to disposable PostGIS. It writes reports for all four maps or just
the names you pass (`island`, `coast`, `glen`, `village`). Each folder under
`.artifacts/local-atlas/supplied/` contains a map descriptor, a summary and PNGs.
The database and assets disappear on exit. The kept atlas can stay offline.

Define geography and relationships in [scenarios.py](../python/tools/local_atlas/scenarios.py).
Use the glen for crossings, underground passages and floors, and the village
for streets, plots and addresses. [publish.py](../python/tools/local_atlas/publish.py)
turns a scene into GIS layers and features. The browser, editing checks and
reports share [one installer](../python/tools/local_atlas/supplied.py).

## Generate and inspect maps

New worlds use Copperhead. Start the LAN host with `make local-up` and
use `make local-world` to create or reopen `world-copperhead.json`.
The region command inherits the creating generator. Rerunning a Copperhead
region uses its retained parent. A rerun from a named
[stage](../python/src/atlas/generation/copperhead/processes/stages.py) keeps
everything made before it. The local harness and editor use the
same world and region workflow.

```sh
make local-up
scripts/local-atlas.sh world --name Continental --seed 713 --quality draft
make local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior PARENT=Continental
make local-rerun MAP=Interior FROM=geology
make local-rerun MAP=Continental FROM=ecosystems
scripts/local-atlas.sh summary Interior
```

### V2 comparisons

For later stages or local ground, use the explicit V2 host and client.
The following examples use V2 and its separate kept world.

```sh
make ENGINE=v2 local-up
make ENGINE=v2 local-world
scripts/local-atlas.sh --v2 world --name Continental --quality standard --seed 713 --width 6000000 --height 3000000
make ENGINE=v2 local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior PARENT=Continental
make ENGINE=v2 local-rerun MAP=Interior FROM=climate THROUGH=climate
scripts/local-atlas.sh --v2 summary Interior
scripts/local-atlas.sh --v2 compare Continental Interior
```

During `up` the launcher runs `make ENGINE=v2 native-wheel` to install the development
dependencies and the server’s `atlas_native` extension in `.artifacts/v2/.venv`.
It starts `atlas.hosts.lan` with the local PostGIS database. The client runs
directly from Python source. It reads published GeoTIFFs with tifffile,
shades terrain with NumPy and draws the vector layers with resvg and Pillow.
Subsequent commands use that client and server. The default `world` reopens the kept map. To check changed generation code
on an existing map without regenerating earlier stages (such as Geology), run
`scripts/local-atlas.sh --v2 rerun NAME --from <stage-or-process> [--through <stage>]` (or
`make ENGINE=v2 local-rerun`). Stage names are case- and separator-insensitive, and rerunning a child
map automatically refreshes to its parent map's latest saved revision. `region --name NAME`
refuses to overwrite an existing map name unless `--fresh` is passed, preventing accidental
full regeneration or duplicate library entries. Use `world --fresh` to replace the default
kept reference in `world-v2.json`.
Use `--quality draft|standard|fine` on world or region creation. Regions inherit the parent quality when omitted.
Historical maps and trial data stay on disk. World and region use physical metres.
To refine a published outline, use `region --at X,Y --outline --name NAME` to list
choices, then add `--choice N`. The `geology` command also accepts an explicit
polygon selection.

To inspect a product without publishing a whole map, use the candidate API.

```sh
scripts/local-atlas.sh --v2 geology '{"action":"start","generatorVersion":2,"seed":42}' | jq '{candidate, lineage, materialization}'
scripts/local-atlas.sh --v2 geology '{"action":"vary","candidate":"<candidate-id>","change":{"kind":"reroll","owner":"elevation"}}' | jq '{candidate, lineage, materialization}'
scripts/local-atlas.sh --v2 geology '{"action":"discard","candidates":["<candidate-id>","<reroll-id>"]}'
```

Accept a candidate with `{"action":"accept","candidate":"<candidate-id>","name":"Geology trial"}`.
Read the result with `summary Geology-trial`, `history Geology-trial`,
`raster Geology-trial terrain`, `topo`, or `view Geology-trial`. The map descriptor and overview
live in `.artifacts/local-atlas/maps/<folder>/`.

To evaluate elevation and landforms visually, always run `make local-topo` (or
`scripts/local-atlas.sh topo --maps <world> <country> <province> <city>`) after
`rerun <map> --from geology --through geology`. It renders unclipped hypsometric hillshade,
minor and labeled index topographic contour lines in metres, 3D oblique surface meshes,
and metric cross-sections straight from the exported `terrain.tif` bundles into
`.artifacts/local-atlas/topo/` (printing repo-root-relative paths without needing a
running server or downstream climate/ecology stages). Compare or reuse existing outputs
before making another map.

For a geological child of a kept map, use the same selection command with
`--level city`, `--level street`, or `--level ground`. Street and ground accept
`--hex-size` (default `3m`). For example, select a 300 m square of exposed land with
`region --parent NAME --at X,Y --width 300 --height 300 --level street --hex-size 3m --name NAME`.
The child inherits its parent's coasts and substrate. Reroll Landforms to vary the exposed rock
or Elevation to vary the fine relief around the accepted forms. Select a settlement
for a city layout, then select inside a district for streets, holdings, buildings and
services that inherit its program. A street or ground selection can also use regional
settlement and farm geography directly.

## Local services

The harness connects to the Python LAN service. The default is loopback
port 44138, or the development node's LAN address and port 26010 in a managed Sulion
terminal. Run `make ENGINE=v2 local-down` to stop the listener. An additional listener can use
`ATLAS_LOCAL_HOST=127.0.0.1 ATLAS_LOCAL_PORT=44139 scripts/local-atlas.sh --v2 up --built`.
Use the same environment for its commands and for `down`. The listeners share the
database and stored maps. Local database passwords are created on first start.
Use `make ENGINE=v2 local-sql` or `scripts/local-atlas.sh --v2 sql -c '…'` for read-only GIS queries.

## Profiling

`make ENGINE=v2 local-profile SECONDS=30` samples the running server with perf for that many
seconds while a job runs. The host's `perf_event_paranoid` stays restrictive; perf runs
in a container built from `scripts/profile/` with `CAP_PERFMON` in the host PID
namespace, and finds the server by name. Each profile is written to
`.artifacts/local-atlas/profiles/<time>/`: `perf.data` and `report.txt`, the share of
samples per function. `CALL_GRAPH=dwarf` also records unwound call stacks for
`perf report -i perf.data` inside the same image; unwinding stops inside GEOS, so
callers of geometry-engine work do not show.

To attribute time to a stage, start a candidate with `{"action":"start","generatorVersion":2,"seed":42}`,
which runs geology only, and send `{"action":"vary","candidate":"<id>","change":{"kind":"advance"}}`
once per stage. Each reply's wall time is that stage, plus the fixed cost of a candidate
reply (an advance with no stage left). Profile a single stage by starting
`make ENGINE=v2 local-profile` just before its advance.
