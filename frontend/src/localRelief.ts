export type HeightRange = [number, number];
export const localLand = ["#3b584c", "#759677", "#bec08d", "#dec59e", "#f8f0d9"];
export const localSea = ["#274a69", "#3e6b8a", "#5a90a6", "#84b1bd", "#c0d8d7"];

/** Keep the sea datum and avoid stretching sub-metre noise to the whole palette. */
export function tintDomain([low, high]: HeightRange, sea: boolean): HeightRange {
  const lo = sea ? low : Math.max(0, low);
  const hi = sea ? Math.min(high, 0) : high;
  const mid = (lo + hi) / 2,
    half = Math.max(1, hi - lo) / 2;
  return [mid - half, mid + half];
}
