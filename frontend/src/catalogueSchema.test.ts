import { describe, expect, it } from "vitest";
import type { CatalogueListing, JsonValue } from "@atlas/map";
import { backLinks, branchFor, byKey, idOf, label, options, type Schema } from "./catalogueSchema";

const craftKey = {
  oneOf: [
    { const: "salt", description: "Brine and preservation." },
    { const: "fire", description: "Flame and forge." },
  ],
};
function listing(
  id: string,
  key: string | null,
  schema: Schema,
  items: JsonValue[]
): CatalogueListing {
  return {
    id,
    name: id,
    about: "",
    group: "v2",
    key,
    schema: schema as JsonValue,
    items: items.map((facts) => ({ id: idOf((facts as { key: JsonValue }).key), facts })),
    weighedBy: [],
  };
}
const crafts = listing(
  "craft",
  "Craft",
  { properties: { key: { $ref: "#/$defs/Craft" } }, $defs: { Craft: craftKey } },
  [
    { key: "salt", name: "Salt" },
    { key: "fire", name: "Fire" },
  ]
);
const rites = listing(
  "rite",
  "Rite",
  {
    properties: {
      key: { $ref: "#/$defs/Rite" },
      draw: { $ref: "#/$defs/RiteDraw" },
    },
    $defs: {
      Rite: { type: "string", enum: ["salt-barrows", "pyre"] },
      Craft: craftKey,
      RiteDraw: {
        oneOf: [
          {
            type: "object",
            properties: { craft: { properties: { craft: { $ref: "#/$defs/Craft" } } } },
            required: ["craft"],
            additionalProperties: false,
          },
          { type: "string", const: "settled" },
        ],
      },
    },
  },
  [
    { key: "salt-barrows", name: "Salt barrows", draw: { craft: { craft: "salt" } } },
    { key: "pyre", name: "Pyre", draw: "settled" },
  ]
);

const coasts = listing(
  "coast",
  null,
  {
    anyOf: [{ $ref: "#/$defs/Coast" }, { $ref: "#/$defs/WonderCoast" }],
    $defs: {
      Craft: craftKey,
      Coast: { properties: { key: { type: "string" } } },
      WonderCoast: {
        properties: {
          key: { type: "string" },
          madeBy: {
            type: "object",
            propertyNames: { $ref: "#/$defs/Craft" },
            additionalProperties: { type: "number" },
          },
        },
      },
    },
  },
  [{ key: "cliffed" }, { key: "crystalline", madeBy: { salt: 0.4 } }]
);

describe("catalogue schema", () => {
  it("labels a field with its unit", () => {
    expect(label("heightM")).toBe("height (m)");
    expect(label("urbanAreaM2")).toBe("urban area (m²)");
    expect(label("orWinterBelowC")).toBe("or winter below (°C)");
    expect(label("base")).toBe("base");
  });
  it("names a tuple key's item as references do", () => {
    expect(idOf(["settlement", "city"])).toBe("settlement:city");
    expect(idOf("salt")).toBe("salt");
  });
  it("finds the branch of a choice that describes a value", () => {
    const defs = (rites.schema as Schema).$defs as Record<string, Schema>;
    const draw = defs.RiteDraw;
    expect(branchFor(draw, "settled", defs).schema.const).toBe("settled");
    expect(branchFor(draw, { craft: { craft: "salt" } }, defs).schema.required).toEqual(["craft"]);
    expect(options({ $ref: "#/$defs/Craft" }, defs).map((o) => o.about)).toEqual([
      "Brine and preservation.",
      "Flame and forge.",
    ]);
  });
  it("links an item to the items of other catalogues that refer to it", () => {
    const links = backLinks([crafts, rites]);
    expect(links.get("craft/salt")).toEqual([
      { catalogue: "rite", item: "salt-barrows", field: "draw" },
    ]);
    expect(links.get("craft/fire")).toBeUndefined();
    expect(links.get("rite/pyre")).toBeUndefined();
  });
  it("links a table of weights to the items its fields are named for", () => {
    expect(backLinks([crafts, coasts]).get("craft/salt")).toEqual([
      { catalogue: "coast", item: "crystalline", field: "madeBy" },
    ]);
    expect([...byKey([crafts, coasts]).keys()]).toEqual(["Craft"]);
  });
});
