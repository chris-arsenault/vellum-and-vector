import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import type { GeneratorVersion, GeologyControls, GeologyStart, MapEditing } from "@atlas/map";
import { Brand } from "./Brand";
import { ErrorMessage } from "./ErrorMessage";
import { StepFields } from "./GeologyFields";
import { stepAbout, stepTitle, stepsOf, type GeologyScale } from "./geologySteps";
import { MapDimensions, WizardForm } from "./WizardForm";
import { hexSizes } from "./realScale";
import { SamplingFields, WorldGeographyFields } from "./WorldGeographyFields";
import type { AdaptiveMultiplier, Geography, HexSize, Quality } from "@atlas/map";
import { NumberField } from "./WorkflowFields";

interface Props {
  start: GeologyStart;
  name: string;
  editing: MapEditing;
  generate(start: GeologyStart, name: string): Promise<void>;
  cancel(): void;
}
function levelSettings(level: string, hexSize: HexSize): GeologyStart["local"] {
  if (level === "city") return { kind: "city" };
  if (level === "street") return { kind: "street", hexSize };
}
function chooseLevel(start: GeologyStart) {
  return start.selection && start.generatorVersion !== 3 && !start.local;
}
export function GenerationWizard(props: Props) {
  const [level, setLevel] = useState(props.start.local?.kind ?? "region");
  const [hexSize, setHexSize] = useState<HexSize>("3m");
  const local = props.start.local ?? levelSettings(level, hexSize);
  const defaults = useQuery({
    queryKey: ["geology-controls", local?.kind ?? "continental"],
    queryFn: () => props.editing.geology({ action: "defaults", local }),
    staleTime: Infinity,
  });
  const chooser = chooseLevel(props.start) && (
    <>
      <label>
        Map level
        <select value={level} onChange={(e) => setLevel(e.target.value)}>
          <option value="region">Region</option>
          <option value="city">City</option>
          <option value="street">Street</option>
        </select>
      </label>
      {level === "street" && (
        <label>
          Hex size
          <select value={hexSize} onChange={(e) => setHexSize(e.target.value as HexSize)}>
            {hexSizes.map((h) => (
              <option key={h.value} value={h.value}>
                {h.metres} m
              </option>
            ))}
          </select>
        </label>
      )}
    </>
  );
  return (
    <main className="setup-page">
      <header className="setup-page-header">
        <Brand />
        <h1>{props.start.selection ? "Refine map" : "New world"}</h1>
      </header>
      <MapForm
        {...props}
        local={local}
        chooser={chooser}
        defaults={defaults.data}
        defaultsError={defaults.error}
      />
    </main>
  );
}
type FormProps = Props & {
  local: GeologyStart["local"];
  chooser: React.ReactNode;
  defaults?: GeologyControls;
  defaultsError: unknown;
};
function useGenerator(start: GeologyStart, editing: MapEditing) {
  const creating = !start.selection && !start.map && !start.adopt;
  const [version, select] = useState<GeneratorVersion>(start.generatorVersion ?? 3);
  const engines = useQuery({
    queryKey: ["generators"],
    queryFn: () => editing.geology({ action: "generators" }),
    enabled: creating,
    staleTime: Infinity,
  });
  const options = engines.data ?? [];
  const selected = options.find((engine) => engine.version === version);
  return {
    creating,
    start: creating ? { ...start, generatorVersion: version } : start,
    options,
    selected,
    reason: creating ? selected?.unavailableReason : null,
    error: engines.error,
    ready: !creating || (!!selected && !selected.unavailableReason),
    change(value: string) {
      const option = options.find((engine) => String(engine.version) === value);
      if (option) select(option.version);
    },
  };
}

function useBrief(props: FormProps) {
  const generator = useGenerator(props.start, props.editing);
  const [name, setName] = useState(props.name);
  const [width, setWidth] = useState(6000),
    [height, setHeight] = useState(3000);
  const [quality, setQuality] = useState<Quality | undefined>(props.start.quality);
  const [adaptive, setAdaptive] = useState<AdaptiveMultiplier | undefined>(props.start.adaptive);
  const [geography, setGeography] = useState<Geography>(
    props.start.geography ?? { cylindrical: true, south: -70, north: 70, projection: "equalArea" }
  );
  const [seed, setSeed] = useState(props.start.seed);
  const [step, setStep] = useState("Map parameters");
  const [overrides, setOverrides] = useState<Record<string, GeologyControls>>({});
  const key = props.local?.kind ?? "continental";
  const controls = generator.ready ? (overrides[key] ?? props.defaults) : undefined;
  const world = !props.start.selection && !props.start.adopt;
  const generate = useMutation({
    mutationFn: () =>
      props.generate(
        {
          ...generator.start,
          seed,
          local: props.local,
          controls: !world && generator.start.generatorVersion === 3 ? overrides[key] : controls,
          quality,
          adaptive,
          ...(world && { geography }),
          ...(world && { frame: [0, 0, width * 1000, height * 1000] }),
        },
        name.trim()
      ),
  });
  return {
    name,
    setName,
    generator,
    quality,
    setQuality,
    adaptive,
    setAdaptive,
    geography,
    setGeography,
    width,
    setWidth,
    height,
    setHeight,
    seed,
    setSeed,
    step,
    setStep,
    controls,
    world,
    generate,
    update: (v: GeologyControls) => setOverrides({ ...overrides, [key]: v }),
  };
}
type Brief = ReturnType<typeof useBrief>;
function MapParameters({ brief, chooser }: { brief: Brief; chooser: React.ReactNode }) {
  const { name, setName, width, setWidth, height, setHeight, seed, setSeed, world } = brief;
  return (
    <div className="setup-world-grid">
      <label>
        Map name
        <input required value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      {chooser}
      {brief.generator.creating && (
        <label>
          Generator
          <select
            value={brief.generator.selected?.version}
            onChange={(e) => brief.generator.change(e.target.value)}
          >
            {brief.generator.options.map((engine) => (
              <option key={engine.version} value={engine.version}>
                {engine.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {world && (
        <MapDimensions
          width={width}
          height={height}
          change={(key, km) => (key === "width" ? setWidth : setHeight)(km)}
        />
      )}
      {(world || brief.generator.start.generatorVersion !== 3) && (
        <NumberField
          label="Generation seed"
          fieldKey="world.seed"
          optional
          step={1}
          min={-2147483648}
          max={2147483647}
          value={seed}
          change={setSeed}
        />
      )}
    </div>
  );
}
function StepRail({
  step,
  setStep,
  ready,
}: {
  step: string;
  setStep(value: string): void;
  ready: boolean;
}) {
  return (
    <nav className="setup-rail" aria-label="Generation steps">
      <ol>
        {steps.map((s, i) => (
          <li key={s}>
            <button
              type="button"
              disabled={i > 0 && !ready}
              aria-current={step === s ? "step" : undefined}
              onClick={() => setStep(s)}
            >
              <span className="setup-stage-number">{i + 1}</span>
              {s}
            </button>
          </li>
        ))}
      </ol>
    </nav>
  );
}
const steps = ["Map parameters", "Geology"];
function canSubmit(brief: Brief) {
  return !brief.generate.isPending && !!brief.controls && !!brief.name.trim();
}

function MapForm(props: FormProps) {
  const brief = useBrief(props);
  const { name, width, height, step, setStep, controls, world, generate, update } = brief;
  const canGenerate = canSubmit(brief);
  return (
    <WizardForm
      onSubmit={(e) => {
        e.preventDefault();
        if (canGenerate) generate.mutate();
      }}
      rail={<StepRail ready={brief.generator.ready} step={step} setStep={setStep} />}
      content={
        <section className="setup-content">
          <header className="stage-heading">
            <h2>{step}</h2>
          </header>
          <div hidden={step !== steps[0]} onInvalidCapture={() => setStep(steps[0])}>
            <MapParameters brief={brief} chooser={props.chooser} />
            {world && <WorldGeographyFields value={brief.geography} change={brief.setGeography} />}
            {brief.generator.ready && (
              <SamplingFields
                editing={props.editing}
                start={brief.generator.start}
                local={props.local}
                width={width}
                height={height}
                quality={brief.quality}
                adaptive={brief.adaptive}
                change={brief.setQuality}
                changeAdaptive={brief.setAdaptive}
              />
            )}
          </div>
          <div hidden={step !== steps[1]} onInvalidCapture={() => setStep(steps[1])}>
            {controls && (
              <SetupControls controls={controls} scale={setupScale(props)} update={update} />
            )}
          </div>
          <ErrorMessage error={brief.generator.error ?? props.defaultsError ?? generate.error} />
        </section>
      }
      summary={
        <aside className="setup-summary" aria-label="Setup summary">
          <h3>{name}</h3>
          {brief.generator.reason && <p role="status">{brief.generator.reason}</p>}
          <p>{world ? `${width} × ${height} km` : "Captured map extent"}</p>
          <p>{props.local ? "Local geology" : "Continental geology"}</p>
        </aside>
      }
      actions={
        <footer className="setup-actions">
          <button type="button" disabled={generate.isPending} onClick={props.cancel}>
            Cancel setup
          </button>
          <button className="primary" disabled={!canGenerate}>
            {generate.isPending ? "Generating…" : "Generate"}
          </button>
        </footer>
      }
    />
  );
}
/** A refined selection keeps its parent's land; a local map also keeps its rock. */
function setupScale(props: FormProps): GeologyScale {
  if (props.local) return "local";
  return props.start.selection ? "region" : "world";
}
function SetupControls(props: {
  controls: GeologyControls;
  scale: GeologyScale;
  update(value: GeologyControls): void;
}) {
  return stepsOf(props.scale).map((step) => (
    <fieldset key={step}>
      <legend>{stepTitle(step)}</legend>
      <p className="setup-geology-about">{stepAbout[step]}</p>
      <StepFields step={step} {...props} />
    </fieldset>
  ));
}
