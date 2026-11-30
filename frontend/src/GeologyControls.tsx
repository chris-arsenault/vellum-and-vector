import { useState } from "react";
import type { GeologyChange, GeologyControls, GeologyFeature, GeologyProduct } from "@atlas/map";

import { geologyProductNames as owners } from "@atlas/map";
type Props = {
  regional: boolean;
  controls: GeologyControls;
  owner: GeologyProduct;
  change: (edit: GeologyChange) => void;
};
const fields = {
  "landmass-topology": [
    ["count", "Landmass families", 1],
    ["sizeVariation", "Size variation", 0.05],
    ["landFraction", "Land fraction", 0.05],
    ["fragmentation", "Fragmentation", 0.05],
    ["roughness", "Coast roughness", 0.05],
  ],
  "geological-provinces": [
    ["orientation", "Belt bearing (radians)", 0.1],
    ["diversity", "Rock diversity", 0.05],
    ["spacing", "Province spacing", 0.05],
    ["activity", "Tectonic activity", 0.05],
  ],
  "landform-definitions": [
    ["prominence", "Intended relief (m)", 100],
    ["width", "Relative width", 0.05],
    ["branching", "Ridge branches", 1],
    ["density", "Landform density", 0.05],
    ["rarity", "Unusual landforms", 0.05],
    ["asymmetry", "Shape asymmetry", 0.05],
  ],
  elevation: [["roughness", "Terrain roughness", 0.05]],
} as const;
export function ProductControls({ controls, owner, change, regional }: Props) {
  const [draft, setDraft] = useState(controls);
  return (
    <fieldset>
      <legend>{owners[owner]} controls</legend>
      <GeologyFields controls={draft} owner={owner} regional={regional} update={setDraft} />
      <button type="button" onClick={() => change({ kind: "controls", ...draft })}>
        Apply controls
      </button>
    </fieldset>
  );
}
export function GeologyFields({
  controls: draft,
  owner,
  regional,
  update,
}: Omit<Props, "change"> & { update(value: GeologyControls): void }) {
  const group = (
    {
      "landmass-topology": "coasts",
      "geological-provinces": "structure",
      "landform-definitions": "landforms",
      elevation: "",
    } as const
  )[owner];
  const values: Record<string, number> = group ? draft[group] : { roughness: draft.roughness };
  return (
    <>
      {fields[owner]
        .filter(([key]) => !regional || owner !== "landmass-topology" || key === "roughness")
        .map(([key, label, step]) => (
          <label key={key}>
            {label}
            <input
              type="number"
              step={step === 1 ? 1 : "any"}
              required
              value={Number.isFinite(values[key]) ? values[key] : ""}
              onChange={(e) =>
                update(
                  group
                    ? { ...draft, [group]: { ...draft[group], [key]: e.target.valueAsNumber } }
                    : { ...draft, roughness: e.target.valueAsNumber }
                )
              }
            />
          </label>
        ))}
    </>
  );
}
interface EditProps {
  anchorRadius: number;
  groundHeight: number;
  feature?: GeologyFeature;
  owner: GeologyProduct;
  points: [number, number][];
  reset(): void;
  change: (e: GeologyChange) => void;
}
export function FeatureEdits(props: EditProps) {
  if (props.owner === "elevation") return <HeightEdit {...props} />;
  if (!props.feature) return null;
  return <SelectedFeatureEdits {...props} feature={props.feature} />;
}
function SelectedFeatureEdits(props: EditProps & { feature: GeologyFeature }) {
  const { feature, owner, points, reset, change } = props;
  const [height, setHeight] = useState(feature.dimensions?.[0] ?? 1600),
    [width, setWidth] = useState(feature.dimensions?.[1] ?? props.anchorRadius);
  return (
    <fieldset>
      <legend>{feature.kind}</legend>
      <button
        disabled={feature.pinned}
        onClick={() => change({ kind: "pin", feature: feature.id })}
      >
        {feature.pinned ? "Pinned" : "Pin feature"}
      </button>
      {owner === "landmass-topology" && (
        <>
          <p>Click successive coast vertices on the candidate map to redraw this landmass.</p>
          <button
            disabled={points.length < 3}
            onClick={() =>
              change({
                kind: "coast",
                feature: feature.id,
                geometry: { type: "Polygon", coordinates: [[...points, points[0]]] },
              })
            }
          >
            Adopt coast
          </button>
          <button disabled={!points.length} onClick={reset}>
            Clear vertices
          </button>
        </>
      )}
      {owner === "landform-definitions" && (
        <>
          <p>Draw a ridge path, or choose a centre and axis endpoint for an area landform.</p>
          <label>
            Relief (m)
            <input
              type="number"
              value={height}
              onChange={(e) => setHeight(e.target.valueAsNumber)}
            />
          </label>
          <label>
            Width (m)
            <input type="number" value={width} onChange={(e) => setWidth(e.target.valueAsNumber)} />
          </label>
          <button
            onClick={() => change({ kind: "landform", feature: feature.id, height, width, points })}
          >
            Adopt shape
          </button>
        </>
      )}
      {owner === "geological-provinces" && (
        <>
          <p>Place one hotspot or draw a fault through this province.</p>
          <button
            disabled={!points.length}
            onClick={() => change({ kind: "structure", feature: feature.id, points })}
          >
            Adopt structural anchors
          </button>
        </>
      )}
    </fieldset>
  );
}
function HeightEdit({ points, change, groundHeight, anchorRadius }: EditProps) {
  const [height, setHeight] = useState(groundHeight),
    [width, setWidth] = useState(anchorRadius);
  return (
    <fieldset>
      <legend>Anchor a height</legend>
      <label>
        Height (m)
        <input type="number" value={height} onChange={(e) => setHeight(e.target.valueAsNumber)} />
      </label>
      <label>
        Radius (m)
        <input type="number" value={width} onChange={(e) => setWidth(e.target.valueAsNumber)} />
      </label>
      <p>Choose the anchor point on the candidate map.</p>
      <button
        disabled={!points.length}
        onClick={() =>
          change({ kind: "height", height, radius: width, point: points[points.length - 1] })
        }
      >
        Apply height
      </button>
    </fieldset>
  );
}
