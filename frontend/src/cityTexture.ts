import { asArray, asString } from "ol/color.js";
import type { ColorLike } from "ol/colorlike.js";

export type PatternKind =
  "grid" | "radial" | "canal" | "canopy" | "grove" | "terrace" | "courtyard" | "organic";

interface PatternSpec {
  readonly kind: PatternKind;
  readonly tileSize: number;
  readonly draw: (
    ctx: CanvasRenderingContext2D,
    size: number,
    shade: string,
    accent: string
  ) => void;
}

const MORPHOLOGY_TO_PATTERN: Record<string, PatternKind> = {
  "imperial-grid": "grid",
  "radial-sanctum": "radial",
  "canal-archipelago": "canal",
  "canopy-spans": "canopy",
  "sylvan-grove": "grove",
  "terraced-cascade": "terrace",
  "courtyard-warren": "courtyard",
  "citadel-islets": "grid",
  "organic-web": "organic",
};

const patternCache = new Map<string, CanvasPattern | string>();

function shadeColor(base: string | number[], delta: number, alpha: number): string {
  const [r, g, b] = typeof base === "string" ? asArray(base) : base;
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v + delta)));
  return `rgba(${clamp(r)}, ${clamp(g)}, ${clamp(b)}, ${alpha})`;
}

function drawGrid(ctx: CanvasRenderingContext2D, size: number, shade: string, accent: string) {
  ctx.fillStyle = shade;
  ctx.fillRect(2, 2, 8, 6);
  ctx.fillRect(14, 2, 8, 9);
  ctx.fillRect(2, 13, 9, 8);
  ctx.fillRect(15, 14, 7, 7);
  ctx.strokeStyle = accent;
  ctx.lineWidth = 0.8;
  ctx.beginPath();
  ctx.moveTo(0, 11.5);
  ctx.lineTo(size, 11.5);
  ctx.moveTo(12.5, 0);
  ctx.lineTo(12.5, size);
  ctx.stroke();
}

function drawRadial(ctx: CanvasRenderingContext2D, size: number, shade: string, accent: string) {
  ctx.strokeStyle = accent;
  ctx.lineWidth = 0.9;
  ctx.beginPath();
  ctx.arc(0, size, size * 0.48, -Math.PI / 2, 0);
  ctx.stroke();
  ctx.beginPath();
  ctx.arc(0, size, size * 0.92, -Math.PI / 2, 0);
  ctx.stroke();
  ctx.fillStyle = shade;
  ctx.fillRect(4, 6, 5, 4);
  ctx.fillRect(13, 13, 6, 4);
  ctx.fillRect(16, 4, 5, 5);
}

function drawCanal(ctx: CanvasRenderingContext2D, size: number, shade: string, accent: string) {
  ctx.fillStyle = shade;
  ctx.fillRect(2, 2, 7, 6);
  ctx.fillRect(14, 3, 8, 5);
  ctx.fillRect(3, 14, 8, 6);
  ctx.fillRect(15, 15, 7, 6);
  ctx.strokeStyle = accent;
  ctx.lineWidth = 1.6;
  ctx.beginPath();
  ctx.moveTo(0, size * 0.46);
  ctx.bezierCurveTo(size * 0.35, size * 0.4, size * 0.65, size * 0.54, size, size * 0.46);
  ctx.stroke();
}

function drawCanopy(ctx: CanvasRenderingContext2D, _size: number, shade: string, accent: string) {
  ctx.fillStyle = shade;
  ctx.beginPath();
  ctx.arc(7, 7, 4.2, 0, Math.PI * 2);
  ctx.arc(19, 17, 4.6, 0, Math.PI * 2);
  ctx.fill();
  ctx.strokeStyle = accent;
  ctx.lineWidth = 0.9;
  ctx.beginPath();
  ctx.moveTo(10, 9);
  ctx.lineTo(16, 15);
  ctx.stroke();
}

function drawGrove(ctx: CanvasRenderingContext2D, _size: number, shade: string, accent: string) {
  ctx.fillStyle = accent;
  ctx.beginPath();
  ctx.arc(6, 7, 3.2, 0, Math.PI * 2);
  ctx.arc(18, 17, 3.5, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = shade;
  ctx.fillRect(14, 4, 5, 4);
  ctx.fillRect(4, 15, 6, 4);
}

function drawTerrace(ctx: CanvasRenderingContext2D, size: number, shade: string, accent: string) {
  ctx.strokeStyle = accent;
  ctx.lineWidth = 0.85;
  for (const y of [6, 14, 22]) {
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.quadraticCurveTo(size * 0.5, y - 2, size, y);
    ctx.stroke();
  }
  ctx.fillStyle = shade;
  ctx.fillRect(3, 7, 7, 4);
  ctx.fillRect(13, 15, 8, 4);
}

function drawCourtyard(
  ctx: CanvasRenderingContext2D,
  _size: number,
  shade: string,
  accent: string
) {
  ctx.strokeStyle = shade;
  ctx.lineWidth = 2.0;
  ctx.strokeRect(3, 3, 7, 7);
  ctx.strokeRect(14, 13, 8, 8);
  ctx.fillStyle = accent;
  ctx.fillRect(15, 3, 5, 5);
  ctx.fillRect(3, 15, 5, 5);
}

function drawOrganic(ctx: CanvasRenderingContext2D, _size: number, shade: string, accent: string) {
  ctx.fillStyle = shade;
  ctx.fillRect(2, 3, 6, 4);
  ctx.fillRect(13, 2, 5, 6);
  ctx.fillRect(5, 13, 7, 5);
  ctx.fillRect(16, 15, 6, 4);
  ctx.fillStyle = accent;
  ctx.fillRect(10, 9, 4, 3);
}

const PATTERN_SPECS: Record<PatternKind, PatternSpec> = {
  grid: { kind: "grid", tileSize: 24, draw: drawGrid },
  radial: { kind: "radial", tileSize: 24, draw: drawRadial },
  canal: { kind: "canal", tileSize: 24, draw: drawCanal },
  canopy: { kind: "canopy", tileSize: 24, draw: drawCanopy },
  grove: { kind: "grove", tileSize: 24, draw: drawGrove },
  terrace: { kind: "terrace", tileSize: 24, draw: drawTerrace },
  courtyard: { kind: "courtyard", tileSize: 24, draw: drawCourtyard },
  organic: { kind: "organic", tileSize: 24, draw: drawOrganic },
};

/** Map a published Copperhead `CityMorphology` slug to a cartographic pattern family. */
export function patternKindForMorphology(morphology: unknown): PatternKind {
  if (typeof morphology !== "string") return "organic";
  return MORPHOLOGY_TO_PATTERN[morphology] ?? "organic";
}

function accentColorFor(kind: PatternKind, base: string | number[], ink: boolean): string {
  if (kind === "canal" && !ink) return "rgba(82, 142, 184, 0.36)";
  if (kind === "grove" && !ink) return "rgba(96, 138, 72, 0.28)";
  return shadeColor(base, ink ? -22 : -26, ink ? 0.22 : 0.24);
}

/** Build a cached cartographic roof-grain CanvasPattern for a city ground tract, falling back to flat colour when canvas is unavailable. */
export function cityGroundPattern(
  baseColor: string | number[],
  morphology: unknown,
  density: unknown,
  ink: boolean
): ColorLike {
  const flat = typeof baseColor === "string" ? baseColor : asString(baseColor);
  if (typeof document === "undefined") return flat;
  const kind = patternKindForMorphology(morphology);
  const dens = typeof density === "number" ? Math.round(density * 4) : 2;
  const key = `${flat}|${kind}|${dens}|${ink ? 1 : 0}`;
  const cached = patternCache.get(key);
  if (cached !== undefined) return cached;

  const canvas = document.createElement("canvas");
  const spec = PATTERN_SPECS[kind];
  canvas.width = spec.tileSize;
  canvas.height = spec.tileSize;
  const ctx = canvas.getContext("2d");
  if (!ctx) return flat;

  ctx.fillStyle = flat;
  ctx.fillRect(0, 0, spec.tileSize, spec.tileSize);
  const alpha = Math.min(0.42, Math.max(0.14, 0.14 + dens * 0.06));
  const shade = shadeColor(baseColor, ink ? -28 : -36, alpha);
  const accent = accentColorFor(kind, baseColor, ink);
  spec.draw(ctx, spec.tileSize, shade, accent);

  const pattern = ctx.createPattern(canvas, "repeat") ?? flat;
  patternCache.set(key, pattern);
  return pattern;
}
