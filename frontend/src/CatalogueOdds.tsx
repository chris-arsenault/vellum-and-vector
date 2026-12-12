import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { CatalogueInputs, CatalogueListing, CatalogueReader, JsonValue } from "@atlas/map";
import { InputFields } from "./CatalogueInputs";
import { about, defsOf, label, number, type Schema } from "./catalogueSchema";

/** The odds a weighed catalogue gives for inputs a reader sets, for each of its inputs. */
export function CatalogueOdds({
  listing,
  reader,
  follow,
}: {
  listing: CatalogueListing;
  reader: CatalogueReader;
  follow(item: string): void;
}) {
  const [chosen, setChosen] = useState(0);
  const inputs = listing.weighedBy[Math.min(chosen, listing.weighedBy.length - 1)];
  if (!inputs) return null;
  return (
    <section className="catalogue-odds" aria-label="Odds">
      <h2>Odds</h2>
      {listing.weighedBy.length > 1 && (
        <div className="catalogue-tabs" role="tablist">
          {listing.weighedBy.map((entry, at) => (
            <button
              key={entry.id}
              role="tab"
              className="quiet"
              aria-selected={at === chosen}
              onClick={() => setChosen(at)}
            >
              {label(entry.id)}
            </button>
          ))}
        </div>
      )}
      <Weighing key={`${listing.id}/${inputs.id}`} {...{ listing, inputs, reader, follow }} />
    </section>
  );
}

function Weighing({
  listing,
  inputs,
  reader,
  follow,
}: {
  listing: CatalogueListing;
  inputs: CatalogueInputs;
  reader: CatalogueReader;
  follow(item: string): void;
}) {
  const [values, setValues] = useState<JsonValue>(inputs.typical);
  const odds = useQuery({
    queryKey: ["catalogue-odds", listing.id, inputs.id, values],
    queryFn: ({ signal }) =>
      reader.odds({ catalogue: listing.id, inputs: inputs.id, values }, { signal }),
    placeholderData: (previous) => previous,
  });
  const schema = inputs.schema as Schema;
  return (
    <div className="catalogue-weighing">
      <form onSubmit={(event) => event.preventDefault()}>
        {about(schema) && <p>{about(schema)}</p>}
        <InputFields value={values} schema={schema} defs={defsOf(schema)} onChange={setValues} />
        <button type="button" className="quiet" onClick={() => setValues(inputs.typical)}>
          Typical case
        </button>
      </form>
      {odds.error && <p className="catalogue-error">{String(odds.error)}</p>}
      <ol className="catalogue-shares">
        {(odds.data ?? []).map((entry) => {
          const item = listing.items.find((candidate) => candidate.id === entry.id);
          const name = (item?.facts as { name?: string } | undefined)?.name ?? entry.id;
          return (
            <li key={entry.id} title={`weight ${number(entry.weight)}`}>
              <button className="catalogue-link" onClick={() => follow(entry.id)}>
                {name}
              </button>
              <meter className="catalogue-bar" min={0} max={1} value={entry.share} />
              <span className="catalogue-number">{(entry.share * 100).toFixed(1)}%</span>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
