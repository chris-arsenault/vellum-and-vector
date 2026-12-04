import type { RenderFeature } from "./renderFeature";
import { LinkList, Section } from "./InspectionSurface";
import { entityName, type EntityNames } from "./settlementSurfaceData";
import type { FeatureSelector } from "./SettlementDetails";

interface Partner {
  place: string;
  good: string;
  by: string;
}
const words = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
const partners = (v: unknown): Partner[] =>
  Array.isArray(v)
    ? v.filter(
        (x): x is Partner =>
          typeof x === "object" && x !== null && typeof (x as Partner).place === "string"
      )
    : [];
const label = (word: string) => word.charAt(0).toUpperCase() + word.slice(1).replace(/-/g, " ");

/** What a place does, makes and trades, and with whom. */
export function SettlementTrade({
  names,
  feature,
  select,
}: {
  names: EntityNames;
  feature: RenderFeature;
  select: FeatureSelector;
}) {
  const a = feature.attributes,
    does = words(a.functions).map(label),
    exports = words(a.exports).map(label),
    imports = words(a.imports).map(label),
    trade = [...partners(a.buyers), ...partners(a.suppliers)];
  if (!does.length && !exports.length && !imports.length) return null;
  const prosperity = typeof a.prosperity === "number" ? Math.round(a.prosperity * 100) : null;
  const link = (p: Partner, to: boolean) => ({
    id: `${p.place}-${p.good}-${to}`,
    label: `${to ? "Sends" : "Brings in"} ${label(p.good)} ${to ? "to" : "from"} ${entityName(names, p.place)}`,
    meta: p.by,
    select: select((f) => f.id === p.place),
  });
  return (
    <Section title="Trade" meta={prosperity === null ? undefined : `prosperity ${prosperity}`}>
      {does.length > 0 && <p>{does.join(", ")}</p>}
      {exports.length > 0 && <p>Sends out {exports.join(", ").toLowerCase()}</p>}
      {imports.length > 0 && <p>Brings in {imports.join(", ").toLowerCase()}</p>}
      {trade.length > 0 && (
        <LinkList
          links={[
            ...partners(a.buyers).map((p) => link(p, true)),
            ...partners(a.suppliers).map((p) => link(p, false)),
          ]}
        />
      )}
    </Section>
  );
}
