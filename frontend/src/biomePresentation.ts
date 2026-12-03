/** Named biome regions, by the feature kind of the rule that outlines them. */
export const biomeFamilies = [
  { kind: "forest", name: "Forest", color: "#4f8d55" },
  { kind: "grassland", name: "Grassland", color: "#afbd74" },
  { kind: "wetland", name: "Wetland", color: "#83a794" },
  { kind: "barren", name: "Barren land", color: "#ddc78d" },
  { kind: "ember", name: "Ember grove", color: "#6f9f3c" },
  { kind: "thaw", name: "Thaw meadow", color: "#a9c86f" },
  { kind: "rime", name: "Rime forest", color: "#7d98a4" },
  { kind: "glow", name: "Glow-lichen barrens", color: "#b9d4d6" },
  { kind: "fog", name: "Fog coast", color: "#9db3a1" },
  { kind: "deepwood", name: "Deepwood", color: "#2f6b3a" },
  { kind: "wending", name: "Wending fen", color: "#6e9a7c" },
  { kind: "well", name: "Well meadow", color: "#9cc26a" },
  { kind: "barrow", name: "Barrow heath", color: "#9a8f7a" },
  { kind: "pan", name: "Salt pan", color: "#e8e2d2" },
  { kind: "flat", name: "Glass flat", color: "#cfd9e3" },
] as const;

/** Ecological regimes of the current generator's biomes layer, by feature kind. */
export const regimeFamilies = [
  { kind: "rain-forest", name: "Rain forest", color: "#2f7d4a" },
  { kind: "seasonal-forest", name: "Seasonal forest", color: "#4f8d55" },
  { kind: "needleleaf-forest", name: "Needleleaf forest", color: "#3e6e5a" },
  { kind: "woodland", name: "Open woodland", color: "#8ea85e" },
  { kind: "swamp", name: "Swamp forest", color: "#4d7d68" },
  { kind: "forest-region", name: "Named forest", color: "#4f8d55" },
  { kind: "grassland", name: "Grassland", color: "#afbd74" },
  { kind: "scrub", name: "Scrub", color: "#b9b27a" },
  { kind: "coastal-heath", name: "Coastal heath", color: "#a39a7e" },
  { kind: "desert", name: "Desert", color: "#ddc78d" },
  { kind: "desert-region", name: "Named desert", color: "#ddc78d" },
  { kind: "tundra", name: "Tundra", color: "#a7b1a0" },
  { kind: "alpine", name: "Alpine ground", color: "#b5b0a6" },
  { kind: "marsh", name: "Marsh", color: "#83a794" },
  { kind: "fen", name: "Fen", color: "#7c9f84" },
  { kind: "bog", name: "Bog", color: "#8a8d6c" },
  { kind: "salt-marsh", name: "Salt marsh", color: "#9fb3a6" },
  { kind: "marsh-region", name: "Named marsh", color: "#83a794" },
  { kind: "fungal-forest", name: "Fungal forest", color: "#9a6fa8" },
  { kind: "fungal-mire", name: "Fungal mire", color: "#a67f9c" },
  { kind: "fungal-region", name: "Named fungal canopy", color: "#9a6fa8" },
  { kind: "ember-grove", name: "Ember grove", color: "#6f9f3c" },
  { kind: "thaw-meadow", name: "Thaw meadow", color: "#a9c86f" },
  { kind: "rime-forest", name: "Rime forest", color: "#7d98a4" },
  { kind: "glow-lichen-barrens", name: "Glow-lichen barrens", color: "#b9d4d6" },
  { kind: "fog-heath", name: "Fog heath", color: "#9db3a1" },
  { kind: "moss-forest", name: "Moss forest", color: "#4a7a55" },
  { kind: "deepwood", name: "Deepwood", color: "#2f6b3a" },
  { kind: "wending-fen", name: "Wending fen", color: "#6e9a7c" },
  { kind: "well-meadow", name: "Well meadow", color: "#9cc26a" },
  { kind: "barrow-heath", name: "Barrow heath", color: "#9a8f7a" },
  { kind: "salt-pan", name: "Salt pan", color: "#e8e2d2" },
  { kind: "glass-flat", name: "Glass flat", color: "#cfd9e3" },
] as const;

/** The kinds a layer colours by, if it colours its features by kind. */
export function kindFamilies(layerId: string) {
  const id = layerId.replace(/^vector:/, "");
  if (id === "ecology") return biomeFamilies;
  if (id === "biomes") return regimeFamilies;
  return null;
}
