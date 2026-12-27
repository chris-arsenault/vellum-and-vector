import type { RenderFeature } from "./renderFeature";
import { Badge, LinkList, Section, ShareBar, Stat, StatGrid } from "./InspectionSurface";
import { compact } from "./surfaceData";
import {
  countryUseSegments,
  entityName,
  eraSeries,
  placeCharacter,
  placeChronicle,
  placeEras,
  placeFacts,
  placeSiteQualities,
  realmTerritories,
  settlementStandingLabel,
  type EntityNames,
  type SettlementFeature,
} from "./settlementSurfaceData";
import { TrendChart } from "./TrendChart";
import { SettlementPeoples } from "./SettlementPeople";
import { SettlementTies } from "./SettlementTies";
import { SettlementTrade } from "./SettlementTrade";

/**
 * The settlement's surface: who lives here and on what country, how it came to be, whose
 * realm it holds with, what was built and what befell it, and where its ways lead. Every
 * section reads the settlement's own record and the features beside it on the map; the links
 * select those features.
 */
export function SettlementDetails({
  names,
  feature,
  related,
  select,
  protected: protectedFeature,
  realm,
}: {
  names: EntityNames;
  feature: SettlementFeature;
  related: SettlementFeature[];
  select: FeatureSelector;
  protected: boolean;
  realm?: { people: number; places: number };
}) {
  return (
    <>
      <TitleBadges feature={feature} protectedFeature={protectedFeature} />
      <SiteCharacterSection feature={feature} />
      <PeopleSection feature={feature} />
      <SettlementPeoples names={names} feature={feature} />
      <StorySection feature={feature} />
      <RealmSection
        names={names}
        feature={feature}
        related={related}
        select={select}
        character={realm}
      />
      <SettlementTrade names={names} feature={feature} select={select} />
      <SettlementTies feature={feature} related={related} select={select} />
    </>
  );
}

export type FeatureSelector = (match: (f: RenderFeature) => boolean) => (() => void) | undefined;

const statusTone = {
  inhabited: "good",
  contested: "warn",
  abandoned: "warn",
  ruined: "bad",
} as const;
function TitleBadges({
  feature,
  protectedFeature,
}: {
  feature: RenderFeature;
  protectedFeature: boolean;
}) {
  const role = settlementStandingLabel(feature),
    { status } = placeFacts(feature),
    character = placeCharacter(feature),
    qualities = [...new Set([...character.roles, ...placeSiteQualities(feature)])];
  const site =
    typeof feature.attributes.siteReason === "string" ? feature.attributes.siteReason : null;
  const fortress = feature.attributes.fortress === true && !qualities.includes("Fortress");
  return (
    <div className="surface-title">
      {role && <Badge tone="accent">{role}</Badge>}
      <Badge tone={statusTone[status]}>{status}</Badge>
      {fortress && <Badge>Fortress</Badge>}
      {protectedFeature && <Badge>Protected</Badge>}
      {qualities.map((q) => (
        <Badge key={q}>{q}</Badge>
      ))}
      {site && <span className="surface-meta">{site}</span>}
    </div>
  );
}

/** Built character, surrounding ecosystem and siting causes when recorded on the settlement. */
function SiteCharacterSection({ feature }: { feature: RenderFeature }) {
  const { builtCharacter, ecosystem, causes } = placeCharacter(feature);
  if (!builtCharacter && !ecosystem && !causes.length) return null;
  return (
    <Section title="Character" meta={ecosystem ?? undefined}>
      {builtCharacter && <p>{builtCharacter}</p>}
      {causes.length > 0 && (
        <ul className="surface-list">
          {causes.map((cause, i) => (
            <li key={`${cause}-${i}`}>{cause}</li>
          ))}
        </ul>
      )}
    </Section>
  );
}

/** Its townsfolk and the people of its country, and how that country is used. */
function PeopleSection({ feature }: { feature: RenderFeature }) {
  const facts = placeFacts(feature),
    use = countryUseSegments(feature),
    meta = [
      facts.countryKm2 ? `${Math.round(facts.countryKm2).toLocaleString()} km² of country` : null,
      facts.founded ? `founded ${facts.founded}` : null,
    ].filter(Boolean);
  return (
    <Section title="People" meta={meta.join(" · ") || undefined}>
      <StatGrid>
        <Stat
          value={compact(facts.townsfolk)}
          label="settlement residents"
          hint={`${Math.round(facts.townsfolk).toLocaleString()} settlement residents`}
        />
        <Stat
          value={compact(facts.country)}
          label="rural residents"
          hint={`${Math.round(facts.country).toLocaleString()} rural residents`}
        />
        <Stat value={compact(facts.people)} label="in all" />
      </StatGrid>
      {use.length > 0 && (
        <ShareBar
          label="Its country by use"
          segments={use}
          format={(s) => `${compact(s.value)} km²`}
        />
      )}
      {facts.peak > facts.townsfolk && (
        <p className="surface-empty">Peak {compact(facts.peak)} settlement residents.</p>
      )}
    </Section>
  );
}

/** Its chronicle beats and population eras; causes are listed with every feature. */
function StorySection({ feature }: { feature: RenderFeature }) {
  const eras = placeEras(feature),
    beats = placeChronicle(feature);
  if (!eras.length && !beats.length) return null;
  return (
    <Section title="History" meta={beats.length ? `${beats.length} events` : `${eras.length} eras`}>
      {beats.length > 0 && (
        <ul className="surface-list">
          {beats.map((b, i) => (
            <li key={`${b.era}-${i}`}>
              <strong>{b.yearsAgo > 0 ? `${b.yearsAgo} ya` : b.era}:</strong> {b.summary}
            </li>
          ))}
        </ul>
      )}
      {eras.length > 0 && (
        <TrendChart
          label="People over its eras"
          series={eraSeries(eras)}
          xLabel={(x) => eras[Math.round(x)]?.era ?? ""}
        />
      )}
    </Section>
  );
}

/** The realm this settlement seats or holds with, and its territories on the map. */
function RealmSection({
  names,
  feature,
  related,
  select,
  character,
}: {
  names: EntityNames;
  feature: RenderFeature;
  related: SettlementFeature[];
  select: FeatureSelector;
  character?: { people: number; places: number };
}) {
  const realm = typeof feature.attributes.polityId === "string" ? feature.attributes.polityId : "";
  if (!realm) return null;
  const seat = feature.attributes.settlementRole === "capital",
    territories = realmTerritories(feature, related);
  return (
    <Section
      title="Polity"
      meta={
        character
          ? `${compact(Number(character.people ?? 0))} people · ${Number(character.places ?? 0)} places`
          : undefined
      }
    >
      <LinkList
        links={[
          {
            id: realm,
            label: `${seat ? "Seat of" : "Holds with"} ${entityName(names, realm)}`,
            select: select(
              (f) =>
                (f.kind === "realm" || f.kind === "sovereignty") &&
                territories.some((t) => t.id === f.id)
            ),
          },
          ...territories
            .filter((territory) => territory.kind !== "realm" && territory.kind !== "sovereignty")
            .map((territory) => ({
              id: territory.id,
              label: territory.name,
              meta: territory.kind,
              select: select((f) => f.id === territory.id),
            })),
        ]}
      />
    </Section>
  );
}
