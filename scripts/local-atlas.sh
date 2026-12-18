#!/usr/bin/env bash
# Local atlas for verification: the production database image and the Python server, on
# loopback only. One atlas and kept world serve every worktree: its state lives in the main
# checkout's git-ignored `.artifacts/local-atlas/`. See docs/local-atlas.md.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
engine=copperhead
interpreter="$root/python/.venv/bin/python"
case "${1:-}" in
  --v2) engine=v2; interpreter="$root/.artifacts/v2/.venv/bin/python"; shift ;;
  geology) if [[ "${2:-}" != \{* ]]; then exec "$root/scripts/science" "$@"; fi ;;
  topo|up|down|sql|profile|world|region|rerun|supplied|view|summary|compare|history|raster) ;;
  ""|help|-h|--help) exec "$root/scripts/science" --help ;;
  *) exec "$root/scripts/science" "$@" ;;
esac
main="$(dirname "$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)")"
home="${ATLAS_LOCAL_HOME:-$main/.artifacts/local-atlas}"
mkdir -p "$home"
database=vellum-local-atlas-db
volume=vellum-local-atlas
database_port="${ATLAS_LOCAL_DATABASE_PORT:-54338}"
export ATLAS_LOCAL_ENGINE="$engine"
client=("$interpreter" -m tools.local_atlas)
# On a Sulion development node only ports 26000-26010 on the node's LAN address reach a
# browser on the LAN; elsewhere the atlas stays on loopback.
if [[ -n "${SULION_PTY_ID:-}" ]]; then
  lan_address="$(ip -4 -brief addr show scope global 2>/dev/null | awk '{ sub(/\/.*/, "", $3) } !address && $3 ~ /^192\.168\./ { address=$3 } END { print address }')"
fi
host="${ATLAS_LOCAL_HOST:-${lan_address:-127.0.0.1}}"
default_port=$([[ -n "${lan_address:-}" ]] && echo 26010 || echo 44138)
port="${ATLAS_LOCAL_PORT:-$default_port}"
[[ "$port" =~ ^[1-9][0-9]{0,4}$ && "$port" -le 65535 ]] || { echo "Invalid atlas port: $port" >&2; exit 2; }
runtime=$home
if [[ "$port" != "$default_port" ]]; then runtime="$home/listeners/$port"; fi
# The harness reaches the server at the same address.
export ATLAS_LOCAL_HOST="$host" ATLAS_LOCAL_PORT="$port" ATLAS_SERVER_RUNTIME="$runtime"

# Passwords for the loopback-only database are made once and kept beside the world.
credentials() {
  mkdir -p "$home"
  if [[ ! -f "$home/credentials.env" ]]; then
    (
      umask 077
      for name in POSTGRES MAP MAP_READER; do
        echo "ATLAS_LOCAL_${name}_PASSWORD=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')"
      done >"$home/credentials.env"
    )
  fi
  set -a
  # shellcheck source=/dev/null
  . "$home/credentials.env"
  set +a
}

database_up() {
  if [[ "$(docker inspect -f '{{.State.Running}}' "$database" 2>/dev/null)" == true ]]; then
    return
  fi
  if docker inspect "$database" >/dev/null 2>&1; then
    docker start "$database" >/dev/null
  else
    docker build -q -t vellum-database:local "$root/database" >/dev/null
    docker run -d --name "$database" \
      -e POSTGRES_PASSWORD="$ATLAS_LOCAL_POSTGRES_PASSWORD" \
      -e ATLAS_MAP_PASSWORD="$ATLAS_LOCAL_MAP_PASSWORD" \
      -e ATLAS_MAP_READER_PASSWORD="$ATLAS_LOCAL_MAP_READER_PASSWORD" \
      -p "127.0.0.1:$database_port:5432" \
      -v "$volume:/var/lib/postgresql" \
      vellum-database:local >/dev/null
  fi
  for _ in $(seq 60); do
    docker exec "$database" pg_isready -U postgres -d vellum_maps >/dev/null 2>&1 && return
    sleep 1
  done
  echo "The database did not become ready; see: docker logs $database" >&2
  exit 1
}

server_down() {
  local runtime="${2:-$runtime}"
  if [[ -f "$runtime/server.pid" ]]; then
    local pid
    pid="$(cat "$runtime/server.pid")"
    if [[ "$(cat "/proc/$pid/comm" 2>/dev/null)" == atlas_server ]]; then
      echo "{\"event\":\"server.stop-request\",\"at\":\"$(date -u +%FT%TZ)\",\"pid\":$pid,\"command\":\"$1\"}" >>"$runtime/server.log"
      kill "$pid" 2>/dev/null || true
      # Wait for it to exit, so its port is free for the next server.
      for _ in $(seq 30); do
        kill -0 "$pid" 2>/dev/null || break
        sleep 1
      done
    fi
    rm -f "$runtime/server.pid"
  fi
  # The supervisor writes the exit record after the server ends; the next log starts after it.
  if [[ -f "$runtime/supervisor.pid" ]]; then
    local supervisor
    supervisor="$(cat "$runtime/supervisor.pid")"
    for _ in $(seq 10); do
      kill -0 "$supervisor" 2>/dev/null || break
      sleep 1
    done
    rm -f "$runtime/supervisor.pid"
  fi
}

other_server_running() {
  local file pid
  for file in "$home/server.pid" "$home"/listeners/*/server.pid; do
    if [[ -f "$file" ]] && read -r pid < "$file" &&
        [[ "$(cat "/proc/$pid/comm" 2>/dev/null)" == atlas_server ]]; then
      return 0
    fi
  done
  return 1
}

# Kibibytes of one /proc status or meminfo field, or 0.
kib() {
  awk -v key="$2:" '$1 == key { print $2; found = 1 } END { if (!found) print 0 }' "$1" 2>/dev/null || echo 0
}

# How the server ended, from its wait status: a signal is 128 + its number.
ending() {
  local status=$1
  case "$status" in
    0) echo "exited cleanly" ;;
    143) echo "stopped by SIGTERM" ;;
    137) echo "killed by SIGKILL: the out-of-memory killer or a kill -9 from outside" ;;
    134) echo "aborted (SIGABRT): a failed allocation or an aborting panic; see the lines above" ;;
    139) echo "crashed with a segmentation fault (SIGSEGV), often a stack overflow" ;;
    *) if ((status > 128)); then echo "killed by signal $((status - 128))"; else echo "exited with status $status"; fi ;;
  esac
}

# Runs the server and writes, into the server log, its resident memory each time it grows
# by another GiB and how it ended, so a server that dies without a word still leaves both.
supervise() {
  "$@" &
  local child=$! peak=0 step=0 rss hwm status
  echo "$child" >"$runtime/server.pid"
  echo "$$" >"$runtime/supervisor.pid"
  trap 'kill "$child" 2>/dev/null' TERM
  while kill -0 "$child" 2>/dev/null; do
    rss=$(kib "/proc/$child/status" VmRSS)
    hwm=$(kib "/proc/$child/status" VmHWM)
    local generator
    for generator in $(cat "/proc/$child/task/$child/children" 2>/dev/null); do
      rss=$((rss + $(kib "/proc/$generator/status" VmRSS)))
      hwm=$((hwm + $(kib "/proc/$generator/status" VmHWM)))
    done
    ((hwm > peak)) && peak=$hwm
    if ((rss / 1048576 > step)); then
      step=$((rss / 1048576))
      echo "{\"event\":\"server.memory\",\"at\":\"$(date -u +%FT%TZ)\",\"residentGiB\":$step,\"availableGiB\":$(($(kib /proc/meminfo MemAvailable) / 1048576))}"
    fi
    sleep 2
  done
  wait "$child"
  status=$?
  echo "{\"event\":\"server.exit\",\"at\":\"$(date -u +%FT%TZ)\",\"pid\":$child,\"status\":$status,\"ending\":\"$(ending "$status")\",\"peakResidentGiB\":$((peak / 1048576)),\"availableGiB\":$(($(kib /proc/meminfo MemAvailable) / 1048576))}"
}

server_up() {
  if [[ "${1:-}" == --built ]]; then
    if [[ ! -x "$interpreter" ]]; then
      echo "Run make ENGINE=$engine local-up to install the Python server and harness first." >&2
      return 1
    fi
  else
    command -v cmake >/dev/null || { echo "Put CMake on PATH to build the native extension" >&2; exit 1; }
    (cd "$root" && make ENGINE="$engine" native-wheel)
  fi
  local pid
  if [[ -s "$runtime/server.pid" ]] && read -r pid < "$runtime/server.pid" &&
      [[ "$(cat "/proc/$pid/comm" 2>/dev/null)" == atlas_server ]]; then
    if [[ "/proc/$pid/exe" -ef "$interpreter" ]] &&
        [[ "${1:-}" == --built ]]; then
      echo "Local atlas at http://$host:$port/"
      return
    fi
  fi
  server_down up
  local url="postgresql://%s:%s@127.0.0.1:$database_port/%s"
  mkdir -p "$home/map-assets" "$home/generation-resources" "$runtime"
  # Earlier servers' logs are kept: the last run's final lines are the evidence of a crash.
  [[ -f "$runtime/server.log" ]] && cat "$runtime/server.log" >>"$runtime/server-history.log"
  echo "{\"event\":\"server.start\",\"at\":\"$(date -u +%FT%TZ)\"}" >"$runtime/server.log"
  # The command runner reaps its process group on exit. Give the supervisor its own session.
  # shellcheck disable=SC2059
  ATLAS_BIND="$host:$port" \
    ATLAS_MAP_DATABASE_URL="$(printf "$url" atlas_maps "$ATLAS_LOCAL_MAP_PASSWORD" vellum_maps)" \
    ATLAS_MAP_READER_URL="$(printf "$url" atlas_map_reader "$ATLAS_LOCAL_MAP_READER_PASSWORD" vellum_maps)" \
    ATLAS_MAP_ASSETS="$home/map-assets" \
    ATLAS_GENERATION_RESOURCES="$home/generation-resources" \
    ATLAS_FRONTEND="$root/frontend/dist" \
    RUST_BACKTRACE=1 \
    setsid bash -c "$(declare -f kib ending supervise)"$'\nruntime=$ATLAS_SERVER_RUNTIME; supervise "$@"' \
    atlas-supervisor "$interpreter" -m atlas.hosts.lan </dev/null >>"$runtime/server.log" 2>&1 &
  for _ in $(seq 10); do
    [[ -s "$runtime/server.pid" ]] && break
    sleep 0.2
  done
  for _ in $(seq 60); do
    curl -s -o /dev/null "http://$host:$port/" && { echo "Local atlas at http://$host:$port/"; return; }
    kill -0 "$(cat "$runtime/server.pid")" 2>/dev/null || break
    sleep 1
  done
  echo "The server did not start; see $runtime/server.log" >&2
  exit 1
}

# Samples the running server with perf for the given seconds and writes a flat report.
# The host keeps perf_event_paranoid restrictive, so perf runs in a container with
# CAP_PERFMON in the host PID namespace. CALL_GRAPH=dwarf records unwound stacks.
profile() {
  local seconds="${1:-30}" out selected_pid
  if [[ ! -s "$runtime/server.pid" ]] || ! read -r selected_pid < "$runtime/server.pid"; then
    echo "No running atlas on port $port" >&2
    return 1
  fi
  local generator
  for generator in $(cat "/proc/$selected_pid/task/$selected_pid/children"); do
    if [[ "$(cat "/proc/$generator/comm" 2>/dev/null)" == atlas_generatio* ]]; then
      selected_pid=$generator
      break
    fi
  done
  out="$home/profiles/$(date -u +%Y%m%dT%H%M%SZ)"
  mkdir -p "$out"
  docker build -q -t vellum-profile:local "$root/scripts/profile" >/dev/null
  local graph=(-g)
  [[ "${CALL_GRAPH:-}" == dwarf ]] && graph=(--call-graph dwarf,16384)
  docker run --rm --pid=host --cap-add PERFMON --cap-add SYS_PTRACE -e ATLAS_PROFILE_PID="$selected_pid" \
    -e ATLAS_PROFILE_NAMESPACE="$(readlink /proc/self/ns/pid)" \
    -v "$root:$root:ro" -v "$out:/out" vellum-profile:local sh -c '
      pid=$(for p in /proc/[0-9]*; do
        case "$(cat "$p/comm" 2>/dev/null)" in atlas_server | atlas_generatio*) ;; *) continue ;; esac
        [ "$(readlink "$p/ns/pid" 2>/dev/null)" = "$ATLAS_PROFILE_NAMESPACE" ] || continue
        if sed -n "/^NSpid:/s/.*[[:space:]]//p" "$p/status" | grep -qx "$ATLAS_PROFILE_PID"; then
          echo "${p#/proc/}"
          break
        fi
      done | head -1)
      [ -n "$pid" ] || { echo "No running atlas_server" >&2; exit 1; }
      perf record -F 199 "$@" -p "$pid" -o /out/perf.data -- sleep "$0" >/dev/null 2>&1
      perf report -i /out/perf.data --stdio --no-children --sort symbol \
        --percent-limit 0.5 -g none 2>/dev/null | grep -v "^#" | grep -v "^$" >/out/report.txt
      chown -R '"$(id -u):$(id -g)"' /out' "$seconds" "${graph[@]}"
  echo "$out/report.txt"
  head -25 "$out/report.txt"
}

# Run the tools package from this checkout, even when invoked from elsewhere.
harness() {
  if [[ ! -x "${client[0]}" ]]; then
    echo "Run make ENGINE=$engine local-up to install the Python harness first." >&2
    return 1
  fi
  PYTHONPATH="$root/python${PYTHONPATH:+:$PYTHONPATH}" "${client[@]}" "$@"
}

if [[ "${1:-}" == --built ]]; then shift; fi
case "${1:-}" in
  topo)
    shift
    maps_dir="$root/.artifacts/local-atlas/maps"
    if [[ ! -d "$maps_dir" && -d "$home/maps" ]]; then maps_dir="$home/maps"; fi
    exec "$root/scripts/science" topo \
      --maps-dir "$maps_dir" --out "$root/.artifacts/local-atlas/topo" "$@"
    ;;
  view)
    shift
    harness check-map "${1:-}"
    reports="$root/.artifacts/local-atlas/maps"
    if [[ ! -f "$reports/${1:-}/map.json" ]]; then reports="$home/maps"; fi
    exec node "$root/scripts/local-atlas-view.mjs" "$reports" "http://$host:$port" "$@"
    ;;
  sql)
    shift
    terminal=(-i)
    if [[ -t 0 && -t 1 ]]; then terminal+=(-t); fi
    exec docker exec "${terminal[@]}" "$database" psql -X -w -v ON_ERROR_STOP=1 -U atlas_map_reader -d vellum_maps "$@"
    ;;
  profile)
    profile "${2:-30}"
    ;;
  up)
    credentials
    database_up
    server_up "${2:-}"
    ;;
  down)
    server_down down
    if ! other_server_running; then docker stop "$database" >/dev/null 2>&1 || true; fi
    ;;
  # Removes the kept world: the database volume and every stored file.
  reset)
    for listener in "$home" "$home"/listeners/*; do
      [[ ! -d "$listener" ]] || server_down reset "$listener"
    done
    docker rm -f "$database" >/dev/null 2>&1 || true
    docker volume rm "$volume" >/dev/null 2>&1 || true
    rm -rf "$home"
    ;;
  supplied|world|region|rerun|geology|summary|compare|history|raster)
    harness "$@"
    ;;
  ""|-h|--help|help)
    echo "Local atlas V2: up, down, supplied, world, region, rerun, geology, summary, compare, history, raster, topo, view, profile, sql, reset."
    if [[ -x "${client[0]}" ]]; then
      harness --help
    fi
    ;;
  *)
    echo "Unsupported atlas harness command '$1'. Run scripts/local-atlas.sh --v2 --help." >&2
    exit 2
    ;;
esac
