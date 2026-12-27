// A read-only page for the engine's authored catalogues: their items, each fact's
// meaning, references between catalogues, and the odds of the weighed ones.
import { useQuery } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import type { CatalogueGroup, CatalogueListing, CatalogueReader } from "@atlas/map";
import { Brand } from "./Brand";
import { CatalogueFacts, type FactContext } from "./CatalogueFacts";
import { CatalogueOdds } from "./CatalogueOdds";
import {
  backLinks,
  byKey,
  defsOf,
  label,
  type BackLink,
  type ItemRef,
  type Schema,
} from "./catalogueSchema";
import "./lore.css";
import "./catalogues.css";

const GROUPS: { group: CatalogueGroup; title: string }[] = [
  { group: "ground", title: "Ground" },
  { group: "continents", title: "Continents and coasts" },
  { group: "landforms", title: "Landforms" },
  { group: "magic", title: "Magic" },
  { group: "peoples", title: "Peoples" },
  { group: "towns", title: "Towns" },
  { group: "realms", title: "Realms" },
  { group: "maps", title: "Maps" },
  { group: "v2", title: "V2, for comparison" },
];

export function CatalogueExplorer({
  reader,
  onClose,
}: {
  reader: CatalogueReader;
  onClose(): void;
}) {
  const listings = useQuery({
    queryKey: ["catalogues"],
    queryFn: ({ signal }) => reader.list({ signal }),
    staleTime: Infinity,
  });
  return (
    <main className="lore catalogues">
      <header className="lore-header">
        <Brand />
        <h1>Catalogues</h1>
        <button className="quiet" onClick={onClose}>
          Return to atlas
        </button>
      </header>
      {listings.error && <p className="catalogue-error">{String(listings.error)}</p>}
      {listings.data ? (
        <Explorer listings={listings.data} reader={reader} />
      ) : (
        !listings.error && <p className="catalogue-quiet">Reading catalogues…</p>
      )}
    </main>
  );
}

function Explorer({ listings, reader }: { listings: CatalogueListing[]; reader: CatalogueReader }) {
  const [at, setAt] = useState<ItemRef>({ catalogue: listings[0].id, item: "" });
  const [search, setSearch] = useState("");
  const keys = useMemo(() => byKey(listings), [listings]);
  const links = useMemo(() => backLinks(listings), [listings]);
  const listing = listings.find((entry) => entry.id === at.catalogue) ?? listings[0];
  return (
    <div className="catalogues-body">
      <nav className="lore-nav" aria-label="Catalogues">
        <input
          type="search"
          placeholder="Search catalogues"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
        />
        <CatalogueNav listings={listings} search={search} current={listing.id} go={setAt} />
      </nav>
      <ItemNav listing={listing} search={search} current={at.item} go={setAt} />
      <CatalogueArticle
        listing={listing}
        item={at.item}
        reader={reader}
        ctx={{ defs: defsOf(listing.schema), keys, follow: setAt }}
        links={links}
      />
    </div>
  );
}

function matches(listing: CatalogueListing, search: string): boolean {
  const text = search.trim().toLowerCase();
  if (!text) return true;
  return [listing.name, listing.about, ...listing.items.map(itemName)].some((value) =>
    value.toLowerCase().includes(text)
  );
}

function itemName(item: CatalogueListing["items"][number]): string {
  return (item.facts as { name?: string }).name ?? item.id;
}

function CatalogueNav({
  listings,
  search,
  current,
  go,
}: {
  listings: CatalogueListing[];
  search: string;
  current: string;
  go(at: ItemRef): void;
}) {
  return (
    <>
      {GROUPS.map(({ group, title }) => {
        const shown = listings.filter((entry) => entry.group === group && matches(entry, search));
        if (shown.length === 0) return null;
        return (
          <section key={group} aria-label={title}>
            <h2>{title}</h2>
            {shown.map((entry) => (
              <button
                key={entry.id}
                className="quiet"
                aria-pressed={entry.id === current}
                onClick={() => go({ catalogue: entry.id, item: "" })}
              >
                {entry.name}
                {entry.weighedBy.length > 0 && (
                  <span className="catalogue-tag" title="Set inputs to see its odds">
                    odds
                  </span>
                )}
              </button>
            ))}
          </section>
        );
      })}
    </>
  );
}

function ItemNav({
  listing,
  search,
  current,
  go,
}: {
  listing: CatalogueListing;
  search: string;
  current: string;
  go(at: ItemRef): void;
}) {
  const text = search.trim().toLowerCase();
  const items = listing.items.filter(
    (item) =>
      !text ||
      listing.name.toLowerCase().includes(text) ||
      itemName(item).toLowerCase().includes(text)
  );
  return (
    <nav className="catalogue-items" aria-label={`${listing.name} items`}>
      <button
        className="quiet"
        aria-pressed={current === ""}
        onClick={() => go({ catalogue: listing.id, item: "" })}
      >
        All entries <span className="catalogue-count">{listing.items.length}</span>
      </button>
      {items.map((item) => (
        <button
          key={item.id}
          className="quiet"
          aria-pressed={item.id === current}
          onClick={() => go({ catalogue: listing.id, item: item.id })}
        >
          {itemName(item)}
        </button>
      ))}
    </nav>
  );
}

function CatalogueArticle({
  listing,
  item,
  reader,
  ctx,
  links,
}: {
  listing: CatalogueListing;
  item: string;
  reader: CatalogueReader;
  ctx: FactContext;
  links: Map<string, BackLink[]>;
}) {
  const article = useRef<HTMLElement>(null);
  useEffect(() => {
    article.current?.scrollTo({ top: 0 });
  }, [listing.id, item]);
  const shown = item ? listing.items.filter((entry) => entry.id === item) : listing.items;
  const schema = { ...(listing.schema as Schema), $defs: undefined };
  const follow = (id: string) => ctx.follow({ catalogue: listing.id, item: id });
  return (
    <article className="lore-article catalogue-article" ref={article} aria-label={listing.name}>
      <h1>{listing.name}</h1>
      <p>{listing.about}</p>
      {!item && <CatalogueOdds listing={listing} reader={reader} follow={follow} />}
      {shown.map((entry) => {
        const facts = entry.facts as { name?: string; about?: string };
        return (
          <section key={entry.id} className="catalogue-item" aria-label={facts.name ?? entry.id}>
            <h2>
              <button className="catalogue-link catalogue-entry" onClick={() => follow(entry.id)}>
                {facts.name ?? entry.id}
              </button>
              <code>{entry.id}</code>
            </h2>
            {facts.about && <p>{facts.about}</p>}
            <CatalogueFacts facts={entry.facts} schema={schema} ctx={ctx} />
            <ReferredBy links={links.get(`${listing.id}/${entry.id}`) ?? []} ctx={ctx} />
          </section>
        );
      })}
    </article>
  );
}

function ReferredBy({ links, ctx }: { links: BackLink[]; ctx: FactContext }) {
  if (links.length === 0) return null;
  const listings = [...ctx.keys.values()];
  return (
    <div className="catalogue-backlinks">
      <h3>Referred to by</h3>
      <ul>
        {links.map((link, at) => {
          const from = listings.find((entry) => entry.id === link.catalogue);
          const item = from?.items.find((entry) => entry.id === link.item);
          return (
            <li key={at}>
              <button className="catalogue-link" onClick={() => ctx.follow(link)}>
                {item ? itemName(item) : link.item}
              </button>{" "}
              <span className="catalogue-quiet">
                {from?.name ?? link.catalogue}, {label(link.field)}
              </span>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
