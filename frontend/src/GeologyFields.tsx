import { useId } from "react";
import type { GeologyControls, GeologyProduct } from "@atlas/map";
import {
  fieldText,
  fieldsOf,
  readField,
  sliderValue,
  storedValue,
  writeField,
  type GeologyScale,
  type StepField,
} from "./geologySteps";
import "./geologyFields.css";

interface Props {
  step: GeologyProduct;
  scale: GeologyScale;
  controls: GeologyControls;
  update(value: GeologyControls): void;
}
/** One step's settings as sliders that say what each end gives. */
export function StepFields({ step, scale, controls, update }: Props) {
  return (
    <div className="geology-fields">
      {fieldsOf(step, scale).map((field) => (
        <SliderField
          key={field.key}
          field={field}
          value={readField(controls, step, field.key)}
          change={(value) => update(writeField(controls, step, field.key, value))}
        />
      ))}
    </div>
  );
}
function SliderField(props: { field: StepField; value: number; change(value: number): void }) {
  const { field, value, change } = props;
  const id = useId();
  const shown = sliderValue(field, value);
  const text = fieldText(field, value);
  return (
    <div className="geology-field">
      <div className="geology-field-name">
        <label htmlFor={id}>{field.label}</label>
        <output htmlFor={id}>{text}</output>
      </div>
      <input
        id={id}
        type="range"
        min={Math.min(field.min, shown)}
        max={Math.max(field.max, shown)}
        step={field.step}
        value={shown}
        aria-valuetext={text}
        onChange={(event) => change(storedValue(field, event.target.valueAsNumber))}
      />
      {field.ends && (
        <div className="geology-field-ends" aria-hidden="true">
          <span>{field.ends[0]}</span>
          <span>{field.ends[1]}</span>
        </div>
      )}
    </div>
  );
}
