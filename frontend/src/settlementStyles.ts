import { Circle, Fill, RegularShape, Stroke, Style, Text } from "ol/style.js";
import type { LayerStyle } from "./types";
import type { RenderFeature } from "./renderFeature";

function effectiveRole(feature: RenderFeature): string {
  const role = feature.attributes.settlementRole;
  if (typeof role === "string" && role) return role;
  const tier = feature.attributes.tier;
  return typeof tier === "string" ? tier : "";
}
export function settlementPriority(feature: RenderFeature) {
  const role = effectiveRole(feature);
  return (roleRank[role] ?? 2) * 1e9 + Math.max(0, Number(feature.attributes.population ?? 0));
}
const roleRank: Record<string, number> = {
  capital: 7,
  metropolis: 6,
  regionalCapital: 5,
  city: 4,
  town: 3,
  marketTown: 3,
  village: 2,
  outpost: 1,
  camp: 1,
};
/** Creation-profile publication owns feature eligibility; zoom never reveals latent towns. */
export function settlementStyle(feature: RenderFeature, layer: LayerStyle) {
  const role = effectiveRole(feature);
  const prominent = role === "capital" || role === "metropolis";
  const people = Number(feature.attributes.population ?? 0);
  const deserted = ["abandoned", "ruined"].includes(String(feature.attributes.status));
  const color = deserted ? "#786f61" : layer.color;
  const radius = settlementRadius(role, people);
  const symbol = {
    radius,
    fill: new Fill({ color: deserted ? "#ede6d0" : color }),
    stroke: new Stroke({ color: "#293b3a", width: prominent ? 2 : 1.5 }),
    declutterMode: "declutter" as const,
  };
  return new Style({
    zIndex: settlementPriority(feature),
    image: settlementSymbol(symbol, role, deserted),
    text: layer.labels
      ? new Text({
          text: feature.name,
          offsetY: -radius - 9,
          font: settlementFont(role),
          fill: new Fill({ color: "#263b39" }),
          stroke: new Stroke({ color: "#f4ecd6", width: 3 }),
        })
      : undefined,
  });
}
function settlementRadius(role: string, people: number) {
  if (role === "capital") return 8;
  if (role === "metropolis") return 7;
  if (role === "regionalCapital" || role === "city") return 6;
  if (role === "outpost" || role === "camp") return 3.5;
  return Math.min(5.5, 2.5 + Math.log10(1 + people) * 0.6);
}
function settlementFont(role: string) {
  if (role === "capital") return "600 14px system-ui";
  if (role === "metropolis") return "600 13px system-ui";
  if (role === "regionalCapital" || role === "city") return "600 12px system-ui";
  if (role === "outpost" || role === "camp") return "11px system-ui";
  return "12px system-ui";
}
function settlementSymbol(
  symbol: ConstructorParameters<typeof Circle>[0],
  role: string,
  deserted: boolean
) {
  if (role === "capital")
    return new RegularShape({ ...symbol, radius: 8, points: 5, radius2: 3.5 });
  if (role === "metropolis") return new RegularShape({ ...symbol, radius: 7, points: 6, angle: 0 });
  if (role === "regionalCapital")
    return new RegularShape({ ...symbol, radius: 6, points: 4, angle: 0 });
  if (deserted)
    return new RegularShape({ ...symbol, radius: 5, points: 4, radius2: 0, angle: Math.PI / 4 });
  if (role === "outpost")
    return new RegularShape({ ...symbol, radius: 3.5, points: 4, angle: Math.PI / 4 });
  return new Circle(symbol);
}
