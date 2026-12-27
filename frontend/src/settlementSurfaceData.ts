import { languageUse } from "./populationLanguages";
import type { PopulationGroup } from "@atlas/map";
import type { RenderFeature } from "./renderFeature";
import { shareSegments, type Segment, type Series } from "./surfaceData";

export type EntityNames = Readonly<Record<string, { name: string }>>;
export type SettlementFeature = RenderFeature & { causes: string[] };

/**
 * What a settlement's own record says of it, shaped for the inspector. A generated place
 * states its people, its country and who lives there; a drawn one may describe its residents
 * as groups instead. Nothing here reads beyond the record and the features beside it.
 */
const count = (feature: RenderFeature, key: string) => {
  const value = Number(feature.attributes[key]);
  return Number.isFinite(value) ? value : 0;
};
const text = (feature: RenderFeature, key: string) =>
  typeof feature.attributes[key] === "string" ? (feature.attributes[key] as string) : null;

export interface PlaceFacts {
  /** People living in the place itself, on the land around it, and both together. */
  townsfolk: number;
  country: number;
  people: number;
  /** The most townsfolk it ever held. */
  peak: number;
  founded: string | null;
  abandoned: string | null;
  status: "inhabited" | "contested" | "abandoned" | "ruined";
  /** The country that reaches it most cheaply and feeds it, in square kilometres. */
  countryKm2: number;
}
export function placeFacts(feature: RenderFeature): PlaceFacts {
  const townsfolk = count(feature, "settlementPopulation") || count(feature, "population"),
    people = Math.max(townsfolk, count(feature, "communityPopulation")),
    status = text(feature, "status");
  return {
    townsfolk,
    people,
    country: people - townsfolk,
    peak: Math.max(townsfolk, count(feature, "peakPopulation")),
    founded: text(feature, "founded"),
    abandoned: text(feature, "abandoned"),
    status:
      status === "abandoned" || status === "ruined" || status === "contested"
        ? status
        : "inhabited",
    countryKm2: count(feature, "hinterlandKm2"),
  };
}
/** A place's townsfolk and everyone on its ground at the end of each era it stood through. */
export interface PlaceEra {
  era: string;
  townsfolk: number;
  people: number;
}
export function placeEras(feature: RenderFeature): PlaceEra[] {
  const history = feature.attributes.history;
  return Array.isArray(history)
    ? history.flatMap((step: Partial<PlaceEra>) =>
        typeof step?.era === "string"
          ? [
              {
                era: step.era,
                townsfolk: Number(step.townsfolk) || 0,
                people: Number(step.people) || 0,
              },
            ]
          : []
      )
    : [];
}
export interface ChronicleBeat {
  era: string;
  yearsAgo: number;
  summary: string;
}
/** Ordered chronicle beats recorded for a world-chronicle place. */
export function placeChronicle(feature: RenderFeature): ChronicleBeat[] {
  const list = feature.attributes.chronicle;
  return Array.isArray(list)
    ? list.flatMap((step: Partial<ChronicleBeat>) =>
        typeof step?.summary === "string"
          ? [
              {
                era: typeof step.era === "string" ? practiceLabel(step.era) : "",
                yearsAgo: Number(step.yearsAgo) || 0,
                summary: step.summary,
              },
            ]
          : []
      )
    : [];
}
/** Geometric site qualities observed when siting this place. */
export function placeSiteQualities(feature: RenderFeature): string[] {
  const list = feature.attributes.siteQualities;
  return Array.isArray(list)
    ? list.filter((q): q is string => typeof q === "string").map(practiceLabel)
    : [];
}
export interface PlaceCharacter {
  roles: string[];
  builtCharacter: string | null;
  ecosystem: string | null;
  causes: string[];
}
function stringList(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string")
    : [];
}
/** Copperhead functional roles, built character, ecosystem and siting causes, when present. */
export function placeCharacter(feature: RenderFeature): PlaceCharacter {
  const primary = text(feature, "role");
  const secondary = stringList(feature.attributes.secondaryRoles);
  const rawRoles = primary ? [primary, ...secondary] : secondary;
  const roles = [...new Set(rawRoles)].map(practiceLabel);
  const ecosystem = text(feature, "ecosystem");
  const builtCharacter = text(feature, "builtCharacter");
  const attrCauses = stringList(feature.attributes.causes);
  const featureCauses =
    "causes" in feature ? stringList((feature as SettlementFeature).causes) : [];
  const hasCopperhead = Boolean(roles.length || builtCharacter || ecosystem || attrCauses.length);
  const causes = hasCopperhead ? [...new Set([...attrCauses, ...featureCauses])] : [];
  return {
    roles,
    builtCharacter: builtCharacter || null,
    ecosystem: ecosystem ? practiceLabel(ecosystem) : null,
    causes,
  };
}
/** The place's people over its eras; x is the era's position in its history. */
export function eraSeries(eras: PlaceEra[]): Series[] {
  const series = (id: string, label: string, pick: (step: PlaceEra) => number) => ({
    id,
    label,
    points: eras.map((step, index) => ({ x: index, y: pick(step) })),
  });
  return [
    series("people", "Everyone on its ground", (step) => step.people),
    series("settlement", "Settlement residents", (step) => step.townsfolk),
  ];
}
/** How the place's country is used: under crops, under herds, and left as it was. */
export function countryUseSegments(feature: RenderFeature): Segment[] {
  const farmed = count(feature, "hinterlandFarmedKm2"),
    grazed = count(feature, "hinterlandGrazedKm2"),
    wild = Math.max(0, count(feature, "hinterlandKm2") - farmed - grazed);
  return shareSegments({ farmed, grazed, wild }, practiceLabel);
}
export type PeoplesField = "tongue" | "faith" | "custom" | "allegiance";
interface CopperheadPeopleEntry {
  culture?: unknown;
  faith?: unknown;
  share?: unknown;
}
const copperheadPeopleKey: Partial<Record<PeoplesField, "culture" | "faith">> = {
  custom: "culture",
  faith: "faith",
};
function copperheadPeopleShares(
  entries: CopperheadPeopleEntry[],
  field: PeoplesField
): Record<string, number> {
  const key = copperheadPeopleKey[field];
  if (!key) return {};
  const totals: Record<string, number> = {};
  for (const entry of entries) {
    const id = entry?.[key];
    const share = Number(entry?.share);
    if (typeof id === "string" && id && share > 0) totals[id] = (totals[id] ?? 0) + share;
  }
  return totals;
}
/** The share of a generated place's people who hold each tradition of one kind. */
export function peoplesSegments(names: EntityNames, feature: RenderFeature, field: PeoplesField) {
  const raw = feature.attributes.peoples;
  if (Array.isArray(raw)) {
    return shareSegments(copperheadPeopleShares(raw as CopperheadPeopleEntry[], field), (id) =>
      entityName(names, id)
    );
  }
  const peoples = raw as Partial<Record<PeoplesField, Record<string, number>>> | undefined,
    shares = peoples?.[field];
  return shares && typeof shares === "object"
    ? shareSegments(shares, (id) => entityName(names, id))
    : [];
}
/** The groups a creator described the place's residents as, where the record holds any. */
export function describedGroups(feature: RenderFeature): PopulationGroup[] | null {
  return Array.isArray(feature.attributes.groups)
    ? (feature.attributes.groups as PopulationGroup[])
    : null;
}
export function entityName(names: EntityNames, id: string | null | undefined) {
  return id ? (names[id]?.name ?? id) : "Unspecified";
}
/** Fetch only the named traditions and polity this settlement's presentation uses. */
export function settlementEntityIds(feature: RenderFeature): string[] {
  const ids = new Set<string>();
  const polity = feature.attributes.polityId;
  if (typeof polity === "string") ids.add(polity);
  for (const group of describedGroups(feature) ?? []) {
    for (const id of [
      group.people,
      group.culture,
      ...group.religions,
      ...group.languages,
      ...Object.keys(group.languageShares ?? {}),
    ])
      if (id) ids.add(id);
  }
  for (const id of landEntityIds(feature.attributes.peoples)) ids.add(id);
  for (const id of partnerIds(feature)) ids.add(id);
  return [...ids];
}
/** The places a settlement trades with. */
function partnerIds(feature: RenderFeature) {
  return [feature.attributes.buyers, feature.attributes.suppliers].flatMap((list) =>
    Array.isArray(list)
      ? list.flatMap((p: { place?: unknown }) => (typeof p?.place === "string" ? [p.place] : []))
      : []
  );
}
function arrayPeopleEntityIds(entries: CopperheadPeopleEntry[]) {
  return entries.flatMap((entry) =>
    [entry?.culture, entry?.faith].filter((id): id is string => typeof id === "string" && id !== "")
  );
}
function landEntityIds(peoples: unknown) {
  if (Array.isArray(peoples)) return arrayPeopleEntityIds(peoples as CopperheadPeopleEntry[]);
  if (!peoples || typeof peoples !== "object") return [];
  return Object.values(peoples).flatMap((shares) =>
    shares && typeof shares === "object" ? Object.keys(shares) : []
  );
}
/** A practice or channel id as a word: "fire-forge" reads "Fire forge". */
export function practiceLabel(id: string) {
  const words = id.replace(/-/g, " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}
export const roleLabels: Record<string, string> = {
  capital: "Capital",
  regionalCapital: "Regional centre",
  metropolis: "Metropolis",
  city: "City",
  town: "Town",
  marketTown: "Market town",
  village: "Village",
  outpost: "Outpost",
  camp: "Camp",
};
export function settlementStandingLabel(feature: RenderFeature): string | null {
  const role = text(feature, "settlementRole") ?? text(feature, "tier");
  return role ? (roleLabels[role] ?? null) : null;
}
export function namingUseSegments(names: EntityNames, groups: PopulationGroup[]): Segment[] {
  return shareSegments(languageUse(groups), (id) => entityName(names, id));
}

/** A way that ends at the place, and the place at its other end where the map holds it. */
export interface PlaceWay {
  way: SettlementFeature;
  other: SettlementFeature | undefined;
  travellers: number;
}
function wayEndpoints(way: RenderFeature): [unknown, unknown] {
  return [
    way.attributes.fromPlace ?? way.attributes.first,
    way.attributes.toPlace ?? way.attributes.second,
  ];
}
export function placeWays(feature: RenderFeature, related: SettlementFeature[]): PlaceWay[] {
  const places = new Map(related.map((item) => [item.id, item]));
  return related
    .filter((item) => {
      const [from, to] = wayEndpoints(item);
      return from === feature.id || to === feature.id;
    })
    .map((way) => {
      const [from, to] = wayEndpoints(way),
        far = from === feature.id ? to : from;
      return {
        way,
        other: typeof far === "string" ? places.get(far) : undefined,
        travellers: count(way, "travellers") || count(way, "traffic"),
      };
    })
    .sort((a, b) => b.travellers - a.travellers);
}
/** Travellers on the place's ways by the kind of way: road, track or sea lane. */
export function waySegments(ways: PlaceWay[]): Segment[] {
  const byKind: Record<string, number> = {};
  for (const { way, travellers } of ways) {
    const kind = text(way, "roadClass") ?? way.kind;
    byKind[kind] = (byKind[kind] ?? 0) + travellers;
  }
  return shareSegments(byKind, practiceLabel);
}
/** What was recorded at the place: the events that befell it, or the works raised there. */
export function recordedAt(feature: RenderFeature, related: SettlementFeature[], events: boolean) {
  return related.filter(
    (item) => item.attributes.atPlace === feature.id && (item.kind === "societyEvent") === events
  );
}
/** The territories of the realm the place holds with, among the features beside it. */
export function realmTerritories(feature: RenderFeature, related: SettlementFeature[]) {
  const realm = text(feature, "polityId");
  return realm
    ? related.filter(
        (item) =>
          ["realm", "sovereignty", "control", "claim"].includes(item.kind) &&
          (item.relations.some((relation) => relation.targetId === realm) ||
            (item as { entityId?: unknown }).entityId === realm ||
            item.id === realm)
      )
    : [];
}
