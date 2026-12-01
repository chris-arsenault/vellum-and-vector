import { useState, type FormEvent, type ReactNode } from "react";
import type { ProcessPanel } from "@atlas/map";
import type { GeologySession } from "./useGeologySession";

function label(key: string) {
  const words = key
    .replaceAll("_", " ")
    .replace(/([a-z])([A-Z])/g, "$1 $2")
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function hasNamedFields(value: unknown): value is Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  const keys = Object.keys(value);
  return keys.length > 0 && keys.every((key) => /^[a-z][a-z0-9_]*$/i.test(key));
}

function Field({ name, value }: { name: string; value: unknown }) {
  const caption = label(name.split(".").at(-1) ?? name);
  if (typeof value === "boolean") {
    return (
      <label>
        <span>
          <input name={name} type="checkbox" defaultChecked={value} /> {caption}
        </span>
      </label>
    );
  }
  if (typeof value === "number") {
    return (
      <label>
        {caption}
        <input name={name} type="number" step="any" defaultValue={value} required />
      </label>
    );
  }
  if (typeof value === "string") {
    return (
      <label>
        {caption}
        <input name={name} defaultValue={value} />
      </label>
    );
  }
  if (hasNamedFields(value)) {
    return (
      <fieldset>
        <legend>{caption}</legend>
        {Object.entries(value).map(([key, child]) => (
          <Field key={key} name={name + "." + key} value={child} />
        ))}
      </fieldset>
    );
  }
  return (
    <details>
      <summary>{caption}</summary>
      <label>
        {caption} (JSON)
        <textarea name={name} defaultValue={JSON.stringify(value, null, 2)} spellCheck={false} />
      </label>
    </details>
  );
}

function readField(form: FormData, key: string, value: unknown): unknown {
  const raw = String(form.get(key) ?? "");
  if (typeof value === "boolean") return form.has(key);
  if (typeof value === "string") return raw;
  if (typeof value === "number") return Number(raw);
  if (hasNamedFields(value)) {
    return Object.fromEntries(
      Object.entries(value).map(([name, child]) => [name, readField(form, key + "." + name, child)])
    );
  }
  try {
    return JSON.parse(raw) as unknown;
  } catch {
    throw new Error(`Check the JSON for ${label(key)}.`);
  }
}

export function ProcessControls({
  process,
  session,
  children,
}: {
  process: ProcessPanel;
  session: GeologySession;
  children?: ReactNode;
}) {
  const [error, setError] = useState("");
  const settings = Object.entries(process.controls);
  function apply(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    try {
      const controls = Object.fromEntries(
        settings.map(([key, value]) => [key, readField(data, key, value)])
      );
      setError("");
      void session.change({ kind: "processControls", owner: process.owner, controls });
    } catch (failure) {
      setError(String(failure));
    }
  }
  return (
    <details className="generation-process">
      <summary>{process.name}</summary>
      {process.notices.map((message, index) => (
        <p className="hint" key={index}>
          {message}
        </p>
      ))}
      <button
        type="button"
        disabled={session.busy}
        onClick={() => void session.change({ kind: "reroll", owner: process.owner })}
      >
        Reroll {process.name.toLowerCase()}
      </button>
      <form key={JSON.stringify(process.controls)} onSubmit={apply}>
        {settings.map(([key, value]) => (
          <Field key={key} name={key} value={value} />
        ))}
        {error && <p role="alert">{error}</p>}
        {settings.length > 0 && <button disabled={session.busy}>Apply settings</button>}
      </form>
      {children}
    </details>
  );
}
