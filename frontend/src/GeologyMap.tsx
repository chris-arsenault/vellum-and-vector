import { useEffect, useRef } from "react";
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
  range?: HeightRange;
  preview: GeologyPreview;
  owner: GeologyProduct;
  feature: string;
  points?: Point[];
  pick?(p: Point): void;
  label: string;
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
export function GeologyMap({ preview, owner, feature, points, pick, label, range }: Props) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    paint(ctx, preview, range);
    if (range && owner === "elevation") drawExposures(ctx, preview);
    for (const f of preview.features.filter((f) => f.owner === owner))
      drawFeature(ctx, preview, f, f.id === feature);
    if (owner === "geological-provinces") {
      ctx.strokeStyle = "#8a3426";
      ctx.lineWidth = 0.7;
      for (const corridor of preview.corridors)
        paths(corridor).forEach((line) => trace(ctx, preview, line));
    }
    if (points?.length) {
      ctx.strokeStyle = "#ffce43";
      ctx.lineWidth = 1;
      trace(ctx, preview, points);
    }
  }, [preview, owner, feature, points, range]);
  return (
    <canvas
      ref={ref}
      width={preview.width}
      height={preview.height}
      aria-label={label}
      onPointerDown={
        pick
          ? (event) => {
              const box = event.currentTarget.getBoundingClientRect(),
                [w, s, e, n] = preview.bounds;
              pick([
                w + ((e - w) * (event.clientX - box.left)) / box.width,
                n - ((n - s) * (event.clientY - box.top)) / box.height,
              ]);
            }
          : undefined
      }
    />
  );
}
