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

/** Ecological regimes and articulated stands of the current generator's biomes layer, by feature kind. */
export const regimeFamilies = [
  { kind: "rain-forest", name: "Rain forest", color: "#2f7d4a" },
  { kind: "seasonal-forest", name: "Seasonal forest", color: "#4f8d55" },
  { kind: "needleleaf-forest", name: "Needleleaf forest", color: "#3e6e5a" },
  { kind: "woodland", name: "Woodland", color: "#6f9a54" },
  { kind: "grassland", name: "Grassland", color: "#afbd74" },
  { kind: "scrub", name: "Scrub", color: "#b9b27a" },
  { kind: "coastal-heath", name: "Coastal heath", color: "#a39a7e" },
  { kind: "desert", name: "Desert", color: "#ddc78d" },
  { kind: "tundra", name: "Tundra", color: "#a7b1a0" },
  { kind: "alpine", name: "Alpine ground", color: "#b5b0a6" },
  { kind: "wetland", name: "Wetland", color: "#78a28e" },
  { kind: "fungal-forest", name: "Fungal forest", color: "#9a6fa8" },
  { kind: "fungal-mire", name: "Fungal mire", color: "#a67f9c" },
  { kind: "fungal-colony", name: "Fungal colony", color: "#885d9b" },
  { kind: "clearing", name: "Clearing", color: "#c9cf93" },
  { kind: "scar", name: "Disturbance scar", color: "#9c7e65" },
] as const;

/** The landscapes Copperhead places, in the colours its living cover is drawn in. */
export const landscapeFamilies = [
  { kind: "giant-forest", name: "Giant forest", color: "#1f7a6c" },
  { kind: "conifer-forest", name: "Conifer forest", color: "#4d7470" },
  { kind: "broadleaf-forest", name: "Broadleaf forest", color: "#6f9a54" },
  { kind: "dry-forest", name: "Dry forest", color: "#94994f" },
  { kind: "rainforest", name: "Rainforest", color: "#1f6b3c" },
  { kind: "swamp-forest", name: "Swamp forest", color: "#3a8580" },
  { kind: "mangrove", name: "Mangrove", color: "#3f9a8c" },
  { kind: "reed-marsh", name: "Reed marsh", color: "#66b5a6" },
  { kind: "salt-marsh", name: "Salt marsh", color: "#94cbbc" },
  { kind: "peat-bog", name: "Peat bog", color: "#5f6f6c" },
  { kind: "sand-sea", name: "Sand sea", color: "#e6a65a" },
  { kind: "stone-desert", name: "Stone desert", color: "#b97450" },
  { kind: "salt-desert", name: "Salt desert", color: "#efe6d8" },
  { kind: "cold-desert", name: "Cold desert", color: "#d0ae92" },
  { kind: "cactus-country", name: "Cactus country", color: "#b99a4e" },
  { kind: "steppe", name: "Steppe", color: "#d9c468" },
  { kind: "cold-steppe", name: "Cold steppe", color: "#c3bb80" },
  { kind: "giant-grassland", name: "Giant grassland", color: "#a5c33f" },
  { kind: "savanna", name: "Savanna", color: "#cfa53f" },
  { kind: "heath", name: "Heath", color: "#95718f" },
  { kind: "tundra", name: "Tundra", color: "#a5a9ae" },
  { kind: "mushroom-forest", name: "Mushroom forest", color: "#b9478f" },
  { kind: "mushroom-mire", name: "Mushroom mire", color: "#7748a0" },
  { kind: "dry-mushroom-country", name: "Dry mushroom country", color: "#de6474" },
  { kind: "frostcap-ground", name: "Frostcap ground", color: "#a59ae0" },
] as const;

/** Stretches of ground Copperhead outlines, in the colours its soil is drawn in. */
export const soilFamilies = [
  { kind: "salt-crust", name: "Salt crust", color: "#f4eee6" },
  { kind: "peat", name: "Peat", color: "#4a372c" },
  { kind: "black-earth", name: "Black earth", color: "#322c27" },
  { kind: "bottomland", name: "Bottomland", color: "#7a9a55" },
] as const;

/** The kinds a layer colours by, if it colours its features by kind. */
export function kindFamilies(layerId: string) {
  const id = layerId.replace(/^vector:/, "");
  if (id === "ecology") return biomeFamilies;
  if (id === "biomes") return [...regimeFamilies, ...landscapeFamilies];
  if (id === "soils") return soilFamilies;
  return null;
}
