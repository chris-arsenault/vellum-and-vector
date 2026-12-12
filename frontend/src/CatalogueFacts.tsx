import type { CatalogueListing, JsonValue } from "@atlas/map";
import {
  about,
  branchFor,
  idOf,
  label,
  number,
  options,
  type Defs,
  type ItemRef,
  type Schema,
} from "./catalogueSchema";

/** What rendering a value needs besides the value and its schema. */
export interface FactContext {
  defs: Defs;
  keys: Map<string, CatalogueListing>;
  follow(target: ItemRef): void;
}
/** Fields every item holds, shown in its heading rather than among its facts. */
const HEADING = new Set(["key", "name", "about"]);

/** An item's own facts, each with its label, unit and meaning. */
export function CatalogueFacts({
  facts,
  schema,
  ctx,
}: {
  facts: JsonValue;
  schema: Schema;
  ctx: FactContext;
}) {
  const shown = Object.entries(facts as Record<string, JsonValue>).filter(
    ([field]) => !HEADING.has(field)
  );
  if (shown.length === 0) return <p className="catalogue-quiet">No further facts.</p>;
  return <Fields entries={shown} schema={schema} ctx={ctx} />;
}

function Fields({
  entries,
  schema,
  ctx,
}: {
  entries: [string, JsonValue][];
  schema: Schema;
  ctx: FactContext;
}) {
  const properties = (schema.properties ?? {}) as Record<string, Schema>;
  return (
    <dl className="catalogue-fields">
      {entries.map(([field, value]) => {
        const property = properties[field] ?? {};
        const meaning = about(property);
        return (
          <div key={field} className="catalogue-field">
            <dt title={meaning}>{label(field)}</dt>
            <dd>
              <Value value={value} schema={property} ctx={ctx} />
            </dd>
            {meaning && <dd className="catalogue-gloss">{meaning}</dd>}
          </div>
        );
      })}
    </dl>
  );
}

/** One value as its schema describes it: a reference links to its item. */
export function Value({
  value,
  schema,
  ctx,
}: {
  value: JsonValue;
  schema: Schema;
  ctx: FactContext;
}) {
  const { schema: target, name } = branchFor(schema, value, ctx.defs);
  const catalogue = name ? ctx.keys.get(name) : undefined;
  if (catalogue && value !== null)
    return <Reference listing={catalogue} id={idOf(value)} ctx={ctx} />;
  if (value === null) return <span className="catalogue-quiet">none</span>;
  if (Array.isArray(value)) return <List values={value} schema={target} ctx={ctx} />;
  if (typeof value === "object") return <Variant value={value} schema={target} ctx={ctx} />;
  return <Scalar value={value} schema={target} defs={ctx.defs} />;
}

function Scalar({
  value,
  schema,
  defs,
}: {
  value: string | number | boolean;
  schema: Schema;
  defs: Defs;
}) {
  if (typeof value === "number") return <span className="catalogue-number">{number(value)}</span>;
  if (typeof value === "boolean") return <span>{value ? "yes" : "no"}</span>;
  const meaning = options(schema, defs).find((option) => option.value === value)?.about;
  return <span title={meaning}>{label(value)}</span>;
}

function List({ values, schema, ctx }: { values: JsonValue[]; schema: Schema; ctx: FactContext }) {
  if (values.length === 0) return <span className="catalogue-quiet">none</span>;
  const items = (schema.items ?? {}) as Schema;
  return (
    <ul className="catalogue-list">
      {values.map((value, at) => (
        <li key={at}>
          <Value value={value} schema={items} ctx={ctx} />
        </li>
      ))}
    </ul>
  );
}

/** A record, or one variant of a choice: an object with one field named for it. */
function Variant({
  value,
  schema,
  ctx,
}: {
  value: { [field: string]: JsonValue };
  schema: Schema;
  ctx: FactContext;
}) {
  const entries = Object.entries(value);
  const properties = (schema.properties ?? {}) as Record<string, Schema>;
  // A variant holding data is the one field of a closed object (serde's external tag).
  if (entries.length === 1 && schema.additionalProperties === false) {
    const [variant, inner] = entries[0];
    const meaning = about(schema) ?? about(properties[variant]);
    return (
      <div className="catalogue-variant">
        <strong title={meaning}>{label(variant)}</strong>
        {meaning && <small>{meaning}</small>}
        <Value value={inner} schema={properties[variant] ?? {}} ctx={ctx} />
      </div>
    );
  }
  return <Fields entries={entries} schema={schema} ctx={ctx} />;
}

function Reference({
  listing,
  id,
  ctx,
}: {
  listing: CatalogueListing;
  id: string;
  ctx: FactContext;
}) {
  const item = listing.items.find((entry) => entry.id === id);
  const name = (item?.facts as { name?: string } | undefined)?.name ?? id;
  return (
    <button
      className="catalogue-link"
      title={`${listing.name}: ${name}`}
      onClick={() => ctx.follow({ catalogue: listing.id, item: id })}
    >
      {name}
    </button>
  );
}
