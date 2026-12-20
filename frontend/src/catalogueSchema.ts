// Reading catalogue items through the JSON schema the engine publishes with each
// catalogue (ADR 0027): field meaning, units, and references between catalogues.
import type { CatalogueListing, JsonValue } from "@atlas/map";

export type Schema = { [field: string]: JsonValue | undefined };
export type Defs = Record<string, Schema>;
/** A schema with the name of the definition it was reached through, if any. */
export interface Resolved {
  schema: Schema;
  name?: string;
}
/** An item of a catalogue, as a reference names it. */
export interface ItemRef {
  catalogue: string;
  item: string;
}
/** An item that refers to another, and the field it refers through. */
export interface BackLink extends ItemRef {
  field: string;
}

export function defsOf(schema: JsonValue | Schema): Defs {
  return ((schema as Schema)?.$defs ?? {}) as Defs;
}

export function resolve(schema: Schema, defs: Defs): Resolved {
  const ref = schema.$ref;
  if (typeof ref !== "string") return { schema };
  const name = ref.replace("#/$defs/", "");
  return { schema: defs[name] ?? {}, name };
}

/** The branch of a choice of schemas that describes `value`. */
export function branchFor(schema: Schema, value: JsonValue, defs: Defs): Resolved {
  const outer = resolve(schema, defs);
  const choices = (outer.schema.anyOf ?? outer.schema.oneOf) as Schema[] | undefined;
  if (!choices) return outer;
  const resolved = choices.map((choice) => resolve(choice, defs));
  const branch =
    resolved.find((choice) => describes(choice.schema, value, defs)) ??
    resolved.find((choice) => choice.schema.type !== "null") ??
    resolved[0];
  // A choice of plain values (a key's variants) is named by its own definition.
  return { schema: branch.schema, name: branch.name ?? outer.name };
}

function typeOf(value: JsonValue): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value === "number" ? "number" : typeof value;
}
/** Whether a schema's declared types, if it declares any, admit the value. */
function typeAllows(schema: Schema, value: JsonValue): boolean {
  const types = schema.type === undefined ? [] : [schema.type].flat().map(String);
  const kind = typeOf(value);
  const typed = kind === "number" ? ["number", "integer"] : [kind];
  if (value === null) return types.includes("null");
  return types.length === 0 || types.some((type) => typed.includes(type));
}
function describes(schema: Schema, value: JsonValue, defs: Defs): boolean {
  if (!typeAllows(schema, value)) return false;
  if (value === null) return true;
  if (schema.const !== undefined) return schema.const === value;
  if (Array.isArray(schema.enum)) return schema.enum.includes(value);
  if (schema.anyOf || schema.oneOf)
    return describes(branchFor(schema, value, defs).schema, value, defs);
  if (typeof value === "object" && !Array.isArray(value)) {
    const properties = (schema.properties ?? {}) as Record<string, unknown>;
    return Object.keys(value).every((key) => key in properties);
  }
  return true;
}

/** The fixed values a schema allows, each with its description. */
export function options(schema: Schema, defs: Defs): { value: string; about?: string }[] {
  const target = resolve(schema, defs).schema;
  if (target.const !== undefined) return [{ value: String(target.const), about: about(target) }];
  if (Array.isArray(target.enum)) return target.enum.map((value) => ({ value: String(value) }));
  const choices = (target.oneOf ?? target.anyOf ?? []) as Schema[];
  return choices.flatMap((choice) => {
    const branch = resolve(choice, defs).schema;
    if (branch.const !== undefined) return [{ value: String(branch.const), about: about(branch) }];
    if (Array.isArray(branch.enum)) return branch.enum.map((value) => ({ value: String(value) }));
    return [];
  });
}

/** An item's id from its key value: tuples join their parts with colons. */
export function idOf(value: JsonValue): string {
  return Array.isArray(value) ? value.map(idOf).join(":") : String(value);
}

const UNITS: Record<string, string> = {
  m: "m",
  m2: "m²",
  km: "km",
  km2: "km²",
  mm: "mm",
  c: "°C",
  rad: "rad",
};
/** A field's label from its serialized name, with its unit: `heightM` → height (m). */
export function label(field: string): string {
  // A namespaced key ("trait.veil-discontinuity") reads by its last part.
  const words = (field.split(".").pop() ?? field)
    .replace(/[_-]/g, " ")
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .toLowerCase()
    .split(" ")
    .filter(Boolean);
  const unit = words.length > 1 ? UNITS[words[words.length - 1]] : undefined;
  const text = (unit ? words.slice(0, -1) : words).join(" ");
  return unit ? `${text} (${unit})` : text;
}

/** A number as a reader reads it: whole numbers grouped, fractions to four figures. */
export function number(value: number): string {
  if (Number.isInteger(value)) return value.toLocaleString("en");
  return value.toLocaleString("en", { maximumSignificantDigits: 4 });
}

/** A schema description as prose: Rust doc links and code marks become plain text. */
export function about(schema: Schema | undefined): string | undefined {
  const text = schema?.description;
  if (typeof text !== "string") return undefined;
  return text.replace(/\[`([^`\]]+)`\]/g, "$1").replace(/`([^`]+)`/g, "$1");
}

/** Catalogues by the name of the key type their items are named by. */
export function byKey(listings: CatalogueListing[]): Map<string, CatalogueListing> {
  return new Map(
    listings.flatMap((listing) => (listing.key === null ? [] : [[listing.key, listing]]))
  );
}

/** The schema of one field of a record. A table of weights describes all its fields alike. */
export function fieldOf(schema: Schema, field: string): Schema {
  const properties = (schema.properties ?? {}) as Record<string, Schema>;
  if (field in properties) return properties[field];
  return typeof schema.additionalProperties === "object"
    ? (schema.additionalProperties as Schema)
    : {};
}

/** The catalogue whose items a record's fields are named for, if they are. */
export function namedFor(
  schema: Schema,
  defs: Defs,
  keys: Map<string, CatalogueListing>
): CatalogueListing | undefined {
  const { name } = resolve((schema.propertyNames ?? {}) as Schema, defs);
  return name ? keys.get(name) : undefined;
}

/** Every reference an item's facts make to another catalogue's items. */
export function referencesOf(
  facts: JsonValue,
  schema: Schema,
  defs: Defs,
  keys: Map<string, CatalogueListing>,
  field = ""
): BackLink[] {
  const { schema: target, name } = branchFor(schema, facts, defs);
  const catalogue = name ? keys.get(name) : undefined;
  if (catalogue && facts !== null) return [{ catalogue: catalogue.id, item: idOf(facts), field }];
  if (Array.isArray(facts)) {
    const items = (target.items ?? {}) as Schema;
    return facts.flatMap((entry) => referencesOf(entry, items, defs, keys, field));
  }
  if (facts === null || typeof facts !== "object") return [];
  const named = namedFor(target, defs, keys);
  return Object.entries(facts).flatMap(([key, value]) => [
    ...(named ? [{ catalogue: named.id, item: key, field }] : []),
    ...referencesOf(value, fieldOf(target, key), defs, keys, field || key),
  ]);
}

/** For each item, the items of other catalogues that refer to it. */
export function backLinks(listings: CatalogueListing[]): Map<string, BackLink[]> {
  const keys = byKey(listings);
  const links = new Map<string, BackLink[]>();
  for (const listing of listings) {
    const defs = defsOf(listing.schema);
    const root = { ...(listing.schema as Schema), $defs: undefined };
    for (const item of listing.items) {
      for (const ref of referencesOf(item.facts, root, defs, keys)) {
        if (ref.catalogue === listing.id && ref.item === item.id) continue;
        const target = `${ref.catalogue}/${ref.item}`;
        const from = { catalogue: listing.id, item: item.id, field: ref.field };
        links.set(target, [...(links.get(target) ?? []), from]);
      }
    }
  }
  return links;
}
