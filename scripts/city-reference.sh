#!/usr/bin/env bash
# Reference inputs for City and Street development on the shared local atlas.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
reports=.artifacts/local-atlas
shared=${ATLAS_LOCAL_HOME:-$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")/.artifacts/local-atlas}
[[ ${1:-} == views ]] || { echo "Historical city views require previously exported input. V2 generates worlds and regions." >&2; exit 2; }
city=${2:-nishi}
case "$city" in
  nishi) reference=experiments/Nishi-founded-districts-176ff34c6e0b4cd2ad7ee11ad87a1ba6/trial-1 ;;
  mitsu) reference=experiments/Mitsu-court-and-parcel-commons-0dde7f6373ac433b8a80fd263470b1ff/trial-1 ;;
  vila) reference=experiments/Vila-refined-catchments-and-commons-fd9790251c8f495eabca171c72a9a03c/trial-1 ;;
  kikuchihara) reference=maps/Kikuchihara-recursive-city ;;
  *) echo "Choose nishi, mitsu, vila or kikuchihara" >&2; exit 2 ;;
esac

input=${3:-$reports/$reference}
if [[ -z "${3:-}" && ! -d "$input" ]]; then input="$shared/$reference"; fi
if [[ ! -d "$input" ]]; then
  echo "Missing historical city export at $input." >&2
  exit 1
fi
prepare_views() {
  local folder=$1
  if [[ -f "$folder/map.json" ]] &&
     [[ ! -f "$folder/city-view-features.json" || ! -f "$folder/terrain.tif" || ! -f "$folder/raster-Population.tif" ]]; then
    echo "Missing exported city features or rasters in $folder." >&2
    return 1
  fi
}
prepare_views "$input"
args=("$input")
if [[ -n ${4:-} ]]; then
  prepare_views "$4"
  args+=(--compare "$4")
fi
if [[ -n ${5:-} ]]; then args+=(--out "$5"); fi
exec uv run --script scripts/city-views.py "${args[@]}"
