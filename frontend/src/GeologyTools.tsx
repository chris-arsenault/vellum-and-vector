import { useId, useState } from "react";
import type { GeologyFeature, GeologyProduct } from "@atlas/map";
import type { GeologyStageModel as Model } from "./useGeologyStage";
import { heightAt, lengthUnit, stepShapes, type Point } from "./geologySteps";

interface ShapeProps {
  model: Model;
  feature: GeologyFeature;
}
/** What can be done to the one shape chosen in the open step. */
export function ShapeTools({ model, feature, name }: ShapeProps & { name: string }) {
  return (
    <div className="geology-shape">
      <h5>{name}</h5>
      <KeepShape model={model} feature={feature} />
      {feature.owner === "landmass-topology" && <CoastTool model={model} feature={feature} />}
      {feature.owner === "geological-provinces" && (
        <StructureTool model={model} feature={feature} />
      )}
      {feature.owner === "landform-definitions" && (
        <LandformTool key={model.stage.candidate + feature.id} model={model} feature={feature} />
      )}
    </div>
  );
}
function KeepShape({ model, feature }: ShapeProps) {
  if (feature.pinned)
    return (
      <p className="geology-kept">
        Kept. Rerolls leave this {stepShapes[feature.owner as GeologyProduct]?.[0]} as it is.
      </p>
    );
  return (
    <button
      type="button"
      disabled={model.busy}
      onClick={() => void model.change({ kind: "pin", feature: feature.id })}
    >
      Keep through rerolls
    </button>
  );
}
function placed(count: number, noun: string) {
  if (!count) return `No ${noun}s placed yet.`;
  return `${count} ${noun}${count === 1 ? "" : "s"} placed.`;
}
function CoastTool({ model, feature }: ShapeProps) {
  const { points } = model;
  if (model.tool !== "coast")
    return (
      <button type="button" disabled={model.busy} onClick={() => model.draw("coast")}>
        Redraw coast
      </button>
    );
  return (
    <div className="geology-tool">
      <p>
        Click around the new coast on the map, corner by corner. {placed(points.length, "corner")}
      </p>
      <div className="geology-actions">
        <button
          type="button"
          className="geology-go"
          disabled={model.busy || points.length < 3}
          onClick={() =>
            void model.change({
              kind: "coast",
              feature: feature.id,
              geometry: { type: "Polygon", coordinates: [[...points, points[0]]] },
            })
          }
        >
          Use this coast
        </button>
        <button type="button" onClick={() => model.draw(null)}>
          Cancel
        </button>
      </div>
    </div>
  );
}
function StructureTool({ model, feature }: ShapeProps) {
  const { points } = model;
  if (model.tool !== "structure")
    return (
      <button type="button" disabled={model.busy} onClick={() => model.draw("structure")}>
        Add a hotspot or fault
      </button>
    );
  return (
    <div className="geology-tool">
      <p>
        Click inside this province on the map. One point makes a volcanic hotspot; two or more draw
        a fault. {placed(points.length, "point")}
      </p>
      <div className="geology-actions">
        <button
          type="button"
          className="geology-go"
          disabled={model.busy || !points.length}
          onClick={() => void model.change({ kind: "structure", feature: feature.id, points })}
        >
          {points.length > 1 ? "Draw fault" : "Place hotspot"}
        </button>
        <button type="button" onClick={() => model.draw(null)}>
          Cancel
        </button>
      </div>
    </div>
  );
}
const lines = new Set(["range", "valley", "escarpment", "ledge"]);
/** Whole numbers for large sizes, one decimal for the small ones of a local map. */
const tidy = (value: number) => (value >= 100 ? Math.round(value) : Math.round(value * 10) / 10);
function LandformTool({ model, feature }: ShapeProps) {
  const unit = lengthUnit(model.scale);
  const [height, setHeight] = useState(tidy(feature.dimensions?.[0] ?? 0));
  const [width, setWidth] = useState(tidy((feature.dimensions?.[1] ?? 0) / unit.metres));
  const moving = model.tool === "landform";
  const points = moving ? model.points : [];
  const ready = height > 0 && width > 0 && points.length !== 1;
  return (
    <div className="geology-tool">
      <div className="geology-pair">
        <NumberBox label="Height (m)" value={height} change={setHeight} />
        <NumberBox label={`Width (${unit.label})`} value={width} change={setWidth} />
      </div>
      <MoveLandform model={model} feature={feature} />
      <KeepHeight model={model} feature={feature} height={height} />
      <button
        type="button"
        className="geology-go"
        disabled={model.busy || !ready}
        onClick={() =>
          void model.change({
            kind: "landform",
            feature: feature.id,
            height,
            width: width * unit.metres,
            points,
          })
        }
      >
        Apply shape
      </button>
    </div>
  );
}
/** A long landform follows a clicked line; a round one takes a centre and one far end. */
function KeepHeight({ model, feature, height }: ShapeProps & { height: number }) {
  if (feature.pinned || !["range", "plateau", "valley"].includes(feature.kind)) return null;
  return (
    <button
      type="button"
      disabled={model.busy || !(height > 0)}
      onClick={() => void model.change({ kind: "keepHeight", feature: feature.id, height })}
    >
      Keep height through rerolls
    </button>
  );
}
function MoveLandform({ model, feature }: ShapeProps) {
  if (model.tool !== "landform")
    return (
      <button type="button" disabled={model.busy} onClick={() => model.draw("landform")}>
        Move or redraw it
      </button>
    );
  return (
    <p>
      {lines.has(feature.kind)
        ? "Click along its new line on the map."
        : "Click its new centre on the map, then the far end of its long side."}{" "}
      {placed(model.points.length, "point")}{" "}
      <button type="button" onClick={() => model.draw(null)}>
        Leave it where it is
      </button>
    </p>
  );
}
/** Raises or lowers the ground around one clicked point; the Elevation step's only tool. */
export function HeightTool({ model }: { model: Model }) {
  const point = model.points[0];
  return (
    <div className="geology-group">
      <h4>Set a height</h4>
      {point ? (
        <HeightForm key={point.join()} model={model} point={point} />
      ) : (
        <p className="hint">Click the map where the height should change.</p>
      )}
    </div>
  );
}
function HeightForm({ model, point }: { model: Model; point: Point }) {
  const { stage } = model;
  const unit = lengthUnit(model.scale);
  const now = heightAt(stage, point);
  const [west, south, east, north] = stage.bounds;
  const [height, setHeight] = useState(Math.round(now ?? 0));
  const [reach, setReach] = useState(
    Math.max(1, Math.round((0.03 * Math.min(east - west, north - south)) / unit.metres))
  );
  return (
    <div className="geology-tool">
      {now !== null && (
        <p>The chosen point is {Math.round(now).toLocaleString("en")} m high now.</p>
      )}
      <div className="geology-pair">
        <NumberBox label="New height (m)" value={height} change={setHeight} />
        <NumberBox label={`Reaches (${unit.label})`} value={reach} change={setReach} />
      </div>
      <p className="hint">Land stays land and sea stays sea, so keep the same side of zero.</p>
      <div className="geology-actions">
        <button
          type="button"
          className="geology-go"
          disabled={model.busy || !Number.isFinite(height) || !(reach > 0)}
          onClick={() =>
            void model.change({ kind: "height", point, height, radius: reach * unit.metres })
          }
        >
          Set height
        </button>
        <button type="button" onClick={model.clearPoints}>
          Choose another point
        </button>
      </div>
    </div>
  );
}
function NumberBox(props: { label: string; value: number; change(value: number): void }) {
  const id = useId();
  return (
    <div className="geology-number">
      <label htmlFor={id}>{props.label}</label>
      <input
        id={id}
        type="number"
        value={Number.isFinite(props.value) ? props.value : ""}
        onChange={(event) => props.change(event.target.valueAsNumber)}
      />
    </div>
  );
}
