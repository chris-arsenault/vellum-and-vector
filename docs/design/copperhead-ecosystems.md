# Ecosystems in Copperhead

One [process](../../python/src/atlas/generation/copperhead/processes/ecosystems/)
settles soil, biome and vegetation together. It runs after
[Water](copperhead-hydrology.md#water-in-copperhead) and before Natural Wonders.
[ADR 0037](../adr/0037-ecosystems-own-soil-and-living-cover.md) records why.
[Noise Lab](noise_lab/README.md#ecosystems) draws its results.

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

## Detail that belongs to each scale

Each of these works at its own physical size. A map whose cells are larger
than that size sees only what most of each cell holds, so a world, a region and
a finer map agree on average and no rule asks which map it is on.

- **Hillsides.** Loose ground is weathered over a broad stretch and then shared
  out along each hillside. It thins towards its angle of repose and gathers
  where slopes bend into hollows. Live Greenwood roots let it rest on steeper
  ground. Rock baked hard along old Fire conduits holds back its weathering, and
  what does form gathers in pockets between the ribs. Standing water reads the
  slope of the hillside, so flats and hollows wet up.
- **Riverbanks.** River water reaches out across each bank as far as the river's
  size carries it and only a little above the water, so a great river waters a
  broad plain and a narrow strip in a gorge.
- **Stands of different ages.** Fire, wind and slips each clear ground in
  patches of their own breadth and at their own pace. Fire comes from the stand
  and from the country around it, wind throws most where a stand rises above
  lower growth, and slips come on ground near its angle of repose. Ground
  cleared more recently than its growth takes to close holds the strongest
  lower growth that can begin there, with the same magic. The heart of a great
  stand is sheltered from both and grows old until its oldest trees fall. A
  stand's age is the years since the latest of these.

## Ecosystems are composed

An ecosystem is what dominates, how it copes and what grows beside it.

| Part               | Choices                                                                                                             |
| ------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Dominant           | Trees, grass, shrubs, moss, reeds, fungi, desert                                                                    |
| Coping             | Sod, evergreen, leaf-dropping, needled, deep-rooted, cold-hardy, water-storing, flood-rooted, salt-rooted, towering |
| Coping, for desert | Wind-driven, stone-paved, salt-bound, frost-split                                                                   |
| Companion          | Grass, moss, shrubs, fungi, bare ground                                                                             |

Each part changes a shared set of traits. Each dominant lists the parts it can
take. The [catalogue](../../python/src/atlas/generation/copperhead/catalogues/ecosystems/)
holds the parts, the families and what can set a place apart. Familiar
combinations have names, such as steppe or mangrove. The scarcest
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

An author sets how much of the land goes to places, and wishes for more or less
of each family. Cold, thirst and salt still apply. Both belong to the world. A
region keeps the places it was given.

## Magic

Climate and water already carry Aurora cooling, Pressure storms and Greenwood
springs, so this process reads them there. Greenwood roots also supply buried
water and dead matter, and Salt deposits make the ground round them salt.

**Growth takes up magic.** A magic is a fourth part that any dominant can take.
It lifts one limit, adds one need, and changes the form and the ground.

| Magic     | What it lifts                                 | What it costs                        | How it spreads from its site   |
| --------- | --------------------------------------------- | ------------------------------------ | ------------------------------ |
| Fire      | Frost. Growth and rot run fast                | More water, and more fires           | A warm halo, and down rivers   |
| Aurora    | Cold. Growth is slow, sparse and part crystal | Mild winters, where the light drains | Only as far as the light falls |
| Pressure  | Drought, by drinking fog                      | Height                               | Ashore, with the fog           |
| Salt      | Salt ground. The dead stand and never rot     | A starved soil                       | Blown over dry ground          |
| Greenwood | Climate, a little of every limit              | Deep ground, and no way into desert  | Through rooted ground          |
| Hallowed  | Fire, herds and axes                          | It turns every other magic aside     | It keeps to the sanctuary      |

Where two of the first five are both strong they meet, and a meeting has an
effect that neither has alone. Fog on hot stone keeps growth wet and stops
fires. Aurora and Salt together leave nothing able to finish dying.

**It shows in two ways.** A family can choose a magical landscape as one of its
places, great or small, and those keep the same margins as any other. Elsewhere
common growth changes in patches wherever a magic is strong, and the patches
thin out as it fades. Where no magic is felt, nothing changes.

**Veil works differently.** Growth from one mouth of a tear stands round the
other, in the air that comes through with it, so a patch of jungle can stand in
tundra. A tear with no partner opens on one of the world's places. A region
keeps what its parent saw come through.

## On the map

**World.** Places are published in the Biomes layer with what sets them apart.
Stretches of black earth, bottomland, peat and salt crust are published in Soils.
Living cover, its undergrowth, the magic in it, the years since its ground was
last cleared, soil, fertility, standing water and dead matter are surface
fields, so quiet ground answers inspection without an outline. Undergrowth and
stand age show the parts inside a place: a moss floor in one corner of a dry
forest, fungi in another, and an old heart where fire and wind seldom reach. The fields and
the published edges come from one result.

**Region.** A region keeps its parent's places and their identities. Its borders
follow the parent's with bends the parent was too coarse to show. Magic from
beyond the edge comes from the parent. Rivers, banks, wet hollows, hillsides
and clearings are read again at the finer scale, and common country leans
towards what the parent found growing there. Silt and weather from beyond the
edge come from the parent.

[Biogeography](copperhead-biogeography.md) adds animals afterwards. Where they
change the ground, its cover and soil settle again by these same rules. Map
segmentation can read the landscapes and supplies nothing to this process.
