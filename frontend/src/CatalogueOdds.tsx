import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type {
  CatalogueInputs,
  CatalogueListing,
  CatalogueReader,
  ItemOdds,
  JsonValue,
} from "@atlas/map";
import { InputFields } from "./CatalogueInputs";
import { about, branchFor, defsOf, label, number, type Schema } from "./catalogueSchema";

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
  const defs = defsOf(schema);
  const meaning = about(branchFor(schema, inputs.typical, defs).schema);
  return (
    <div className="catalogue-weighing">
      <form onSubmit={(event) => event.preventDefault()}>
        {meaning && <p className="catalogue-weighing-about">{meaning}</p>}
        <InputFields value={values} schema={schema} defs={defs} onChange={setValues} />
        <button type="button" className="quiet" onClick={() => setValues(inputs.typical)}>
          Reset to typical
        </button>
      </form>
      <div className="catalogue-result">
        {odds.error && <p className="catalogue-error">{String(odds.error)}</p>}
        <Shares odds={odds.data ?? []} listing={listing} follow={follow} />
      </div>
    </div>
  );
}

/** Each item's share of the draw, in catalogue order so a changed input moves bars in place. */
function Shares({
  odds,
  listing,
  follow,
}: {
  odds: ItemOdds[];
  listing: CatalogueListing;
  follow(item: string): void;
}) {
  const lead = Math.max(0, ...odds.map((entry) => entry.share));
  return (
    <ol className="catalogue-shares">
      {odds.map((entry) => {
        const item = listing.items.find((candidate) => candidate.id === entry.id);
        const name = (item?.facts as { name?: string } | undefined)?.name ?? entry.id;
        const leads = lead > 0 && entry.share === lead;
        return (
          <li
            key={entry.id}
            className={leads ? "catalogue-lead" : undefined}
            title={`weight ${number(entry.weight)}`}
          >
            <button className="catalogue-link" onClick={() => follow(entry.id)}>
              {name}
            </button>
            <svg
              className="catalogue-bar"
              viewBox="0 0 100 4"
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              <rect className="catalogue-bar-track" width={100} height={4} />
              <rect className="catalogue-bar-fill" width={entry.share * 100} height={4} />
            </svg>
            <span className="catalogue-number">{(entry.share * 100).toFixed(1)}%</span>
          </li>
        );
      })}
    </ol>
  );
}
