import type { GeologyPreview } from "@atlas/map";

export type HeightRange = [number, number];
export const localLand = ["#3b584c", "#759677", "#bec08d", "#dec59e", "#f8f0d9"];
export const localSea = ["#274a69", "#3e6b8a", "#5a90a6", "#84b1bd", "#c0d8d7"];

export function heightRange(previews: GeologyPreview[]): HeightRange {
  let low = Infinity,
    high = -Infinity;
  for (const preview of previews) {
    preview.heights.forEach((h, i) => {
      if (preview.coverage && !preview.coverage[i]) return;
      low = Math.min(low, h);
      high = Math.max(high, h);
    });
  }
  return low <= high ? [low, high] : [0, 0];
}

/** Keep the sea datum and avoid stretching sub-metre noise to the whole palette. */
export function tintDomain([low, high]: HeightRange, sea: boolean): HeightRange {
  const lo = sea ? low : Math.max(0, low);
  const hi = sea ? Math.min(high, 0) : high;
  const mid = (lo + hi) / 2,
    half = Math.max(1, hi - lo) / 2;
  return [mid - half, mid + half];
}
const rgb = (color: string) => [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
const ramps = [localLand.map(rgb), localSea.map(rgb)];
export function localPainter(range: HeightRange) {
  const domains = [tintDomain(range, false), tintDomain(range, true)];
  return (pixels: Uint8ClampedArray, offset: number, height: number, shade: number) => {
    const side = Number(height < 0);
    const [lo, hi] = domains[side];
    const t = 4 * Math.max(0, Math.min(1, (height - lo) / (hi - lo)));
    const i = Math.min(3, Math.floor(t));
    const colors = ramps[side];
    for (let k = 0; k < 3; k++)
      pixels[offset + k] = colors[i][k] + (t - i) * (colors[i + 1][k] - colors[i][k]) + shade;
  };
}
