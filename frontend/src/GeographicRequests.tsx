import { useState, type ReactNode } from "react";
import type { GeographicIntent, GeographicOutcome, GeologyProduct, Placement } from "@atlas/map";
import type { DrawTool, GeologyStageModel } from "./useGeologyStage";
import type { Point } from "./geologySteps";

type InstructionOwner = GeologyProduct | "rivers-lakes";
type Model = Omit<GeologyStageModel, "open"> & { open: InstructionOwner };
const outcomes: Record<InstructionOwner, GeographicOutcome[]> = {
  "landmass-topology": ["island"],
  "geological-provinces": ["shield", "volcanicBelt"],
  "landform-definitions": ["range", "plateau", "valley"],
  elevation: ["highland", "lowland"],
  "rivers-lakes": ["river"],
};
const names: Record<GeographicOutcome, string> = {
  island: "Island",
  shield: "Shield province",
  volcanicBelt: "Volcanic belt",
  range: "Mountain range",
  plateau: "Plateau",
  valley: "Valley",
  highland: "High country",
  lowland: "Low country",
  river: "River",
};
type Mode = Placement["kind"] | "newIsland";
const labels: Record<Mode, string> = {
  anywhere: "Anywhere suitable",
  existing: "Follow existing feature",
  at: "At a point",
  near: "Near a point",
  within: "Mark an area",
  along: "Sketch a course",
  inside: "Inside a feature",
  between: "Between two features",
  newIsland: "On a new island",
};
const drawing: Partial<Record<Mode, DrawTool>> = {
  at: "location",
  near: "location",
  within: "area",
  along: "course",
};
const directions: Partial<Record<Mode, string>> = {
  at: "Click the location on the map.",
  near: "Click the centre of the search area.",
  within: "Click around the area on the map.",
  along: "Click along the approximate course.",
  newIsland: "Generation will also place an island in open water to support this feature.",
};
function placementPoints(p: Placement): Point[] {
  switch (p.kind) {
    case "existing":
    case "at":
    case "near":
      return [p.point];
    case "within":
      return p.outline;
    case "along":
      return p.course;
    default:
      return [];
  }
}
// LAN HTTP origins expose getRandomValues even when randomUUID is unavailable.
function instructionId() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}
function fresh(model: Model, outcome: GeographicOutcome): GeographicIntent {
  const [w, s, e, n] = model.stage.bounds;
  return {
    id: instructionId(),
    name: names[outcome],
    outcome,
    placement: { kind: "anywhere" },
    required: true,
    preferLocation: false,
    reach: Math.max(1, Math.round(Math.min(e - w, n - s) * 0.035)),
    height: null,
    placementRoll: 0,
  };
}
export function GeographicRequests({ model, children }: { model: Model; children?: ReactNode }) {
  const [editing, setEditing] = useState<GeographicIntent | null>(null);
  if (model.stage.generatorVersion === 3) return <>{children}</>;
  const kinds = outcomes[model.open];
  const rows = (model.stage.instructions ?? []).filter((row) =>
    kinds.includes(row.instruction.outcome)
  );
  const edit = (d: GeographicIntent | null) => {
    setEditing(d);
    model.draw(
      d ? (drawing[d.placement.kind] ?? "request") : null,
      d ? placementPoints(d.placement) : []
    );
  };
  return (
    <div className="geology-group">
      <h4>Geographic instructions</h4>
      {rows.map(({ instruction: d, status, inherited }) => (
        <div key={d.id}>
          <strong>{d.name}</strong> · {status}
          {inherited && " (from parent)"}
          {!inherited && (
            <div className="geology-actions">
              <button disabled={model.busy} onClick={() => edit(d)}>
                Edit {d.name}
              </button>
              <button
                disabled={model.busy}
                onClick={() => void model.change({ kind: "forget", instruction: d.id })}
              >
                Remove {d.name}
              </button>
              {!["existing", "at", "along"].includes(d.placement.kind) && (
                <button
                  disabled={model.busy}
                  onClick={() =>
                    void model.change({
                      kind: "declare",
                      instructions: [{ ...d, placementRoll: d.placementRoll + 1 }],
                    })
                  }
                >
                  Reroll placement
                </button>
              )}
            </div>
          )}
        </div>
      ))}
      {editing ? (
        <RequestEditor key={editing.id} model={model} original={editing} close={() => edit(null)} />
      ) : (
        <button disabled={model.busy} onClick={() => edit(fresh(model, kinds[0]))}>
          Add geographic instruction
        </button>
      )}
      {!editing && children}
    </div>
  );
}
interface FormState {
  mode: Mode;
  radius: number;
  first: string;
  second: string;
}
function relation(state: FormState): Placement | null {
  if (!state.first) return null;
  if (state.mode !== "between") return { kind: "inside", feature: state.first };
  if (!state.second || state.second === state.first) return null;
  return { kind: "between", first: state.first, second: state.second };
}
function drawnPlacement(mode: Mode, points: Point[], radius: number): Placement | null {
  if (mode === "within") return points.length >= 3 ? { kind: "within", outline: points } : null;
  if (mode === "along") return points.length >= 2 ? { kind: "along", course: points } : null;
  if (!points[0]) return null;
  if (mode === "at") return { kind: "at", point: points[0] };
  return radius > 0 ? { kind: "near", point: points[0], radius } : null;
}
function placement(state: FormState, points: Point[]): Placement | null {
  switch (state.mode) {
    case "anywhere":
      return { kind: "anywhere" };
    case "existing":
      return points[0] ? { kind: "existing", point: points[0] } : null;
    case "newIsland":
    case "inside":
    case "between":
      return relation(state);
    default:
      return drawnPlacement(state.mode, points, state.radius);
  }
}
function initialState(p: Placement, reach: number): FormState {
  return {
    mode: p.kind,
    radius: p.kind === "near" ? p.radius : reach,
    first: p.kind === "inside" ? p.feature : p.kind === "between" ? p.first : "",
    second: p.kind === "between" ? p.second : "",
  };
}
type EditorProps = { model: Model; original: GeographicIntent; close(): void };
function RequestEditor({ model, original, close }: EditorProps) {
  const [d, set] = useState(original);
  const [state, update] = useState(() => initialState(original.placement, d.reach));
  const [island] = useState(() => fresh(model, "island"));
  const location = placement(
    state.mode === "newIsland" ? { ...state, first: island.id } : state,
    model.points
  );
  const submit = async () => {
    if (!location) return;
    const instruction = { ...d, placement: location };
    const instructions =
      state.mode === "newIsland"
        ? [{ ...island, name: d.name + " island", reach: d.reach * 3 }, instruction]
        : [instruction];
    if (await model.change({ kind: "declare", instructions })) close();
  };
  const mode = (value: Mode) => {
    update({ ...state, mode: value });
    model.draw(drawing[value] ?? "request");
  };
  return (
    <fieldset className="geographic-request" disabled={model.busy}>
      <legend>Describe the geography</legend>
      <label>
        Feature{" "}
        <select
          value={d.outcome}
          onChange={(e) => {
            const outcome = e.target.value as GeographicOutcome;
            set({ ...d, outcome, name: d.name === names[d.outcome] ? names[outcome] : d.name });
            mode("anywhere");
          }}
        >
          {outcomes[model.open].map((k) => (
            <option key={k} value={k}>
              {names[k]}
            </option>
          ))}
        </select>
      </label>
      <label>
        Name <input value={d.name} onChange={(e) => set({ ...d, name: e.target.value })} />
      </label>
      <PlacementFields model={model} d={d} state={state} update={update} mode={mode} />
      <Dimensions d={d} set={set} owner={model.open} />
      <div className="geology-actions">
        <button
          disabled={!location || !(d.reach > 0) || !d.name.trim()}
          onClick={() => void submit()}
        >
          Apply instruction
        </button>
        <button onClick={close}>Cancel</button>
      </div>
    </fieldset>
  );
}
function Dimensions({
  d,
  set,
  owner,
}: {
  d: GeographicIntent;
  set(d: GeographicIntent): void;
  owner: InstructionOwner;
}) {
  return (
    <>
      <label>
        Reach (m){" "}
        <input
          type="number"
          min="1"
          value={d.reach || ""}
          onChange={(e) => set({ ...d, reach: e.target.valueAsNumber })}
        />
      </label>
      {["landform-definitions", "elevation"].includes(owner) && (
        <label>
          Height (m, optional){" "}
          <input
            type="number"
            min="1"
            value={d.height ?? ""}
            onChange={(e) => set({ ...d, height: e.target.value ? e.target.valueAsNumber : null })}
          />
        </label>
      )}
      <label>
        <input
          type="checkbox"
          checked={d.required}
          onChange={(e) => set({ ...d, required: e.target.checked })}
        />{" "}
        Required
      </label>
      <label>
        <input
          type="checkbox"
          checked={d.preferLocation}
          onChange={(e) => set({ ...d, preferLocation: e.target.checked })}
        />{" "}
        Allow another location
      </label>
    </>
  );
}
function allowedModes(model: Model, d: GeographicIntent): Mode[] {
  const modes: Mode[] = ["anywhere", "at", "near", "within"];
  if (d.placement.kind === "existing") modes.unshift("existing");
  if (["range", "valley", "volcanicBelt", "river"].includes(d.outcome)) modes.push("along");
  if (model.open !== "landmass-topology") modes.push("inside");
  modes.push("between");
  if (model.scale !== "local" && model.open !== "landmass-topology") modes.push("newIsland");
  return modes;
}
function references(model: Model, d: GeographicIntent, mode: Mode) {
  const all = Object.keys(outcomes) as InstructionOwner[];
  const owners = all.slice(0, all.indexOf(model.open) + 1);
  const items = new Map(
    model.stage.features
      .filter((f) => (owners as string[]).includes(f.owner))
      .filter((f) => mode !== "inside" || ["Polygon", "MultiPolygon"].includes(f.geometry.type))
      .map((f) => [f.id, model.names.get(f.id) ?? f.kind + " " + f.id.slice(0, 6)])
  );
  for (const row of model.stage.instructions ?? [])
    if (
      owners.some((key) => outcomes[key].includes(row.instruction.outcome)) &&
      (mode !== "inside" ||
        ["island", "shield", "volcanicBelt", "plateau"].includes(row.instruction.outcome) ||
        (row.instruction.placement.kind === "within" &&
          ["highland", "lowland"].includes(row.instruction.outcome)))
    )
      items.set(row.instruction.id, row.instruction.name);
  items.delete(d.id);
  return items;
}
function PlacementFields({
  model,
  d,
  state,
  update,
  mode,
}: {
  model: Model;
  d: GeographicIntent;
  state: FormState;
  update(s: FormState): void;
  mode(m: Mode): void;
}) {
  const choose = (key: "first" | "second") => (
    <label>
      {key === "first" ? "Reference feature" : "Second feature"}{" "}
      <select value={state[key]} onChange={(e) => update({ ...state, [key]: e.target.value })}>
        <option value="">Choose a feature</option>
        {[...references(model, d, state.mode)].map(([id, label]) => (
          <option key={id} value={id}>
            {label}
          </option>
        ))}
      </select>
    </label>
  );
  return (
    <>
      <label>
        Placement{" "}
        <select value={state.mode} onChange={(e) => mode(e.target.value as Mode)}>
          {allowedModes(model, d).map((m) => (
            <option key={m} value={m}>
              {labels[m]}
            </option>
          ))}
        </select>
      </label>
      {directions[state.mode] && <p className="hint">{directions[state.mode]}</p>}
      {state.mode === "near" && (
        <label>
          Search radius (m){" "}
          <input
            type="number"
            min="1"
            value={state.radius || ""}
            onChange={(e) => update({ ...state, radius: e.target.valueAsNumber })}
          />
        </label>
      )}
      {["inside", "between"].includes(state.mode) && choose("first")}
      {state.mode === "between" && choose("second")}
    </>
  );
}
