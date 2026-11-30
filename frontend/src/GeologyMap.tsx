import { useEffect } from "react";
import ImageLayer from "ol/layer/Image.js";
import ImageSource from "ol/source/Image.js";
import { unByKey } from "ol/Observable.js";
import type { PublishedMapEngine } from "./publishedMapEngine";
import type {
  Geometry,
  GeologyFeature,
  GeologyPreview,
  GeologyProduct,
  Position,
} from "@atlas/map";
import { localPainter, type HeightRange } from "./localRelief";

type Point = [number, number];
function paths(geometry: Geometry): Position[][] {
  switch (geometry.type) {
    case "Polygon":
      return geometry.coordinates;
    case "MultiPolygon":
      return geometry.coordinates.flat();
    case "LineString":
      return [geometry.coordinates];
    case "MultiLineString":
      return geometry.coordinates;
    case "GeometryCollection":
      return geometry.geometries.flatMap(paths);
    default:
      return [];
  }
}
function paintContinentalPixel(
  data: Uint8ClampedArray,
  offset: number,
  height: number,
  slope: number
) {
  const relief = Math.min(1, Math.abs(height) / (height < 0 ? 3500 : 2800));
  const shade = Math.max(-28, Math.min(28, slope * 0.07));
  const light = height < 0 ? [132, 184, 192] : [170, 183, 143];
  const dark = height < 0 ? [42, 82, 110] : [231, 219, 194];
  for (let band = 0; band < 3; band++)
    data[offset + band] = light[band] + (dark[band] - light[band]) * relief + shade;
}
function paint(ctx: CanvasRenderingContext2D, p: GeologyPreview, range?: HeightRange) {
  const image = ctx.createImageData(p.width, p.height);
  const local = range && localPainter(range);
  const metresPerPixel = (p.bounds[2] - p.bounds[0]) / p.width;
  const dy = (p.bounds[3] - p.bounds[1]) / p.height;
  p.heights.forEach((height, i) => {
    const left = i % p.width ? p.heights[i - 1] : height;
    if (local) {
      const north = p.heights[i - p.width] ?? height;
      const slope = (0.8 * (height - left)) / metresPerPixel - (0.6 * (north - height)) / dy;
      local(image.data, 4 * i, height, Math.max(-48, Math.min(48, 95 * slope)));
    } else {
      paintContinentalPixel(image.data, 4 * i, height, height - left);
    }
    image.data[4 * i + 3] = p.coverage && !p.coverage[i] ? 0 : 255;
  });
  ctx.putImageData(image, 0, 0);
}
function trace(ctx: CanvasRenderingContext2D, p: GeologyPreview, line: Position[]) {
  const [w, s, e, n] = p.bounds;
  ctx.beginPath();
  line.forEach(([x, y], i) => {
    const u = ((x - w) * p.width) / (e - w),
      v = ((n - y) * p.height) / (n - s);
    if (i === 0) ctx.moveTo(u, v);
    else ctx.lineTo(u, v);
  });
  ctx.stroke();
}
interface Props {
  engine: PublishedMapEngine | null;
  terrain: boolean;
  range?: HeightRange;
  preview: GeologyPreview;
  owner: GeologyProduct;
  feature: string;
  points?: Point[];
  pick?(p: Point): void;
}
function drawExposures(ctx: CanvasRenderingContext2D, preview: GeologyPreview) {
  for (const f of preview.features) {
    if (f.kind !== "outcrop" && f.kind !== "ledge") continue;
    ctx.strokeStyle = f.kind === "outcrop" ? "#743e24" : "#433849";
    ctx.lineWidth = 0.85;
    paths(f.geometry).forEach((line) => trace(ctx, preview, line));
  }
}
function drawFeature(
  ctx: CanvasRenderingContext2D,
  preview: GeologyPreview,
  f: GeologyFeature,
  selected: boolean
) {
  ctx.strokeStyle = selected ? "#fff064" : "#44372dcc";
  ctx.lineWidth = selected ? 1.4 : 0.45;
  paths(f.geometry).forEach((line) => trace(ctx, preview, line));
}
function drawPoints(ctx: CanvasRenderingContext2D, preview: GeologyPreview, points: Point[]) {
  const canvas = ctx.canvas;

  ctx.strokeStyle = "#ffce43";
  ctx.lineWidth = 1;
  trace(ctx, preview, points);
  const [w, s, e, n] = preview.bounds;
  ctx.fillStyle = "#ffce43";
  for (const [x, y] of points) {
    ctx.beginPath();
    ctx.arc(
      ((x - w) * canvas.width) / (e - w),
      ((n - y) * canvas.height) / (n - s),
      2,
      0,
      Math.PI * 2
    );
    ctx.fill();
  }
}
function drawProduct(
  ctx: CanvasRenderingContext2D,
  preview: GeologyPreview,
  owner: GeologyProduct,
  feature: string
) {
  for (const f of preview.features.filter((f) => f.owner === owner))
    drawFeature(ctx, preview, f, f.id === feature);
  if (owner === "geological-provinces") {
    ctx.strokeStyle = "#8a3426";
    ctx.lineWidth = 0.7;
    for (const corridor of preview.corridors)
      paths(corridor).forEach((line) => trace(ctx, preview, line));
  }
}
export function GeologyMap({
  engine,
  terrain,
  preview,
  owner,
  feature,
  points,
  pick,
  range,
}: Props) {
  useEffect(() => {
    if (!engine) return;
    const canvas = document.createElement("canvas");
    canvas.width = preview.width;
    canvas.height = preview.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    if (terrain) paint(ctx, preview, range);
    if (terrain && range && owner === "elevation") drawExposures(ctx, preview);
    drawProduct(ctx, preview, owner, feature);
    if (points?.length) drawPoints(ctx, preview, points);
    const [w, s, e, n] = preview.bounds;
    const layer = new ImageLayer({
      className: "geology-candidate-layer",
      extent: [w, s, e, n],
      source: new ImageSource({
        projection: engine.map.getView().getProjection(),
        loader: () => ({
          image: canvas,
          extent: [w, s, e, n],
          resolution: [(e - w) / canvas.width, (n - s) / canvas.height],
          pixelRatio: 1,
        }),
      }),
    });
    layer.setMap(engine.map);
    return () => {
      layer.setMap(null);
      layer.dispose();
    };
  }, [engine, terrain, preview, owner, feature, points, range]);
  useEffect(() => {
    if (!engine || !pick) return;
    const event = engine.map.on("singleclick", ({ coordinate: [x, y] }) => pick([x, y]));
    return () => unByKey(event);
  }, [engine, pick]);
  return null;
}
