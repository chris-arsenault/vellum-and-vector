import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { AdaptiveMultiplier, GeologyStart, Geography, Quality, MapEditing } from "@atlas/map";
import { ErrorMessage } from "./ErrorMessage";

const bands = { northern: [10, 70], both: [-70, 70], poles: [-90, 90] } as const;
export function WorldGeographyFields({
  value,
  change,
}: {
  value: Geography;
  change(v: Geography): void;
}) {
  const [band, setBand] = useState(
    Object.entries(bands).find(
      ([, range]) => range[0] === value.south && range[1] === value.north
    )?.[0] ?? "custom"
  );
  return (
    <fieldset className="setup-world-grid">
      <legend>World geography</legend>
      <label>
        East–west boundary
        <select
          value={value.cylindrical ? "cylinder" : "open"}
          onChange={(e) => change({ ...value, cylindrical: e.target.value === "cylinder" })}
        >
          <option value="cylinder">Cylindrical (wrap longitude)</option>
          <option value="open">Open edges</option>
        </select>
      </label>
      <label>
        Latitude range
        <select
          value={band}
          onChange={(e) => {
            const key = e.target.value;
            setBand(key);
            if (key in bands) {
              const [south, north] = bands[key as keyof typeof bands];
              change({ ...value, south, north });
            }
          }}
        >
          <option value="both">Both hemispheres (70° S to 70° N)</option>
          <option value="northern">Northern (10° N to 70° N)</option>
          <option value="poles">Pole to pole</option>
          <option value="custom">Custom latitudes</option>
        </select>
      </label>
      {band === "custom" &&
        (["south", "north"] as const).map((edge) => (
          <label key={edge}>
            {edge === "south" ? "Southern" : "Northern"} latitude (°)
            <input
              type="number"
              step="any"
              min={edge === "north" ? value.south : -90}
              max={edge === "south" ? value.north : 90}
              required
              value={value[edge]}
              onChange={(e) => change({ ...value, [edge]: e.target.valueAsNumber })}
            />
          </label>
        ))}
      <label>
        Latitude spacing
        <select
          value={value.projection}
          onChange={(e) =>
            change({ ...value, projection: e.target.value as Geography["projection"] })
          }
        >
          <option value="equalArea">Equal area</option>
          <option value="evenDegrees">Even degrees</option>
        </select>
      </label>
    </fieldset>
  );
}
type SamplingProps = {
  editing: MapEditing;
  start: GeologyStart;
  local: GeologyStart["local"];
  width: number;
  height: number;
  quality?: Quality;
  adaptive?: AdaptiveMultiplier;
  change(q: Quality): void;
  changeAdaptive(m: AdaptiveMultiplier | undefined): void;
};
const fmt = new Intl.NumberFormat(undefined, { maximumFractionDigits: 2 });
const adaptiveChoices: readonly AdaptiveMultiplier[] = [1, 2, 4, 8, 16, 32];
function parseAdaptive(raw: string): AdaptiveMultiplier | undefined {
  return raw === "auto" ? undefined : (Number(raw) as AdaptiveMultiplier);
}
export function SamplingFields(props: SamplingProps) {
  const { editing, start, local, width, height, quality, adaptive, change, changeAdaptive } = props;
  const action = {
    action: "estimate",
    generatorVersion: start.generatorVersion,
    frame: [0, 0, width * 1000, height * 1000],
    selection: start.selection,
    adopt: start.adopt,
    centeredWidth: start.centeredWidth,
    framing: start.framing,
    local,
    quality,
    adaptive,
  } satisfies Parameters<MapEditing["geology"]>[0];
  const estimate = useQuery({
    queryKey: ["geology-sampling", action],
    queryFn: () => editing.geology(action),
    enabled: width > 0 && height > 0,
  });
  const data = estimate.data;
  return (
    <fieldset>
      <legend>Generation detail</legend>
      <label>
        Resolution
        <select
          value={quality ?? data?.quality ?? "standard"}
          onChange={(e) => change(e.target.value as Quality)}
        >
          <option value="draft">Draft</option>
          <option value="standard">Standard</option>
          <option value="fine">Fine</option>
        </select>
      </label>
      <label>
        Adaptive detail
        <select
          value={adaptive === undefined ? "auto" : String(adaptive)}
          onChange={(e) => changeAdaptive(parseAdaptive(e.target.value))}
        >
          <option value="auto">Automatic ({data ? `${data.adaptive}×` : "by resolution"})</option>
          {adaptiveChoices.map((m) => (
            <option key={m} value={String(m)}>
              {m === 1 ? "1× (Off)" : `${m}×`}
            </option>
          ))}
        </select>
      </label>
      {data && (
        <p>
          {fmt.format(data.spacing)} m spacing ·{" "}
          {data.adaptive > 1 &&
            `${fmt.format(data.finestSpacing)} m adaptive (${data.adaptive}×) · `}
          {data.cellArea >= 1e6
            ? fmt.format(data.cellArea / 1e6) + " km²"
            : fmt.format(data.cellArea) + " m²"}{" "}
          per cell · approximately {fmt.format(data.cells)} cells
        </p>
      )}
      <ErrorMessage error={estimate.error} />
    </fieldset>
  );
}
