import type { StoredContext } from "@atlas/context";

const areaFormat = new Intl.NumberFormat(undefined, { maximumSignificantDigits: 3 });
const timeFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

function formatArea(km2: number | null): string {
  return km2 === null ? "—" : `${areaFormat.format(km2)} km²`;
}
function formatTime(iso: string | null): string {
  return iso === null ? "—" : timeFormat.format(new Date(iso));
}

/** Column labels over the library rows, in the same grid. */
export function LibraryColumns() {
  return (
    <div className="lib-row lib-columns" aria-hidden="true">
      <span>Map</span>
      <span>Kind</span>
      <span>Status</span>
      <span className="lib-number">Area</span>
      <span>Created</span>
      <span>Last update</span>
      <span />
    </div>
  );
}
/** A map's area, creation and last write, as three cells of its row. */
export function MapDetails({ map }: { map?: StoredContext }) {
  return (
    <>
      <span className="lib-detail lib-number">{map && formatArea(map.areaKm2)}</span>
      <span className="lib-detail" title={map?.created ?? undefined}>
        {map && formatTime(map.created)}
      </span>
      <span className="lib-detail" title={map?.updated ?? undefined}>
        {map && formatTime(map.updated)}
      </span>
    </>
  );
}
