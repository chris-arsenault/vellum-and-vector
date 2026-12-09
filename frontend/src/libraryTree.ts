import type { ContextInventory, StoredContext } from "@atlas/context";

/** A map in the library tree, with the child maps refined from it. */
export interface MapNode {
  kind: "map";
  map: StoredContext;
  children: MapNode[];
}
export type LibraryNode = MapNode;
export interface Library {
  roots: LibraryNode[];
  /** Complete maps replaced by a newer revision of the same map. */
  superseded: StoredContext[];
  /** Maps whose parent is not in the library at all. */
  detached: StoredContext[];
}

export const mapKey = (map: StoredContext) => `${map.reference.mapId}:${map.reference.revision}`;

/** Worlds at the top, regions under the map they were refined from. */
export function buildLibrary(inventory: ContextInventory): Library {
  const shown = inventory.maps.filter((map) => map.head || !map.complete);
  const known = new Set(inventory.maps.map((map) => map.reference.mapId));
  const nodes = new Map<string, MapNode>(
    shown.map((map) => [map.reference.mapId, { kind: "map", map, children: [] }])
  );
  const library: Library = {
    roots: [],
    detached: [],
    superseded: inventory.maps.filter((map) => map.complete && !map.head),
  };
  for (const node of nodes.values()) {
    const parent = node.map.parent?.mapId;
    if (parent && nodes.has(parent)) nodes.get(parent)!.children.push(node);
    else if (parent && !known.has(parent)) library.detached.push(node.map);
    else library.roots.push(node);
  }
  return library;
}
