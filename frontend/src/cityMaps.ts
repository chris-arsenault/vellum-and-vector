import type {
  CityChoice,
  MapDescriptor,
  RealScaleChoice,
  RegionGeometry,
  RegionSelection,
} from "@atlas/map";
import type { PublishedFeature } from "./publishedAppearance";
import { pointSelection } from "./realScale";

const CITY_MAP_MIN_POPULATION = 20_000;

/** Settlements of City order or above open a City map; smaller ones go straight to Street view. */
export function settlementWarrantsCityMap(settlement: PublishedFeature): boolean {
  const attrs = settlement.attributes as Record<string, unknown> | undefined;
  if (typeof attrs?.cityMapEligible === "boolean") return attrs.cityMapEligible;
  if (typeof attrs?.order === "string") {
    return attrs.order === "city" || attrs.order === "metropolis";
  }
  if (typeof attrs?.population === "number") return attrs.population >= CITY_MAP_MIN_POPULATION;
  return true;
}

function settlementSelection(
  map: MapDescriptor,
  settlement: PublishedFeature,
  markPointFeature: boolean
): RegionSelection | null {
  if (map.realScale || settlement.kind !== "settlement") return null;
  const geometry = settlement.geometry;
  if (geometry.type === "Point") {
    const [x, y] = geometry.coordinates;
    const base = pointSelection(map, settlement.spaceId, [x, y]);
    return markPointFeature ? { ...base, featureIds: [settlement.id] } : base;
  }
  if (geometry.type !== "Polygon" && geometry.type !== "MultiPolygon") return null;
  return {
    parent: map.reference,
    spaceId: settlement.spaceId,
    geometry: geometry as RegionGeometry,
    featureIds: [settlement.id],
    regionPath: [],
  };
}

/** A city-scale settlement on a regional map opens as a city map over its surroundings. */
export function citySelection(
  map: MapDescriptor,
  settlement: PublishedFeature
): { selection: RegionSelection; city: CityChoice } | null {
  const selection = settlementSelection(map, settlement, false);
  if (!selection || !settlementWarrantsCityMap(settlement)) return null;
  return { selection, city: { settlement: settlement.id } };
}

/** A hamlet, village or small town skips the city phase and opens directly in Street view. */
export function streetSelection(
  map: MapDescriptor,
  settlement: PublishedFeature
): { selection: RegionSelection; realScale: RealScaleChoice } | null {
  const selection = settlementSelection(map, settlement, true);
  if (!selection || settlementWarrantsCityMap(settlement)) return null;
  const order = (settlement.attributes as Record<string, unknown> | undefined)?.order;
  const townScale = order === "town" || order === "marketTown";
  const realScale: RealScaleChoice = townScale
    ? { kind: "ground", hexSize: "30m", hexesAcross: 60 }
    : { kind: "ground", hexSize: "10m", hexesAcross: 80 };
  return { selection, realScale };
}

/** A city map's district opens as a real-scale map over its own outline. */
export function districtSelection(
  map: MapDescriptor,
  district: PublishedFeature
): RegionSelection | null {
  if (district.kind !== "district") return null;
  const { geometry } = district;
  if (geometry.type !== "Polygon" && geometry.type !== "MultiPolygon") return null;
  const outline = geometry as RegionGeometry;
  return {
    parent: map.reference,
    spaceId: district.spaceId,
    geometry: outline,
    featureIds: [],
    regionPath: [
      {
        id: district.id,
        name: district.name,
        spaceId: district.spaceId,
        parentId: null,
        geometry: outline,
        child: null,
      },
    ],
  };
}

/** A district map is drawn with town-scale hexes across the whole district. */
export const districtChoice: RealScaleChoice = {
  kind: "ground",
  hexSize: "30m",
  hexesAcross: 200,
};
