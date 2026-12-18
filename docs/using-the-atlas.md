# Using the atlas

## Creating a map

**New world** opens map setup. **Copperhead** is the default and supports
continental and regional geology. Choose **V2** on a V2-enabled server for
later stages, local ground, geographic instructions or adoption of authored coasts.
Open **My maps**
on the hosted server or **Server maps** on the LAN to see which generator
created a map. A refined region keeps its parent's generator.

Choose dimensions, a seed, the latitude range
and projection, and whether longitude wraps. **Resolution** shows the physical
cell area and estimated cell count for Draft, Standard or Fine. Choose the resolution for each map. Choose the geology
settings and a name, then click **Generate**.

- In the hosted workspace, follow the [generation job](#saving-the-library-and-jobs)
  and choose **Open map** once a revision is available.
- On the LAN, the server publishes the initial map and the editor opens the
  **Generation** sidebar.

For hand drawing and GIS editing, choose **New map** to create an empty
authored map on either server.

### Working through stages on the LAN

Copperhead has a single continental geology stage. Its four steps end with
the finished terrain. Use **Layers** to inspect rock, crust, tectonic
systems, landforms and the seven magic fields. A regional map retains the
generation state of the parent revision it was drawn from.

The V2 sidebar lists geology, then magic
foundations, climate, hydrology, magical landscapes, ecology and civilization, or urban
and street composition on a local map. Generation pauses after each stage so the map
can be inspected. **Run** on the next stage runs it. **Reroll** rolls a stage that has
run again with the same settings. Rolling or changing a stage returns every later stage
to pending, keeping its settings. **Undo last change** brings back the map from before
the change.

**Settings…** opens a stage's settings. Geology's settings hold the seed and the steps
Continents, Geological structure, Landforms and Elevation, and dock beside the map. Open
a step to edit its settings and apply them, or to reroll it. Choose one of a step's
shapes from its list or by clicking it on the map to keep it through rerolls, redraw its
coast, add a hotspot or fault, or reshape it. Under Elevation, click the map to set a
height at a point. A later stage's settings list its processes, each with its own
settings and reroll. Use **Layers** to inspect the resulting geography and the
published climate fields. Refining a selection opens setup for a child of the selected
map.

In V2, when the map a child was refined from has changed or gained a stage since, the child's
sidebar names what changed. **Refresh from parent** redraws what depends on it and keeps
the child's pins, instructions and settings.

In the Hydrology step, **Add geographic instruction** can name a river near a point,
inside a landmass or along a sketched course. Draw a course downstream to its outlet.
River settings also accept tributary connections and requirements for a shared river,
a confluence or waterways flanking a site.

On an authored world or region, **Generate from authored coasts** copies the drawn land
polygons into a new map as pinned inputs.

**Add geographic instruction** in a Generation step lets you name a feature before it
exists. For example, open **Landforms**, choose **Mountain range** and select **On a new
island**. Apply the instruction once. Continents finds open water and builds the island,
Geological structure supplies its rock, and Landforms generates the range on it. Both
instructions appear under their owning steps and can be edited there.

Choose **Sketch a course** to guide a range, valley or volcanic belt. **Mark an area**
can specify a search region for a feature, the extent of a rock province, or an area of
high or low country. **Inside a feature** and **Between two features** follow the
referenced geography when it changes. A required instruction reports a conflict if
generation cannot meet it. **Allow another location** gives generation permission to
try a different site. The instruction shows which placement succeeded.

A step reroll varies generated detail. **Reroll placement** searches again for a
flexibly placed feature. For an existing range, valley or plateau, **Keep height through
rerolls** preserves its height while its shape can vary. Use **Keep through rerolls**
to retain the whole feature.

## Sidebar

The editor's right sidebar follows the current task:

| Current task      | Sidebar content                                                                        | Next action                                     |
| ----------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------- |
| Explore the map   | Map name, area and previously chosen regions                                           | Choose a region or click a feature              |
| Inspect a feature | Feature information, origin and relationships                                          | Use its boundary or choose a surrounding region |
| Inspect a region  | Extent, current detail and child regions                                               | Refine this region or choose a smaller one      |
| Choose an outline | Existing-boundary, custom-outline and dividing-line tools with instructions            | Preview and keep the region, or cancel          |
| Refine a region   | Inherited context, detail setting, optional variation settings and generation feedback | Generate detail or return to the region         |

World setup, manual authoring and library workspaces are outside this sidebar. Boundary
tools appear during outline selection. Refining creates the child map, opens it and
shows a modal over it with only editable settings.

## Toolbar and inspection

The toolbar has three groups. **View** holds **Pan** and **Inspect**. With **Inspect**,
click the map and a menu lists every feature at that point plus **Numerical
substrate**; choosing one shows only that item in the right-hand pane. A feature shows
its properties, origin and relationships; settlements also show their residents and the
peoples, tongues and faiths among them, why they stand where they do, the realm they
hold with and whether they are its capital, what they do, send out and bring in and
with whom they trade, and where their ways lead. The numerical substrate explains the place: the map
colour and its class, the biome and any magic system behind it, with the stored values
of each cell size folded underneath. **Registry** searches the open map's published
geography.

Living things and notable places are read from a feature's properties:

- **Tier** says whether the feature's kind is everyday, rare or singular.
- **Individual** appears on a feature raised to an individual, with its own name: a
  great mountain, a first city, a named dragon in its lair.
- **Species** lists the living things a feature holds. A biome region lists its
  dominant plants and fungi and the animals that range it, a lair or grove its holder. Each entry gives the species' name, kingdom,
  traits and its chain from lineage to form.

Lairs, groves, herd grounds and rookeries are named places on the **Wildlife**
layer; great peaks are named on **Landforms**. Properties are shown as stored, so a
species list reads as text with its identifiers.

**Select a region by** holds the ways to outline a region: **Click boundary**, **Draw
polygon** and **Draw freehand**. In **Click boundary**, Shift+drag a line across a
boundary to split it, then click the part on the side you want. Real-scale maps add
**Map tools** (**Measure**, **Edit map**).

Double-click or press Enter to finish a polygon outline. Escape cancels the unfinished
selection. Hold Space to pan, or choose **Pan** for drag navigation.

## Regions and refinement

Choose **Regions** to explore a smaller geographic subject. Use an existing boundary,
trace a custom outline, or combine a dividing line with rivers, shores and the current
boundary. Each tool explains its map interaction. Right-click a selection to refine it
into finer geography; keeping the outline as a named region first is optional. A
feature's **Use boundary as region** action enters the same flow. Point features offer
selection of a surrounding geographic region.

Regional detail controls terrain spacing. Optional settings hold the detail seed and
inclusion of inherited magical geography, settlements and routes. Refinement retains
completed history and connected parent geography. Choosing a region alone does not
generate detail. Regions nest to any useful geographic depth, without fixed ranks or
changing into city, site or interior map types. Use the breadcrumbs and region hierarchy
to move between them.

Generated World and Region maps are read-only. Real-scale maps add their own GIS
authoring ([ADR 0016](adr/0016-real-scale-maps.md)), and an authored map of any level
starts blank and is drawn by hand with the same commands
([ADR 0019](adr/0019-authored-maps.md)).

## Appearance and layers

Every map opens with its feature layers off; turn layers on under **Layers** or choose
a layer preset.

Open **Appearance** to switch between the **Surface**, **Topographic** and **Relief**
base maps. Surface, the default, paints natural and magical surface classes under the
hillshade with a legend in the terrain appearance panel; generated magic places draw
with a colour and mark per feature rule, so a hot spring, a vent and an Aurora field are
distinguishable without switching presets. Living landscapes a magic system makes
through its own forcing appear as surface classes and named biome regions: Fire's ember
groves and thaw meadows, Aurora's rime forests and glow-lichen barrens, and the fog
heath and moss forest on a coast facing a Pressure upwelling front.

The compact drawer floats over the map and closes when you finish. **Layers** holds
visible features and overlays. **Add overlay** opens a separate floating chooser with
searchable theme groups. **All fields** includes diagnostic channels. Checked fields
stay in the overlay stack even when hidden; uncheck them in the chooser or use Remove to
take them out of the stack. Active rows provide visibility, opacity and move-up/down
buttons. Expand a row for its legend, or use its settings icon to edit the palette,
scale and range in place. Biome legends show category names and colors. **Features**
lists the map's layers, each a subject, in the order readers meet them: Land and
coasts, Landforms, Rivers, Lakes, Ice, Oceans and seas, Biomes, Soils, Wildlife, Magic,
Settlements, Routes, Landmarks, Buildings, Plots and land use, Structures, Realms and
Peoples, with Objects, Hex grid and Caves on real-scale maps. Open a layer for its
groups and feature types with counts: Rivers holds its rivers, springs, falls, river
plains, mouths and drowned valleys together; Soils holds soil landscapes, each with its
rock and deposit, and the named soil lands — black earth,
bottomlands, ashlands, moors, salt flats, heaths and red earth; Magic groups its landscapes by craft and
where crafts meet; Peoples holds peoples, traditions, faiths, language families and
their dialects, each dialect saying what set it apart (a strait, a range, a refuge or
distance). Filter by name, or show empty types when preparing to author them.

Each layer's **Style** button opens contextual appearance controls. Vector
styles include common color, width and label settings; **Advanced symbol rules** opens
GeoStyler. Fields support color ramps, linear or signed logarithmic scaling, and display
ranges. Missing coverage is transparent, while measured zero remains visible. The
**Adjust terrain appearance** icon beside the base choices controls lighting,
exaggeration and contour interval. These display settings do not change the geography.

## Views, drawn maps and sheets

**Views** holds saved compositions. Views retain the geographic subject, base, field
overlays, vector styles and cartographic finishing together. **Save map view** creates a
separate composition; opening it restores its subject and appearance.

For a drawn map, choose **Appearance → Drawn map** on the current map or a region
selected through **Regions**. Choose an ink-and-wash or monochrome treatment and a
physical, political, cultural or infrastructure subject. Terrain illustrations use
existing relief, water and woodland geography. The selected region supplies the map
footprint and ancestry; choosing a region or changing the drawing never generates finer
geography.

Political maps distinguish sovereign territory from optional control and claims.
Generated shared borders use a common rounded depiction, and land washes stop at
physical shorelines. Biomes combine distinct washes with tree, grass, reed, dune or rock
motifs; named landmarks and sites have their own symbols. Fault traces are optional
geological detail. Under **Layers**, **Social distributions** adds independent cultural,
language and religious hatches and population dots. Several distributions can coexist
on the same map.

**Map → Sheet** supplies a title, frame, legend, compass and scale. **Download map
PNG** renders the same composition at the chosen image dimensions entirely in the
browser. Export excludes selection highlighting and editor controls. The raster
investigation presentation remains available for numerical fields and advanced GIS
symbol rules. GIS and map-image exports download local files.

## Saving, the library and jobs

Open **My maps** in the hosted workspace or **Server maps** on the LAN.
The library groups worlds with their refined regions. View preferences save
automatically on the server. You can open, inspect and export a published
map even when the inputs needed to continue generation are unavailable.

**Earlier browser-only saves** stay in the browser profile that created them.
The editor no longer opens those saves. It does not upload, convert or delete
them. Maps already stored on a server remain available there.

**Hosted generation** continues when you close the tab. The **Generation jobs**
banner shows recent jobs, their progress and any failure message. Choose
**Cancel** to stop a queued or running job. **Open map** appears when a
published revision is available. If a later stage fails, the last published
revision remains available.

**LAN generation** uses an interactive workspace on the server. Restarting
the service discards unpublished candidates. Reopen a published map to
continue from its saved generation inputs.

## Catalogues

**Catalogues**, on the welcome screen and in the map header, opens the catalogues the
atlas draws from, with or without a map open. The left column groups them; search narrows
both the catalogues and their items. Choose a catalogue to read every item, or an item to
read it alone. Each fact shows its meaning beneath it, with its unit in the label. A
linked name opens the item it refers to, and **Referred to by** lists the items of other
catalogues that name this one.

A catalogue marked **odds** is drawn by weight. Its page opens with the inputs it is
weighed against, set to a typical case, and the share each item would take. Change an
input to see the shares move. **Typical case** restores the start. A catalogue weighed
in more than one place has a tab for each.
