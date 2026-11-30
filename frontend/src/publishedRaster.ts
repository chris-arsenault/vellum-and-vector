import GeoTIFF from "ol/source/GeoTIFF.js";
import WebGLTile from "ol/layer/WebGLTile.js";
import type Projection from "ol/proj/Projection.js";
import {
  terrainBands,
  terrainLayerId,
  type MapAssetSource,
  type MapLayer,
  type Category,
  type RasterSource,
} from "@atlas/map";
import type { FieldStyle, RasterPresentation } from "./types";
import { overlayStyle, terrainStyle } from "./rasterStyles";
import { configureTerrainContours } from "./terrainContours";

/** Settlement context comes from the open map; saved appearance controls remain portable. */
export interface RasterView extends RasterPresentation {
  localGeology?: boolean;
  settlement?: boolean;
}

/** Source band selection adapts standard map assets to the existing GPU appearance controls. */
export function publishedRaster(
  layer: MapLayer,
  asset: MapAssetSource,
  projection: Projection,
  presentation: RasterView,
  overlay?: FieldStyle
) {
  if (layer.source.kind !== "raster") throw new Error("Choose a published raster layer.");
  const raster = layer.source.data;
  const terrain = layer.id === terrainLayerId && !overlay;
  const ids = terrain
    ? [terrainBands[0], "coverage", ...terrainBands.slice(1)]
    : ["value", "coverage", "log-value"];
  const bands = ids.map((id) => {
    const index = raster.bands.findIndex((band) => band.id === id);
    if (index < 0) throw new Error(`Map layer ${layer.id} is missing its ${id} band.`);
    return raster.bandIndices[index];
  });
  const value = raster.bands[0];
  const style = publishedStyle(raster, terrain, presentation, overlay);
  const source = new GeoTIFF({
    sources: [{ url: asset.url, bands }],
    // Multiband tiles can exceed the default byte cache while parallel reads are pending.
    sourceOptions: { cacheSize: 1024 },
    // Read neighbouring pixels so magnified tile edges interpolate continuously.
    gutter: 1,
    projection,
    normalize: false,
    convertToRGB: false,
    interpolate: terrain || (value.unit !== "category" && !value.categories.length),
    wrapX: projection.canWrapX(),
    transition: 0,
  });
  const result = new WebGLTile({
    source,
    style,
    opacity: terrain ? 1 : overlay!.opacity,
    properties: { mapLayerId: layer.id },
  });
  if (terrain) configureTerrainContours(result, presentation.contourInterval);
  return result;
}
export function publishedStyle(
  raster: RasterSource,
  terrain: boolean,
  presentation: RasterView,
  overlay?: FieldStyle
) {
  const value = raster.bands[0];
  if (terrain)
    return terrainStyle(
      presentation,
      presentation.settlement,
      presentation.localGeology ? (value.range ?? undefined) : undefined
    );
  if (!overlay) throw new Error("Choose appearance settings for the map overlay.");
  const classes = surfaceClasses(value.categories);
  return overlayStyle(
    overlay,
    overlay.range ?? value.range ?? [0, 1],
    classes.length ? classes : null
  );
}
function surfaceClasses(categories: Category[]) {
  return categories.flatMap((category) =>
    category.color
      ? [
          {
            code: category.value,
            name: category.label,
            color: category.color,
            bathymetric: category.surface?.bathymetric ?? false,
            tint: category.surface?.tint ?? 1,
            system: category.surface?.system ?? undefined,
          },
        ]
      : []
  );
}
