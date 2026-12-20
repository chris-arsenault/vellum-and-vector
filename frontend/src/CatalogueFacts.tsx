import type { CatalogueListing, JsonValue } from "@atlas/map";
import {
  about,
  branchFor,
  fieldOf,
  idOf,
  label,
  namedFor,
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
  const { schema: target } = branchFor(schema, facts, ctx.defs);
  return <Fields entries={shown} schema={target} ctx={ctx} />;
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
  const named = namedFor(schema, ctx.defs, ctx.keys);
  return (
    <dl className="catalogue-fields">
      {entries.map(([field, value]) => {
        const property = fieldOf(schema, field);
        // A field without a meaning of its own has the meaning of what it holds.
        const meaning = about(property) ?? about(recordFor(property, value, ctx.defs));
        return (
          <div key={field} className="catalogue-field">
            <dt title={meaning}>
              {named ? <Reference listing={named} id={field} ctx={ctx} /> : label(field)}
            </dt>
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

/** The schema of a value that is itself a record. */
function recordFor(schema: Schema, value: JsonValue, defs: Defs): Schema | undefined {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return undefined;
  return branchFor(schema, value, defs).schema;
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
  const choices = options(schema, defs);
  if (choices.length === 0) return <span>{value}</span>;
  const meaning = choices.find((option) => option.value === value)?.about;
  return <span title={meaning}>{label(value)}</span>;
}

function List({ values, schema, ctx }: { values: JsonValue[]; schema: Schema; ctx: FactContext }) {
  if (values.length === 0) return <span className="catalogue-quiet">none</span>;
  const items = (schema.items ?? {}) as Schema;
  if (values.length > 1 && values.every(isMeasured)) {
    return <Measures records={values} schema={branchFor(items, values[0], ctx.defs).schema} />;
  }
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

type Measured = Record<string, number>;

function isMeasured(value: JsonValue): value is Measured {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return false;
  const held = Object.values(value);
  return held.length > 0 && held.every((entry) => typeof entry === "number");
}

/** Records of numbers alone, such as a trait over a range of sizes: a row to each field. */
function Measures({ records, schema }: { records: Measured[]; schema: Schema }) {
  const fields = [...new Set(records.flatMap((record) => Object.keys(record)))];
  return (
    <div className="catalogue-measures">
      <table>
        <tbody>
          {fields.map((field) => (
            <tr key={field}>
              <th scope="row" title={about(fieldOf(schema, field))}>
                {label(field)}
              </th>
              {records.map((record, at) => (
                <td key={at} className="catalogue-number">
                  {field in record && number(record[field])}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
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
  if (entries.length === 0) return <span className="catalogue-quiet">none</span>;
  const properties = (schema.properties ?? {}) as Record<string, Schema>;
  // A variant holding data is the one field of a closed object (serde's external tag).
  if (schema.additionalProperties === false && Object.keys(properties).length === 1) {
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
