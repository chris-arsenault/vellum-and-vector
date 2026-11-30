import { useEffect, useMemo, useRef, useState } from "react";
import type { GeologyChange, GeologyPreview, GeologyProduct, MapEditing, MapRef } from "@atlas/map";
import { ErrorMessage } from "./ErrorMessage";
import { GeologyMap } from "./GeologyMap";
import { heightRange } from "./localRelief";
import { geologyProductNames as owners } from "@atlas/map";
import { ProductControls, FeatureEdits } from "./GeologyControls";
import type { PublishedMapEngine } from "./publishedMapEngine";
import "./geologyStage.css";

interface Props {
  editing: MapEditing;
  reference: MapRef;
  visible: boolean;
  engine: PublishedMapEngine | null;
  name: string;
  close(): void;
  finish(): void;
  open(reference: MapRef): void | Promise<void>;
}
function useCandidates({ editing, reference, open }: Props) {
  const [choices, setChoices] = useState<GeologyPreview[]>([]);
  const [index, select] = useState(0),
    [busy, setBusy] = useState(true),
    [error, setError] = useState<unknown>(null);
  const held = useRef<Set<string> | null>(null);
  useEffect(() => {
    const ids = new Set<string>();
    held.current = ids;
    void editing
      .geology({ action: "start", map: reference, viewer: true })
      .then((p) => {
        if (held.current !== ids) {
          void editing.geology({ action: "discard", candidates: [p.candidate] }).catch(() => {});
          return;
        }
        ids.add(p.candidate);
        setChoices([p]);
        select(0);
        setBusy(false);
      })
      .catch((e: unknown) => {
        if (held.current === ids) {
          setError(e);
          setBusy(false);
        }
      });
    return () => {
      held.current = null;
      const candidates = [...ids];
      if (candidates.length)
        void editing.geology({ action: "discard", candidates }).catch(() => {});
    };
  }, [editing, reference]);
  const current = choices[index];
  const vary = async (change: GeologyChange | string) => {
    const ids = held.current;
    if (!ids) return;
    setBusy(true);
    setError(null);
    try {
      const p = await editing.geology(
        typeof change === "string"
          ? { action: "earlier", candidate: current.candidate, checkpoint: change }
          : { action: "vary", candidate: current.candidate, change }
      );
      if (held.current !== ids) {
        await editing.geology({ action: "discard", candidates: [p.candidate] });
        return;
      }
      ids.add(p.candidate);
      setChoices([...choices, p]);
      select(choices.length);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const accept = async (name: string) => {
    const ids = held.current;
    setBusy(true);
    setError(null);
    try {
      const ref = await editing.geology({ action: "accept", candidate: current.candidate, name });
      if (ids === held.current) await open(ref);
    } catch (e) {
      setError(e);
      setBusy(false);
    }
  };
  return { choices, current, index, select, busy, error, vary, accept };
}
function useStage(props: Props) {
  const { choices, current, index, select, busy, error, vary, accept } = useCandidates(props);
  const [owner, setOwner] = useState<GeologyProduct>("elevation"),
    [feature, setFeature] = useState("");
  const [points, setPoints] = useState<[number, number][]>([]),
    [compare, setCompare] = useState<number | "">("");
  const [name, setName] = useState(props.name);
  const published = index === 0 && name.trim() === props.name;
  const [comparing, setComparing] = useState(false);
  const change = (action: GeologyChange | string) => {
    setComparing(false);
    setPoints([]);
    void vary(action);
  };
  const features = current?.features.filter((f) => f.owner === owner) ?? [];
  const selected = features.find((f) => f.id === feature) ?? features[0];
  const choose = (i: number) => {
    setComparing(false);
    select(i);
    setPoints([]);
  };
  const options = choices.map((p, i) => (
    <option key={p.candidate} value={i}>
      {i === 0 ? "Published map" : `Candidate ${i}`}
    </option>
  ));
  return {
    choices,
    current,
    index,
    busy,
    error,
    accept: () => (published ? props.finish() : accept(name.trim())),
    published,
    comparing,
    setComparing,
    owner,
    setOwner,
    feature,
    setFeature,
    points,
    setPoints,
    compare,
    setCompare,
    name,
    setName,
    change,
    features,
    selected,
    choose,
    options,
  };
}
type StageModel = ReturnType<typeof useStage>;
function isLocalTerrain(preview: GeologyPreview) {
  return preview.lineage.some((r) => r.origin.strategy === "local-terrain");
}
function productOptions(preview: GeologyPreview) {
  const local = isLocalTerrain(preview);
  return Object.entries(owners).filter(
    ([k]) => !local || k === "landform-definitions" || k === "elevation"
  );
}
function comparisonRange(current: GeologyPreview, other?: GeologyPreview) {
  if (!isLocalTerrain(current)) return undefined;
  return heightRange(other ? [current, other] : [current]);
}
function RangeCaption({ range }: { range: ReturnType<typeof comparisonRange> }) {
  return (
    range && (
      <small>
        Elevation {range[0].toFixed(1)}–{range[1].toFixed(1)} m · dark low, light high
      </small>
    )
  );
}
function CandidateMaps({ model, engine }: { model: StageModel; engine: Props["engine"] }) {
  const { choices, current, index, owner, points, setPoints, compare, selected, choose, options } =
    model;
  const other = compare === "" ? undefined : choices[compare];
  const alternative = model.comparing ? other : undefined;
  const shown = alternative ?? current;
  const range = useMemo(() => comparisonRange(current, other), [current, other]);
  return (
    <div className="geology-map-column">
      <label>
        Candidate
        <select value={index} onChange={(e) => choose(Number(e.target.value))}>
          {options}
        </select>
      </label>
      <GeologyMap
        range={range}
        engine={engine}
        terrain={compare !== "" || index !== 0}
        preview={shown}
        owner={owner}
        feature={selected?.id ?? ""}
        points={alternative ? undefined : points}
        pick={alternative || model.busy ? undefined : (p) => setPoints([...points, p])}
      />
      <RangeCaption range={range} />
      <Comparison model={model} />
    </div>
  );
}
function Comparison({ model }: { model: StageModel }) {
  const { compare, setCompare, options, comparing } = model;
  return (
    <>
      {" "}
      <label>
        Compare with
        <select
          value={compare}
          onChange={(e) => setCompare(e.target.value === "" ? "" : Number(e.target.value))}
        >
          <option value="">None</option>
          {options}
        </select>
      </label>
      {compare !== "" && (
        <button
          type="button"
          aria-pressed={comparing}
          onClick={() => model.setComparing(!comparing)}
        >
          {comparing ? "Show working candidate" : "Show comparison on map"}
        </button>
      )}
    </>
  );
}
function Revisions({ model }: { model: StageModel }) {
  const { current, change } = model;
  return (
    <details>
      <summary>Product revisions</summary>
      <p>
        {current.materialization.sharedTiles} of {current.materialization.tiles} preview tiles
        shared
      </p>
      <ul>
        {current.lineage.map(({ origin, id }) => (
          <li key={id}>
            {owners[origin.owner]} · {origin.strategy} · {id}
            <div>
              Producer {origin.producer} · Instructions {origin.instructions}
            </div>
            {origin.inputs.length > 0 && <div>Inputs {origin.inputs.join(", ")}</div>}
            {origin.base && <div>Previous revision {origin.base}</div>}
            {origin.cause && <div>Cause {origin.cause}</div>}
          </li>
        ))}
      </ul>
      {current.prior.map((id, i) => (
        <button key={id + i} onClick={() => change(id)}>
          Open earlier checkpoint {i + 1}
        </button>
      ))}
    </details>
  );
}
function EditingPanel({ model }: { model: StageModel }) {
  const { current, owner, setOwner, setPoints, change, selected, setFeature, features, points } =
    model;
  return (
    <div className="geology-edit-column">
      <label>
        Product
        <select
          value={owner}
          onChange={(e) => {
            setOwner(e.target.value as GeologyProduct);
            setPoints([]);
          }}
        >
          {productOptions(current).map(([k, v]) => (
            <option key={k} value={k}>
              {v}
            </option>
          ))}
        </select>
      </label>
      <button onClick={() => change({ kind: "reroll", owner })}>
        Reroll {owners[owner].toLowerCase()}
      </button>
      <ProductControls
        key={current.candidate + owner}
        controls={current.controls}
        owner={owner}
        change={change}
        regional={current.lineage.some((r) => r.origin.strategy === "regional-coast")}
      />
      {features.length > 0 && (
        <label>
          Feature
          <select
            value={selected?.id}
            onChange={(e) => {
              setFeature(e.target.value);
              setPoints([]);
            }}
          >
            {features.map((f, i) => (
              <option key={f.id} value={f.id}>
                {f.kind} {i + 1}
                {f.pinned ? " (pinned)" : ""}
              </option>
            ))}
          </select>
        </label>
      )}
      <FeatureEdits
        key={selected?.id ?? owner}
        anchorRadius={
          0.03 *
          Math.min(current.bounds[2] - current.bounds[0], current.bounds[3] - current.bounds[1])
        }
        groundHeight={Math.round(
          current.heights[
            Math.floor(current.height / 2) * current.width + Math.floor(current.width / 2)
          ]
        )}
        feature={selected}
        owner={owner}
        points={points}
        reset={() => setPoints([])}
        change={change}
      />
      <AcceptMap model={model} />
    </div>
  );
}
function AcceptMap({ model }: { model: StageModel }) {
  const { name, setName, accept } = model;
  const [seed, setSeed] = useState(model.current.seed);
  return (
    <>
      <label>
        Seed
        <input type="number" value={seed} onChange={(e) => setSeed(e.target.valueAsNumber)} />
      </label>
      <button
        disabled={!Number.isInteger(seed) || seed === model.current.seed}
        onClick={() => model.change({ kind: "seed", seed })}
      >
        Apply seed
      </button>
      <label>
        Map name
        <input value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <button className="primary" disabled={!name.trim()} onClick={() => void accept()}>
        {model.published ? "Finish geology" : "Accept candidate"}
      </button>
    </>
  );
}
export function GeologyStage(props: Props) {
  const model = useStage(props);
  const { busy, error, current } = model;
  if (!props.visible) return null;
  return (
    <aside className="map-drawer geology-stage" id="map-drawer" aria-label="Generation">
      <header className="drawer-heading">
        <h2>Generation</h2>
        <button aria-label="Close generation" onClick={props.close}>
          ×
        </button>
      </header>
      <div className="finished-panel-content">
        <ErrorMessage error={error} />
        {busy && <p role="status">Preparing geology…</p>}
        {current && (
          <fieldset disabled={busy} className="geology-workspace">
            <legend>{isLocalTerrain(current) ? "Local geology" : "Continental geology"}</legend>
            <CandidateMaps model={model} engine={props.engine} />
            <fieldset disabled={model.comparing && model.compare !== ""}>
              <EditingPanel model={model} />
            </fieldset>
            <Revisions model={model} />
          </fieldset>
        )}
      </div>
    </aside>
  );
}
