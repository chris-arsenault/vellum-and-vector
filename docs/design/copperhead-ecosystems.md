# Ecosystems in Copperhead

Proposed design for the stage recorded in
[ADR 0037](../adr/0037-ecosystems-own-soil-and-living-cover.md). The mechanism
runs in [Noise Lab](noise_lab/README.md#ecosystems). It is not a World stage yet.

One process settles soil, biome and vegetation together. It runs after
[Water](copperhead-hydrology.md#water-in-copperhead) and before Natural Wonders.

## A world of particular places

The world holds a limited number of landscapes that each exist once: the steppe
under the Aurora, the mushroom forest on old ash. They are placed features and
leave much of the land alone.

- **Seven families.** Forest, jungle, swamp, desert, grassland, moor and
  mushroom. Each has two or three great places and four to six lesser ones.
  Lesser places gather round the great ones, with an occasional stray far off.
- **One difference each.** Soil and rock, weather, water, relief or magic sets
  a place apart. No other place in its family shares that difference, and it
  has to be unusual for the kind. Without one, nothing is placed.
- **Sizes are drawn.** Each family gets a share of the land and divides it
  steeply. A place grows from its seat over the ground that suits it best until
  it reaches its size. Rivers and steep ground slow it. Ground its kind cannot
  live on stops it.
- **Margins are country too.** A place's growth thins inside its border and
  carries on as outliers beyond. It lends neighbours its shade, rain, sand,
  salt and wet ground, and wind carries the weather further. The land between
  two places is then settled again, favouring growth that mixes their parts.
- **Quiet land.** Between 40 and 50% of the land is common growth with no
  outline or name. Open grass and woods take turns across it, and the ground
  shows through: meadow on lime, pine and heath on sour sand, wet woods and
  reeds along rivers.

Soil, climate and living cover are equal partners. All three decide where a kind
can live, any of them can make a place unique, and all three blend at a border.

Real mechanisms are still pushed hard. Closed growth raises its own rain and
bare ground loses it. Desert holds ground as a competitor. Giant forest, giant
grassland and mushroom forest each depend on special ground.

## How ground gets its living cover

This judges what each cell could carry. Places read it when they choose their
seats, and the margins and quiet land are settled by it directly.

1. **Read the bare ground.** Rock, river and ice deposits, water, climate and
   magic give each cell its loose depth, texture, mineral food, salt, drainage
   and buried water. Windblown silt is the one material this process moves.
2. **Test every ecosystem on the soil and under the sky it would make.** Growth dries the ground
   or keeps it wet, feeds it or sours it, shades it and carries fire. An
   ecosystem can _start_ where bare ground admits it, or in the wake of growth
   that can. It _lasts_ where no rival gets a foothold on its soil and clearly
   outgrows it.
3. **Settle the ground that several could keep.** Fronts spread from the
   places only one can hold. Rivers and steep ground slow them. A front stops
   at ground its ecosystem cannot keep.
4. **Read everything from the winner.** Its name is the biome. Its own soil is
   the soil. Its parts describe the vegetation.

Soil is worked out in closed form from the ground each time. Reopening or
refining a map never adds a second layer of peat.

## Ecosystems are composed

An ecosystem is what dominates, how it copes and what grows beside it.

| Part               | Choices                                                                                                             |
| ------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Dominant           | Trees, grass, shrubs, moss, reeds, fungi, desert                                                                    |
| Coping             | Sod, evergreen, leaf-dropping, needled, deep-rooted, cold-hardy, water-storing, flood-rooted, salt-rooted, towering |
| Coping, for desert | Wind-driven, stone-paved, salt-bound, frost-split                                                                   |
| Companion          | Grass, moss, shrubs, fungi, bare ground                                                                             |

Each part changes a shared set of traits. Each dominant lists the parts it can
take. Familiar combinations have names, such as steppe or mangrove. The scarcest
need decides growth, so plenty of rain never makes up for salt.

Some pairs of parts do more together, at a cost. Herds keep hot dry woodland open
as savanna. The tallest forest needs cool, even years and deep, fed ground.

Mushrooms show why composition matters. Towering fungi build a forest on their
own fallen caps in mild, moist country. Flood-rooted fungi feed on litter
drowned where trees starve. Water-storing fungi live on a buried river or on
Greenwood roots and need almost no rain. Frostcaps keep to
cold margins. They share a dominant and differ in ground, soil and form.

## Character and authored wishes

Each world leans towards some families and gives them more land. Luck varies
across the land between places, which keeps climate borders from following lines
of latitude.

An author's wish gives a family more of the world. Cold, thirst and salt still
apply. The earlier lab study also gives one continent to a chosen growth and
reports what kept it from the rest of the land.

## Magic

Climate and water already carry Aurora cooling, Pressure storms and Greenwood
springs. Read them once. Further effects belong to the
[magic catalogues](../../python/src/atlas/generation/copperhead/catalogues/magic/)
and World applies them with Hallowed protection.

- Fire-hardened rock resists breakdown and leaves deep pockets between ribs.
- Dissolved Salt follows connected wet ground and gathers where water dries.
  Ordinary saline soil stays distinct from a magical Salt occurrence.
- Greenwood supplies buried water and dead matter, and its live roots hold a
  mantle on a bank that would otherwise slip.

## On the map

**World.** Publish the places and the rare soil lands: black earth, bottomlands,
peat and salt flats. Quiet ground answers inspection without an
outline. The surface colouring and the published edges come from one result.

**Region.** Keep the parent's places and show the parts inside them, such as a
darker heart or a strange corner. Add treelines, riverside woods, wet
hollows, clearings, scars and vegetation age. Hillside soil movement belongs
here, because world cells are kilometres wide. A supply of silt from outside
the crop still reaches it, and floodwater never crosses a divide.

[Biogeography](generation-v2/directions.md) adds species afterwards. Map
segmentation can read the landscapes and supplies nothing to this process.
