import { useState } from "react";
import { useMutation, useQuery } from "@tanstack/react-query";
import type { GeologyControls, GeologyStart, MapEditing } from "@atlas/map";
import { Brand } from "./Brand";
import { ErrorMessage } from "./ErrorMessage";
import { StepFields } from "./GeologyFields";
import { stepAbout, stepTitle, stepsOf, type GeologyScale } from "./geologySteps";
import { MapDimensions, WizardForm } from "./WizardForm";
import { hexSizes } from "./realScale";
import type { HexSize } from "@atlas/context";
import { SamplingFields, WorldGeographyFields } from "./WorldGeographyFields";
import type { AdaptiveMultiplier, Geography, Quality } from "@atlas/map";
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
export function GenerationWizard(props: Props) {
  const [level, setLevel] = useState(props.start.local?.kind ?? "region");
  const [hexSize, setHexSize] = useState<HexSize>("3m");
  const local = props.start.local ?? levelSettings(level, hexSize);
  const defaults = useQuery({
    queryKey: ["geology-controls", local?.kind ?? "continental"],
    queryFn: () => props.editing.geology({ action: "defaults", local }),
    staleTime: Infinity,
  });
  const chooser = props.start.selection && !props.start.local && (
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
function useBrief(props: FormProps) {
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
  const controls = overrides[key] ?? props.defaults;
  const world = !props.start.selection && !props.start.adopt;
  const generate = useMutation({
    mutationFn: () =>
      props.generate(
        {
          ...props.start,
          seed,
          local: props.local,
          controls,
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
      {world && (
        <MapDimensions
          width={width}
          height={height}
          change={(key, km) => (key === "width" ? setWidth : setHeight)(km)}
        />
      )}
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
    </div>
  );
}
function StepRail({ step, setStep }: { step: string; setStep(value: string): void }) {
  return (
    <nav className="setup-rail" aria-label="Generation steps">
      <ol>
        {steps.map((s, i) => (
          <li key={s}>
            <button
              type="button"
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
function MapForm(props: FormProps) {
  const brief = useBrief(props);
  const { name, width, height, step, setStep, controls, world, generate, update } = brief;
  return (
    <WizardForm
      onSubmit={(e) => {
        e.preventDefault();
        if (!generate.isPending && controls && name.trim()) generate.mutate();
      }}
      rail={<StepRail step={step} setStep={setStep} />}
      content={
        <section className="setup-content">
          <header className="stage-heading">
            <h2>{step}</h2>
          </header>
          <div hidden={step !== steps[0]} onInvalidCapture={() => setStep(steps[0])}>
            <MapParameters brief={brief} chooser={props.chooser} />
            {world && <WorldGeographyFields value={brief.geography} change={brief.setGeography} />}
            <SamplingFields
              editing={props.editing}
              start={props.start}
              local={props.local}
              width={width}
              height={height}
              quality={brief.quality}
              adaptive={brief.adaptive}
              change={brief.setQuality}
              changeAdaptive={brief.setAdaptive}
            />
          </div>
          <div hidden={step !== steps[1]} onInvalidCapture={() => setStep(steps[1])}>
            {controls && (
              <SetupControls controls={controls} scale={setupScale(props)} update={update} />
            )}
          </div>
          <ErrorMessage error={props.defaultsError ?? generate.error} />
        </section>
      }
      summary={
        <aside className="setup-summary" aria-label="Setup summary">
          <h3>{name}</h3>
          <p>{world ? `${width} × ${height} km` : "Captured map extent"}</p>
          <p>{props.local ? "Local geology" : "Continental geology"}</p>
        </aside>
      }
      actions={
        <footer className="setup-actions">
          <button type="button" disabled={generate.isPending} onClick={props.cancel}>
            Cancel setup
          </button>
          <button className="primary" disabled={!name.trim() || !controls || generate.isPending}>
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
