// A form for the inputs a weighed catalogue is drawn against, built from their schema.
import type { JsonValue } from "@atlas/map";
import {
  about,
  branchFor,
  label,
  options,
  resolve,
  type Defs,
  type Schema,
} from "./catalogueSchema";

type Change = (value: JsonValue) => void;
interface FieldProps {
  field: string;
  value: JsonValue;
  schema: Schema;
  defs: Defs;
  onChange: Change;
}

/** Every field of an inputs record, each with its own control. */
export function InputFields({ value, schema, defs, onChange }: Omit<FieldProps, "field">) {
  const record = value as { [field: string]: JsonValue };
  const properties = (branchFor(schema, value, defs).schema.properties ?? {}) as Record<
    string,
    Schema
  >;
  return (
    <div className="catalogue-inputs">
      {Object.entries(properties).map(([field, property]) => (
        <InputField
          key={field}
          field={field}
          value={record[field] ?? null}
          schema={property}
          defs={defs}
          onChange={(next) => onChange({ ...record, [field]: next })}
        />
      ))}
    </div>
  );
}

function InputField(props: FieldProps) {
  const { field, schema, defs } = props;
  const meaning = about(schema);
  // An optional value is edited through what it holds when present; "none" clears it.
  // A choice of plain values keeps every choice, not only the one now chosen.
  const present = withoutNull(schema, defs);
  const target =
    options(present, defs).length > 1 ? present : branchFor(present, props.value, defs).schema;
  return (
    <label className="catalogue-input" title={meaning}>
      <span>{label(field)}</span>
      <Control {...props} schema={target} nullable={allowsNull(schema)} />
      {meaning && <small>{meaning}</small>}
    </label>
  );
}

function Control(props: FieldProps & { nullable: boolean }) {
  const { value, schema, defs, nullable, onChange } = props;
  const choices = options(schema, defs);
  if (choices.length > 0)
    return (
      <select
        value={value === null ? "" : String(value)}
        onChange={(event) => onChange(event.target.value === "" ? null : event.target.value)}
      >
        {nullable && <option value="">none</option>}
        {choices.map((choice) => (
          <option key={choice.value} value={choice.value} title={choice.about}>
            {label(choice.value)}
          </option>
        ))}
      </select>
    );
  if (schema.type === "boolean")
    return (
      <input
        type="checkbox"
        checked={value === true}
        onChange={(e) => onChange(e.target.checked)}
      />
    );
  if (schema.type === "array") return <ListControl {...props} />;
  if (schema.properties) return <InputFields {...props} />;
  return <NumberControl {...props} />;
}

function NumberControl({ value, nullable, onChange }: FieldProps & { nullable: boolean }) {
  return (
    <input
      type="number"
      step="any"
      value={typeof value === "number" ? value : ""}
      placeholder={nullable ? "none" : undefined}
      onChange={(event) => {
        const text = event.target.value;
        if (text === "") return onChange(nullable ? null : 0);
        const number = Number(text);
        if (Number.isFinite(number)) onChange(number);
      }}
    />
  );
}

/** A list of keys, or of keys each with a level: one control for every key it can hold. */
function ListControl({ value, schema, defs, onChange }: FieldProps) {
  const items = resolve((schema.items ?? {}) as Schema, defs).schema;
  const list = (Array.isArray(value) ? value : []) as JsonValue[];
  const keyed = items.properties as Record<string, Schema> | undefined;
  if (!keyed?.key) return <KeySet list={list} schema={items} defs={defs} onChange={onChange} />;
  const levelField = Object.keys(keyed).find((field) => field !== "key") ?? "level";
  const records = list as { key: string; [field: string]: JsonValue }[];
  return (
    <div className="catalogue-levels">
      {options(keyed.key, defs).map((option) => {
        const found = records.find((record) => record.key === option.value);
        return (
          <label key={option.value} title={option.about}>
            <span>{label(option.value)}</span>
            <input
              type="number"
              step="any"
              value={typeof found?.[levelField] === "number" ? (found[levelField] as number) : ""}
              placeholder="0"
              onChange={(event) => {
                const rest = records.filter((record) => record.key !== option.value);
                const number = Number(event.target.value);
                const keep = event.target.value !== "" && Number.isFinite(number);
                onChange(keep ? [...rest, { key: option.value, [levelField]: number }] : rest);
              }}
            />
          </label>
        );
      })}
    </div>
  );
}

function KeySet({
  list,
  schema,
  defs,
  onChange,
}: {
  list: JsonValue[];
  schema: Schema;
  defs: Defs;
  onChange: Change;
}) {
  return (
    <div className="catalogue-levels">
      {options(schema, defs).map((option) => (
        <label key={option.value} title={option.about}>
          <input
            type="checkbox"
            checked={list.includes(option.value)}
            onChange={(event) =>
              onChange(
                event.target.checked
                  ? [...list, option.value]
                  : list.filter((entry) => entry !== option.value)
              )
            }
          />
          <span>{label(option.value)}</span>
        </label>
      ))}
    </div>
  );
}

/** A schema with its null choice taken out, so an absent value still shows its control. */
function withoutNull(schema: Schema, defs: Defs): Schema {
  const outer = resolve(schema, defs).schema;
  const choices = (outer.anyOf ?? outer.oneOf) as Schema[] | undefined;
  const present = choices?.filter((choice) => choice.type !== "null");
  if (!present || present.length === choices?.length) return schema;
  return present.length === 1
    ? present[0]
    : ({ ...outer, anyOf: present, oneOf: undefined } as Schema);
}

function allowsNull(schema: Schema): boolean {
  const types = schema.type;
  if (Array.isArray(types)) return types.includes("null");
  const choices = (schema.anyOf ?? schema.oneOf) as Schema[] | undefined;
  return !!choices?.some((choice) => choice.type === "null");
}
