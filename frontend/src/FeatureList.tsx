import { useEffect, useMemo, useRef, type ReactNode } from "react";
import type { GeologyFeature } from "@atlas/map";

interface Props {
  /** The open step's or process's features, outlined on the map. */
  features: GeologyFeature[];
  names: Map<string, string>;
  selected: GeologyFeature | undefined;
  select(id: string): void;
  plural: string;
  /** What can be done to the chosen feature. */
  children?: ReactNode;
}
/** The features a step or process made, chosen here or by clicking them on the map. */
export function FeatureList({ features, names, selected, select, plural, children }: Props) {
  const chosen = useRef<HTMLButtonElement>(null);
  const chosenId = selected?.id;
  // Read down the list by kind: Caldera 1, Caldera 2, Range 1.
  const listed = useMemo(() => {
    const name = (id: string) => names.get(id) ?? "";
    return [...features].sort((a, b) =>
      name(a.id).localeCompare(name(b.id), "en", { numeric: true })
    );
  }, [features, names]);
  // A feature picked on the map may sit outside the visible part of the list. Current
  // browsers return a promise from scrolling, which an effect must not hand back.
  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [chosenId]);
  return (
    <div className="geology-group">
      <h4>
        {plural} <span>{features.length}</span>
      </h4>
      {features.length ? (
        <p className="hint">Choose one here or click it on the map.</p>
      ) : (
        <p className="hint">This step made none on this map.</p>
      )}
      <ul className="geology-shapes">
        {listed.map((feature) => (
          <li key={feature.id}>
            <button
              type="button"
              ref={feature.id === chosenId ? chosen : undefined}
              aria-pressed={feature.id === chosenId}
              onClick={() => select(feature.id)}
            >
              {names.get(feature.id)}
              {feature.pinned && <small>kept</small>}
            </button>
          </li>
        ))}
      </ul>
      {selected && children}
    </div>
  );
}
