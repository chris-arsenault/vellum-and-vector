import type { FormEventHandler, ReactNode } from "react";
import { NumberField } from "./WorkflowFields";
import "./generationWizard.css";

export function MapDimensions(props: {
  width: number;
  height: number;
  readOnly?: boolean;
  change(key: "width" | "height", km: number): void;
}) {
  return (["width", "height"] as const).map((key) => (
    <NumberField
      key={key}
      label={key === "width" ? "Width" : "Height"}
      unit="km"
      fieldKey={"world." + key}
      min={Number.MIN_VALUE}
      step="any"
      value={props[key]}
      readOnly={props.readOnly}
      change={(km) => props.change(key, km)}
    />
  ));
}

export function WizardForm(props: {
  onSubmit: FormEventHandler<HTMLFormElement>;
  rail: ReactNode;
  content: ReactNode;
  summary: ReactNode;
  actions: ReactNode;
}) {
  return (
    <section className="generation-wizard setup-workspace" aria-label="Generation wizard">
      <form className="setup-form" onSubmit={props.onSubmit}>
        <div className="setup-body">
          {props.rail}
          {props.content}
          {props.summary}
        </div>
        {props.actions}
      </form>
    </section>
  );
}
