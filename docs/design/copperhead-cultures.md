# Peoples and culture in Copperhead

Peoples and independent faiths develop through substantive pre-history over the planet's
sampled physical environments, then wipe territorial placement into a **non-geolocated
world roster** for downstream stages (settlements, roads, realms, and cities).

The stage runs after Resources and before Natural Wonders. Its code lives in
[`processes/cultures`](../../python/src/atlas/generation/copperhead/processes/cultures/),
its immutable products in
[`products/cultures`](../../python/src/atlas/generation/copperhead/products/cultures/),
and its physical/domain laws in
[`catalogues/cultures`](../../python/src/atlas/generation/copperhead/catalogues/cultures/).

## Substantive pre-history, non-geolocated output

[Sampling](../../python/src/atlas/generation/copperhead/processes/cultures/sampling.py) reads
the finished physical world as habitable country samples (climate, relief, soil fertility,
forests, stone, metal, clay, coast, rivers, beasts, and all seven magic fields) linked by
natural pre-road terrain-cost distances (`travel_km`).

Pre-history runs across bounded eras over those samples so every emerging culture and faith
is grounded in *this* planet's climates, coastlines, mountain ranges, resources, and magic.
Once pre-history completes, territorial blobs and proto-capitals are **wiped**:

- `Cultures.roster` holds the non-geolocated cast of evolved peoples, each classified by an
  Age-of-Discovery `PresenceRole` (`cosmopolitan`, `regional`, `diaspora`, `isolationist`),
  with standout `hooks` relative to the world cast.
- `Cultures.faiths` holds first-class independent religious traditions shared across peoples.
- `Cultures.gone` holds named historical substrate peoples (conquered, absorbed, or united)
  available for multi-layered provinces and cities in later stages.
- `Cultures.ties` records historical contact relationships (trade, war, sworn markets,
  shrines, kinship) as priors for downstream networks.
- Only `ISOLATIONIST` enclaves and explicitly authored `OriginRequest` pins retain a soft
  ancestral `HearthHint` coordinate (`Cultures.origins`). Later stages place cities, ports,
  roads, and realms on the full high-resolution grid first, then populate them from this
  roster (cosmopolitan major cities hosting many cultures, mixed provinces, and single-culture
  homelands reserved for isolationist peoples).

## Pure peoples and emergent Affinity

Cultures have **no predefined racial stat blocks or morphologies**. Every people carries an
emergent, heritable habitat `Affinity` (warmth preference and tolerance, aridity, water bias,
elevation bias, resource specializations, and cultural inertia) seeded from its ancestral
country, inherited by offshoots, and reshaped each era by its institutions, trade, war, and
faith.

## Explicit 9-stage per-era DAG

Within each era, [`chain.py`](../../python/src/atlas/generation/copperhead/processes/cultures/chain.py)
runs nine ordered stages simultaneously across all living peoples. Every sub-process uses
three-octave correlated cultural noise (`Luck.wave` via `atlas-chance`) so histories drift
smoothly rather than jittering independently per era.

| Stage | Module                                                                                     | Role in the DAG                                                                                                                                                     |
| ----- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | [`livelihood.py`](../../python/src/atlas/generation/copperhead/processes/cultures/livelihood.py) | Evaluates seven polymorphic livelihoods (`domains.py`) from country + `Affinity`, deriving shares, techniques, density, crowding, storage, mobility, and bad-year risk. |
| 2     | [`magic.py`](../../python/src/atlas/generation/copperhead/processes/cultures/magic.py)     | Evaluates all seven magical crafts (`domains.py`) from local media, livelihood, and rival/doctrinal taboos (`practised`, `tolerated`, `refused`, pervasive craft). |
| 3     | [`relations.py`](../../python/src/atlas/generation/copperhead/processes/cultures/relations.py) | Advances bilateral trade, brokers, war posture, raiding, mounted combat, refuge, and defense-doctrine fortification across contact ties.                            |
| 4     | [`authority.py`](../../python/src/atlas/generation/copperhead/processes/cultures/authority.py) | Advances cultural political tendencies (`council`, `chiefs`, `lords`, `officers`), administrative reach, revenue, labor custom, and decoupled social stratification. |
| 5     | [`faith.py`](../../python/src/atlas/generation/copperhead/processes/cultures/faith.py)     | Advances first-class independent `Faith` entities: distance-damped cross-border spread with overextension drag, institutional reforms, schisms, sacred seats, minorities, and burial rites. |
| 6     | [`society.py`](../../python/src/atlas/generation/copperhead/processes/cultures/society.py) | Advances kinship descent, inheritance division, domestic architecture (`walls`, `grouping`, `guard`, floor area), homeland closure, and NameForge language drift, blends, and second tongues. |
| 7     | [`diffusion.py`](../../python/src/atlas/generation/copperhead/processes/cultures/diffusion.py) | Reshapes `Affinity` from upstream institutions, defensibility, trade, and faith (e.g., highland citadels vs. maritime corridors, mercantile resource focus).        |
| 8     | [`diffusion.py`](../../python/src/atlas/generation/copperhead/processes/cultures/diffusion.py) | Runs multi-substep conductance-scaled graph-Laplacian reaction-diffusion across contact ties, with hostile-border polarization and terrain-feasible technique borrowing. |
| 9     | [`lineage.py`](../../python/src/atlas/generation/copperhead/processes/cultures/lineage.py) | Scales population count continuously from `survey.room`, running farthest-point founding, spaced multi-generation splits, and conquest/tributary/marriage merges that preserve named substrates and minority faiths. |

## Cultural tendencies vs. sovereign nations

`Authority`, `WarProfile`, and `TradeProfile` on a `People` describe **cultural institutional,
martial, and commercial tendencies** (priors for later realm and trade stages), not sovereign
nation-state borders. One culture can span multiple rival states, and one empire in M3/M4 can
rule multiple cultures.

## First-class faiths

Each `Faith` in `Cultures.faiths` is an independent entity with its own lineage (`origin`,
`seat`, `parent`, `schism_cause`), concrete sacred focus (`ancestors`, `place`, `fortune`,
`hero`, `craft`, `ruler`, `covenant`), admission (`birth`, `local`, `open`, `missionary`),
clergy order (`lay`, `elders`, `monastic`, `hierarchy`), posture (`syncretic`, `tolerant`,
`orthodox`, `militant`), and burial rite. Peoples hold normalized share mixes (`FaithProfile.shares`)
so minorities, shared cross-cultural religions, pilgrimages, and schism sects coexist naturally.

## Cast salience, lineage, and naming

[`__init__.py`](../../python/src/atlas/generation/copperhead/processes/cultures/__init__.py)
selects **up to 8 high-contrast Major Pillars** balancing prominence, 28D domain-space
separation, root-family diversity, and livelihood diversity, alongside all minor offshoots,
variations, and named historical substrates.

Every living culture, ended substrate, and independent faith receives a guaranteed-unique
**NameForge** name (`atlas_native.culture_names`) driven by its voice profile, phonological
`drift` (`lenition`, `fortition`, `raise`, `open`, `palatalize`, `apocope`), conquest
`substrate`, and partner contact `blend`.

## Nine-part contract for downstream stages

Downstream stages read structured typed fields directly off `People`, `Placed`, and `Faith`
(with no separate translation layer):

1. **Identity, lineage & `Affinity`** — root, parent, split cause, merged substrates, habitat/resource biases, `PresenceRole`, and standout `hooks`.
2. **Homeland** — attachment, closure, ranging, emigration, and soft ancestral `HearthHint`.
3. **Livelihood** — provisioning mix, techniques, density, crowding, storage, mobility, and bad-year risk.
4. **Trade & neighbors** — openness, brokerage, exports/imports, and historical contact links.
5. **Authority & labor** — political form, levels, reach, revenue habit, labor regime, and stratification.
6. **War** — martial stance, frequency, riding, standing force, refuge, fortification, and rivalries.
7. **Faith & dead** — primary and minority `Faith` shares, clergy holdings, pilgrimage draw, and burial rite.
8. **Magic practice** — practised, tolerated, and refused crafts plus pervasive urban craft.
9. **Language & built form** — NameForge voice profile, drift, substrate, contact blends, trade/liturgical tongues, house walls, plan, grouping, guard, kinship descent, and inheritance.
