import { useEffect, useMemo, useRef, useState } from "react";
import type {
  GeologyChange,
  GeologyPreview,
  GeologyProduct,
  GeologyStart,
  MapEditing,
  MapRef,
} from "@atlas/map";
import { ErrorMessage } from "./ErrorMessage";
import { GeologyMap } from "./GeologyMap";
import { heightRange } from "./localRelief";
import { geologyProductNames as owners } from "@atlas/map";
import { ProductControls, FeatureEdits } from "./GeologyControls";
import "./geologyStage.css";

interface Props {
  editing: MapEditing;
  start: GeologyStart;
  name: string;
  close(): void;
  open(reference: MapRef): Promise<void>;
}
function useCandidates({ editing, start, open }: Props) {
  const [choices, setChoices] = useState<GeologyPreview[]>([]);
  const [index, select] = useState(0),
    [busy, setBusy] = useState(true),
    [error, setError] = useState<unknown>(null);
  const held = useRef<string[]>([]);
  useEffect(() => {
    let active = true;
    const candidatesToRelease = held.current;
    void editing
      .geology(start)
      .then((p) => {
        if (!active) {
          void editing.geology({ action: "discard", candidates: [p.candidate] }).catch(() => {});
          return;
        }
        held.current.push(p.candidate);
        setChoices([p]);
        select(0);
        setBusy(false);
      })
      .catch((e: unknown) => {
        if (active) {
          setError(e);
          setBusy(false);
        }
      });
    return () => {
      active = false;
      const candidates = candidatesToRelease.splice(0);
      if (candidates.length)
        void editing.geology({ action: "discard", candidates }).catch(() => {});
    };
  }, [editing, start]);
  const current = choices[index];
  const vary = async (change: GeologyChange | string) => {
    setBusy(true);
    setError(null);
    try {
      const p = await editing.geology(
        typeof change === "string"
          ? { action: "earlier", candidate: current.candidate, checkpoint: change }
          : { action: "vary", candidate: current.candidate, change }
      );
      held.current.push(p.candidate);
      setChoices([...choices, p]);
      select(choices.length);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const accept = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      const ref = await editing.geology({ action: "accept", candidate: current.candidate, name });
      await open(ref);
    } catch (e) {
      setError(e);
      setBusy(false);
    }
  };
  return { choices, current, index, select, busy, error, vary, accept };
}
function useStage(props: Props) {
  const { choices, current, index, select, busy, error, vary, accept } = useCandidates(props);
  const dialog = useRef<HTMLDialogElement>(null);
  const [owner, setOwner] = useState<GeologyProduct>("elevation"),
    [feature, setFeature] = useState("");
  const [points, setPoints] = useState<[number, number][]>([]),
    [compare, setCompare] = useState<number | "">("");
  const [name, setName] = useState(props.name);
  useEffect(() => {
    const d = dialog.current!;
    d.showModal();
    return () => d.close();
  }, []);
  const change = (action: GeologyChange | string) => {
    setPoints([]);
    void vary(action);
  };
  const features = current?.features.filter((f) => f.owner === owner) ?? [];
  const selected = features.find((f) => f.id === feature) ?? features[0];
  const choose = (i: number) => {
    select(i);
    setPoints([]);
  };
  const options = choices.map((p, i) => (
    <option key={p.candidate} value={i}>
      Candidate {i + 1}
    </option>
  ));
  return {
    choices,
    current,
    index,
    busy,
    error,
    accept,
    dialog,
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
function CandidateMaps({ model }: { model: StageModel }) {
  const {
    choices,
    current,
    index,
    owner,
    points,
    setPoints,
    compare,
    setCompare,
    selected,
    choose,
    options,
  } = model;
  const other = compare === "" ? undefined : choices[compare];
  const range = useMemo(
    () => (isLocalTerrain(current) ? heightRange(other ? [current, other] : [current]) : undefined),
    [current, other]
  );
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
        preview={current}
        owner={owner}
        feature={selected?.id ?? ""}
        points={points}
        pick={(p) => setPoints([...points, p])}
        label="Candidate geology map"
      />
      {range && (
        <small>
          Elevation {range[0].toFixed(1)}–{range[1].toFixed(1)} m · dark low, light high
        </small>
      )}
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
      {compare !== "" && choices[compare] && (
        <GeologyMap
          range={range}
          preview={choices[compare]}
          owner={owner}
          feature={selected?.id ?? ""}
          label="Comparison geology map"
        />
      )}
      <Revisions model={model} />
    </div>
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
      <button className="primary" disabled={!name.trim()} onClick={() => void accept(name)}>
        Accept candidate
      </button>
    </>
  );
}
export function GeologyStage(props: Props) {
  const [level, setLevel] = useState("region");
  const start = useMemo<GeologyStart>(() => {
    if (!props.start.selection || props.start.local || level === "region") return props.start;
    return {
      ...props.start,
      local: level === "city" ? { kind: "city" } : { kind: "street", hexSize: "3m" },
    };
  }, [props.start, level]);
  const scaleChoice = props.start.selection && !props.start.local && (
    <label>
      Geology level{" "}
      <select value={level} onChange={(e) => setLevel(e.target.value)}>
        <option value="region">Region</option>
        <option value="city">City</option>
        <option value="street">Street</option>
      </select>
    </label>
  );
  return <StageDialog key={level} {...props} start={start} scaleChoice={scaleChoice} />;
}
function StageDialog(props: Props & { scaleChoice: React.ReactNode }) {
  const model = useStage(props);
  const { dialog, busy, error, current } = model;
  const title =
    props.start.local || (current && isLocalTerrain(current))
      ? "Local geology"
      : "Continental geology";
  return (
    <dialog
      ref={dialog}
      className="geology-stage"
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        if (!busy) props.close();
      }}
    >
      <header>
        <h2>{title}</h2>
        {props.scaleChoice}
        <button disabled={busy} onClick={props.close}>
          Close
        </button>
      </header>
      <ErrorMessage error={error} />
      {busy && <p role="status">Preparing geology…</p>}
      {current && (
        <fieldset disabled={busy} className="geology-workspace">
          <CandidateMaps model={model} />
          <EditingPanel model={model} />
        </fieldset>
      )}
    </dialog>
  );
}
