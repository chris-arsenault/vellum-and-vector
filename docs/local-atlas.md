# Local atlas

The native harness generates V2 world, regional and local maps. The harness
creates and accepts candidates. **Generate** in the editor publishes the initial
map directly. Both paths use the same Rust processes and GIS publication.
The [process sampling guide](process-noise.md) describes field and event algorithms
and how to compare them on a saved terrain raster. Start with the focused tests.

```sh
cargo +stable test --locked -p atlas-chance -p atlas-hpc -p atlas-generation-v2
```

## Generate and inspect maps

```sh
make local-up
make local-world
scripts/local-atlas.sh world --name Continental --quality standard --seed 713 --width 6000000 --height 3000000
make local-region AT=3000000,1500000 WIDTH=600000 NAME=Interior PARENT=Continental
scripts/local-atlas.sh summary Interior
scripts/local-atlas.sh compare Continental Interior
```

The launcher builds the release server and harness during `up`. Each subsequent
command uses that build. The default `world` reopens the kept map. To check changed
generation code on the same inputs, run `make local-up`, then generate a named
world with the original seed and dimensions. Compare its folder with the earlier
one. Use `world --fresh` to replace the default kept reference in `world-v2.json`.
Use `--quality draft|standard|fine` on world or region creation. Regions inherit the parent quality when omitted.
Historical maps and trial data stay on disk. World and region use physical metres.
To refine a published outline, use `region --at X,Y --outline --name NAME` to list
choices, then add `--choice N`. The `geology` command also accepts an explicit
polygon selection.

To inspect a product without publishing a whole map, use the candidate API.

```sh
scripts/local-atlas.sh geology '{"action":"start","seed":42}' | jq '{candidate, lineage, materialization}'
scripts/local-atlas.sh geology '{"action":"vary","candidate":"<candidate-id>","change":{"kind":"reroll","owner":"elevation"}}' | jq '{candidate, lineage, materialization}'
scripts/local-atlas.sh geology '{"action":"discard","candidates":["<candidate-id>","<reroll-id>"]}'
```

Accept a candidate with `{"action":"accept","candidate":"<candidate-id>","name":"Geology trial"}`.
Read the result with `summary Geology-trial`, `history Geology-trial`,
`raster Geology-trial terrain`, or `view Geology-trial`. The map descriptor and overview
live in `.artifacts/local-atlas/maps/<folder>/`. Compare or reuse existing outputs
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

The harness uses the native atlas server and local PostGIS. The default is loopback
port 44138, or the development node's LAN address and port 26010 in a managed Sulion
terminal. Run `make local-down` to stop the listener. An additional listener can use
`ATLAS_LOCAL_HOST=127.0.0.1 ATLAS_LOCAL_PORT=44139 scripts/local-atlas.sh up --built`.
Use the same environment for its commands and for `down`. The listeners share the
database and stored maps. Local database passwords are created on first start.
Use `make local-sql` or `scripts/local-atlas.sh sql -c '…'` for read-only GIS queries.

## Profiling

`make local-profile SECONDS=30` samples the running server with perf for that many
seconds while a job runs. The host's `perf_event_paranoid` stays restrictive; perf runs
in a container built from `scripts/profile/` with `CAP_PERFMON` in the host PID
namespace, and finds the server by name. Each profile is written to
`.artifacts/local-atlas/profiles/<time>/`: `perf.data` and `report.txt`, the share of
samples per function. `CALL_GRAPH=dwarf` also records unwound call stacks for
`perf report -i perf.data` inside the same image; unwinding stops inside GEOS, so
callers of geometry-engine work do not show.

To attribute time to a stage, start a candidate with `{"action":"start","seed":42}`,
which runs geology only, and send `{"action":"vary","candidate":"<id>","change":{"kind":"advance"}}`
once per stage. Each reply's wall time is that stage, plus the fixed cost of a candidate
reply (an advance with no stage left). Profile a single stage by starting
`make local-profile` just before its advance.

## Historical process unit tests

These V1 benches operate on supplied ground and saved captures independently of the
V2 local atlas. They are relevant when working on the historical processes themselves.

## The town bench

A rule of the street rounds is proven before any map is generated. The bench in
`crates/atlas-generation/src/atlas/town/bench.rs` founds a small district on constructed
level ground and runs the real street steps round after round inside a unit test: about
half a second a round. Each step's sources, site conditions and offered plots come from
the functions the map's driver calls, so the bench is that driver without the map.

A test says what goes in (the district's people and size, its civic order or single terms
of its order, its program, its land) and checks what comes out (streets laid, each home's
street, means, plot and kind).

```sh
cargo +stable test -p atlas-generation --lib atlas::town::bench            # the checks
cargo +stable test -p atlas-generation --lib survey_of_order_terms -- --ignored --nocapture
cargo +stable test -p atlas-generation --lib survey_of_civic_orders -- --ignored --nocapture
cargo +stable test -p atlas-generation --lib survey_of_plots -- --ignored --nocapture
```

The three surveys print a table for a person to read: what each term, each civic order
or each plot offer makes of the same district. Read one before and after a rule change.

The bench leaves out what only a map has: the trade and waste signals spread over the
lattice between steps, neighbouring towns, kept links, worked fields, outlying
settlement and kept practices. A question about those needs the bench extended first.

## The city wall bench

City walls have a bench of their own in
`crates/atlas-generation/src/processes/town/urban/defenses/bench.rs`. It constructs a small
round city on the real lattice and puts it through the real wall step for every settlement
turn a city map runs, in under a second a city. A test says what goes in (the townsfolk of each
era, the weight of what moves the town to defend itself, its roll, how crowded and how
built its ground) and checks what walls come out.

```sh
cargo +stable test -p atlas-generation --lib defenses::bench               # the checks
cargo +stable test -p atlas-generation --lib survey_of_walls -- --ignored --nocapture
```

The survey draws the walls of the same city, as text, under a spread of histories, causes
and rolls, and once with chance stilled. The checks include the two every rule needs:
under eight rolls no two walls stand on much the same ground, and with chance stilled
every roll raises the same wall. The bench's ground does not move between rounds, so it
shows what the wall step makes of a given city and never how a city answers its walls:
people gathering behind them, districts divided along them and ways gated through them
need a map.
