//! The record of one geographic feature across map scales (`Subject<D>`) and its persisted set
//! (`SubjectSet<D>`, an ADR 0026 `SpatialSet`), with the lean `SubjectMeta` a published map
//! carries (ADR 0030).
//!
//! A subject is either an open [`Population`] — members of a kind occur here to a budget, none
//! of them an individual yet — or an established individual. An individual's exact place
//! ([`Locus::slack_m`]), the ground it covers ([`Body`]) and its parts stay open until a map is
//! fine enough for the [`Sizes`] that go with them; [`super::resolve`] closes them.
use crate::{
    spatial::{xy, Point},
    store::{
        compact_geometry, compact_id, geometry_bounds, pack::union_bounds, ByteStore,
        ContainerKind, PersistentProduct, SpatialItem, SpatialSet,
    },
};
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use atlas_map::{Bounds, Geometry, Id, MapRelation};
use schemars::JsonSchema;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

/// How strongly a subject's existence and position are locked across refinement passes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Authority {
    /// Discovered by a generation process; stays put within `slack_m` once committed.
    #[default]
    Generated,
    /// Softly requested by an intent; yields only where physical ground forbids it.
    Preferred,
    /// Position-locked by an author or pinned landmark.
    Pinned,
    /// Existence-locked by a map contract or authored requirement.
    Required,
}

impl Authority {
    pub fn is_authored(self) -> bool {
        self >= Self::Preferred
    }

    pub fn locks_existence(self) -> bool {
        matches!(self, Self::Pinned | Self::Required)
    }

    pub fn locks_position(self) -> bool {
        self == Self::Pinned
    }
}

/// Whether a feature stands as a top-level named place or a subordinate mapped constituent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Salience {
    /// Eligible for gazetteer place naming when its `FeatureKindFacts` treatment is `Named`.
    #[default]
    Landmark,
    /// Drawn as mapped geometry and linked via `PartOf`, without minting a top-level place name.
    Subordinate,
}

/// The physical sizes that decide which map answers each open question about an individual.
/// The library compares an extent with what a map can draw and a renown with how much country
/// the map covers; a family never tests the scale itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sizes {
    /// Across the ground the feature covers. A map that can draw this size gives it a body.
    pub extent_m: f64,
    /// How far away it is still the notable thing of its kind. A map that notes this far holds
    /// it as an individual, so a great fall stands on a world map as a place long before any map
    /// can draw its crest, and a ledge on a brook stands on no map but the one of its own valley.
    pub renown_m: f64,
    /// How far one of its parts is known, for a feature that has parts. A map that notes this
    /// far holds the parts as individuals of their own.
    pub part_m: Option<f64>,
}

impl Sizes {
    /// A feature this far across, notable no further than its own extent, with no parts.
    pub fn of_extent(extent_m: f64) -> Self {
        let extent_m = extent_m.max(0.);
        Self {
            extent_m,
            renown_m: extent_m,
            part_m: None,
        }
    }

    pub fn with_renown(mut self, renown_m: f64) -> Self {
        self.renown_m = renown_m.max(self.extent_m);
        self
    }

    /// The same sizes for a feature whose parts are each known `part_m` away.
    pub fn with_parts(mut self, part_m: f64) -> Self {
        self.part_m = Some(part_m.max(0.));
        self
    }
}

/// Zone of a host areal body that an `OnBody` constituent attaches to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BodyZone {
    #[default]
    Interior,
    Rim,
    Flank,
    Margin,
}

/// Manifold carrier attachment so inherited subjects re-project automatically onto refined
/// meandering courses or articulated host bodies instead of floating on coarse parent chords.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CarrierAnchor {
    #[default]
    Free,
    /// Attached to a linear carrier (`course_id`) across normalized arc-length `[start_frac, end_frac]`.
    OnCourse {
        #[serde(with = "compact_id")]
        course_id: Id,
        start_frac: f64,
        end_frac: f64,
    },
    /// Attached to a host areal body (`host_id`) at a structural zone, azimuth, and radial share.
    OnBody {
        #[serde(with = "compact_id")]
        host_id: Id,
        zone: BodyZone,
        azimuth_rad: f64,
        radial_share: f64,
    },
}

impl CarrierAnchor {
    pub fn course_point(course_id: Id, frac: f64) -> Self {
        let f = frac.clamp(0., 1.);
        Self::OnCourse {
            course_id,
            start_frac: f,
            end_frac: f,
        }
    }

    pub fn course_stretch(course_id: Id, start_frac: f64, end_frac: f64) -> Self {
        let a = start_frac.clamp(0., 1.);
        let b = end_frac.clamp(a, 1.);
        Self::OnCourse {
            course_id,
            start_frac: a,
            end_frac: b,
        }
    }
}

/// Representative anchor point and positional search slack (`slack_m`) for stay-put matching.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Locus {
    pub point: Point,
    pub slack_m: f64,
}

impl Locus {
    pub fn new(point: Point, slack_m: f64) -> Self {
        Self {
            point,
            slack_m: slack_m.max(0.),
        }
    }

    pub fn capture_bounds(&self) -> Bounds {
        let s = self.slack_m.max(0.);
        Bounds(
            self.point[0] - s,
            self.point[1] - s,
            self.point[0] + s,
            self.point[1] + s,
        )
    }
}

/// The ground a subject covers (a volcanic edifice and its apron, a fall's brink, pool and
/// gorge head). The map that gives a subject its body is the one that builds its ground; a finer
/// map inherits the body and builds nothing for it again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    #[serde(with = "compact_geometry")]
    pub geometry: Geometry,
    pub characteristic_m: f64,
}

impl Body {
    pub fn new(geometry: Geometry, characteristic_m: f64) -> Self {
        Self {
            geometry,
            characteristic_m: characteristic_m.max(0.),
        }
    }

    pub fn capture_bounds(&self) -> Bounds {
        geometry_bounds(&self.geometry)
    }
}

/// Oriented 1D stretch along a linear carrier with physical drop and channel/corridor width.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CourseStretch {
    #[serde(with = "compact_id")]
    pub course_id: Id,
    #[serde(with = "compact_geometry")]
    pub geometry: Geometry,
    pub drop_m: f64,
    pub width_m: f64,
}

impl CourseStretch {
    pub fn capture_bounds(&self) -> Bounds {
        let b = geometry_bounds(&self.geometry);
        let pad = 0.5 * self.width_m.max(0.);
        Bounds(b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad)
    }
}

/// What an effect is carried by. A reader asks the shared lookup ([`super::Presences`]) for a
/// medium at a point and never needs to know which family of features emits it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum EffectMedium {
    /// Ground and water warmed from below.
    Heat,
    /// Air and ground kept wet by falling water.
    Spray,
}

/// One medium of [`MEDIA`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EffectMediumFacts {
    #[serde(flatten)]
    pub entry: Entry<EffectMedium>,
    /// How the medium thins between its source and the edge of its reach: at one it thins
    /// evenly with the square of the distance, and the higher it is the more of its strength
    /// stays close to the source.
    pub thinning: f64,
}

impl EffectMedium {
    pub const ALL: [Self; 2] = [Self::Heat, Self::Spray];
}
impl CatalogueKey for EffectMedium {
    type Item = EffectMediumFacts;
    fn catalogue() -> &'static Catalogue<EffectMediumFacts> {
        &MEDIA
    }
}
impl Closed for EffectMedium {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for EffectMediumFacts {
    type Key = EffectMedium;
    fn entry(&self) -> &Entry<EffectMedium> {
        &self.entry
    }
}

/// The media an effect can be carried by.
pub static MEDIA: Catalogue<EffectMediumFacts> = Catalogue {
    id: "effectMedia",
    name: "Effect media",
    about: "What a feature's effect on the ground around it is carried by.",
    items: &[
        EffectMediumFacts {
            entry: Entry::new(EffectMedium::Heat, "Heat")
                .about("Ground and water warmed from below, as around a volcano."),
            thinning: 2.0,
        },
        EffectMediumFacts {
            entry: Entry::new(EffectMedium::Spray, "Spray")
                .about("Air and ground kept wet by falling water, as below a waterfall."),
            thinning: 3.0,
        },
    ],
};

/// Something a feature does to the ground around it, apart from the ground it covers: what
/// carries it, where it starts, how far it reaches and how strong it is at its source. Once a
/// map is fine enough to shape it, it has an outline of its own, which is no circle and need
/// not be centred on the feature. `reach_m` widens [`Subject::item_bounds`], so a child map's
/// slice of its parent holds every feature whose effect reaches into it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    pub medium: EffectMedium,
    pub origin: Point,
    pub reach_m: f64,
    pub strength: f64,
    /// The ground the effect covers, where a map has shaped it; within reach of the origin
    /// where none has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footprint: Option<Geometry>,
}

impl Effect {
    pub fn new(medium: EffectMedium, origin: Point, reach_m: f64, strength: f64) -> Self {
        Self {
            medium,
            origin,
            reach_m: reach_m.max(0.),
            strength,
            footprint: None,
        }
    }

    pub fn with_footprint(mut self, footprint: Geometry) -> Self {
        self.footprint = Some(footprint);
        self
    }

    pub fn capture_bounds(&self) -> Bounds {
        let r = self.reach_m.max(0.);
        let disc = Bounds(
            self.origin[0] - r,
            self.origin[1] - r,
            self.origin[0] + r,
            self.origin[1] + r,
        );
        match &self.footprint {
            Some(g) => union_bounds(disc, geometry_bounds(g)),
            None => disc,
        }
    }

    /// The effect's strength at `p` by distance from its origin alone, nought beyond its reach.
    /// The shared lookup applies the outline; readers ask the lookup.
    pub(crate) fn strength_by_distance(&self, p: Point) -> f64 {
        if self.reach_m <= 0. || self.strength == 0. {
            return 0.;
        }
        let d = (p[0] - self.origin[0]).hypot(p[1] - self.origin[1]);
        if d >= self.reach_m {
            return 0.;
        }
        let u = 1. - (d / self.reach_m).powi(2);
        self.strength * u.powf(self.medium.item().thinning)
    }
}

/// An open commitment: members of a kind occur over this support, to this budget, and none of
/// them is an individual yet. A steep stretch of river holds metres of descent to be spent on
/// falls and rapids; a volcanic belt holds centres still to be placed.
///
/// The members are one fixed sequence drawn from the population's own identity
/// ([`super::population`]), so which member is which, how large and roughly where never depends
/// on the map that asks. What is left for finer maps is the budget less `claimed` less the
/// members maps have already established; nothing else is stored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Population {
    /// Where members can be: the lines they sit along, or the ground they scatter over.
    #[serde(with = "compact_geometry")]
    pub support: Geometry,
    /// How much the population holds, in its family's own measure.
    pub budget: f64,
    /// The part of the budget individuals already held when the population was opened, such as
    /// a belt's known giants. Fixed at opening, so every finer map counts the same.
    pub claimed: f64,
    /// The usual distance between neighbouring members. With the budget it fixes how many
    /// members the support holds and so the usual size of one: a support twice as long holds
    /// twice as many members, not members twice as large.
    pub spacing_m: f64,
    /// How far from where the sequence puts it a member may look for its site, and how far the
    /// support itself may lie from the ground a finer map traces for it.
    pub search_m: f64,
    /// How unequal the members are, between nought and one: low and they are much alike, high
    /// and a rare giant stands far above a crowd of small ones.
    pub concentration: f64,
    /// How strongly members bunch into groups along the support, between nought (each falls
    /// where it will) and one (all gather about a few centres).
    pub clustering: f64,
}

impl Population {
    /// A population of unbunched members that each look for a site within their own spacing.
    pub fn new(support: Geometry, budget: f64, spacing_m: f64) -> Self {
        Self {
            support,
            budget: budget.max(0.),
            claimed: 0.,
            spacing_m: spacing_m.max(0.),
            search_m: spacing_m.max(0.),
            concentration: 0.5,
            clustering: 0.,
        }
    }

    /// The same population whose members look for a site as far as `search_m` from where the
    /// sequence puts them, never nearer than their own spacing.
    pub fn searching(mut self, search_m: f64) -> Self {
        self.search_m = search_m.max(self.spacing_m);
        self
    }

    /// The same population with its character: how unequal its members are and how they bunch.
    pub fn with_character(mut self, concentration: f64, clustering: f64) -> Self {
        self.concentration = concentration;
        self.clustering = clustering;
        self
    }

    /// What the member sequence has to spend: the budget less what was already held.
    pub fn open_budget(&self) -> f64 {
        (self.budget - self.claimed).max(0.)
    }

    pub fn capture_bounds(&self) -> Bounds {
        geometry_bounds(&self.support)
    }
}

/// Typed multiscale spatial roles carried by a [`Subject`] in `ByteStore`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleSet {
    pub locus: Option<Locus>,
    pub body: Option<Body>,
    pub stretch: Option<CourseStretch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// Present on an open subject and absent on an individual.
    pub population: Option<Population>,
}

impl RoleSet {
    pub fn with_locus(mut self, point: Point, slack_m: f64) -> Self {
        self.locus = Some(Locus::new(point, slack_m));
        self
    }

    pub fn with_body(mut self, body: Body) -> Self {
        self.body = Some(body);
        self
    }

    pub fn with_stretch(mut self, stretch: CourseStretch) -> Self {
        self.stretch = Some(stretch);
        self
    }

    pub fn with_effect(mut self, effect: Effect) -> Self {
        self.effects.push(effect);
        self
    }

    pub fn with_population(mut self, population: Population) -> Self {
        self.population = Some(population);
        self
    }

    pub fn capture_bounds(&self, fallback: Bounds) -> Bounds {
        let mut out = fallback;
        if let Some(locus) = &self.locus {
            out = union_bounds(out, locus.capture_bounds());
        }
        if let Some(body) = &self.body {
            out = union_bounds(out, body.capture_bounds());
        }
        if let Some(stretch) = &self.stretch {
            out = union_bounds(out, stretch.capture_bounds());
        }
        for effect in &self.effects {
            out = union_bounds(out, effect.capture_bounds());
        }
        if let Some(population) = &self.population {
            out = union_bounds(out, population.capture_bounds());
        }
        out
    }
}

/// Typed semantic cross-feature relation projected into `MapFeature.relations` at publication.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SemanticRelation {
    /// Constituent belongs to an enclosing complex (`whole`).
    PartOf {
        #[serde(with = "compact_id")]
        whole: Id,
    },
    /// Downstream feature is physically caused by or manifests `cause` (e.g. thermal spring -> volcano).
    ManifestationOf {
        #[serde(with = "compact_id")]
        cause: Id,
    },
    /// Secondary published mark represents a specific named role of `subject` (e.g. summit -> range).
    RepresentationOf {
        #[serde(with = "compact_id")]
        subject: Id,
        role: String,
    },
}

impl SemanticRelation {
    pub fn to_map_relation(&self, resolve_name: &dyn Fn(Id) -> String) -> MapRelation {
        match self {
            Self::PartOf { whole } => MapRelation {
                target_id: *whole,
                target_map_id: None,
                target_name: resolve_name(*whole),
                kind: "partOf".into(),
            },
            Self::ManifestationOf { cause } => MapRelation {
                target_id: *cause,
                target_map_id: None,
                target_name: resolve_name(*cause),
                kind: "manifestationOf".into(),
            },
            Self::RepresentationOf { subject, .. } => MapRelation {
                target_id: *subject,
                target_map_id: None,
                target_name: resolve_name(*subject),
                kind: "representationOf".into(),
            },
        }
    }
}

/// Lean publication metadata projected from a generation [`Subject`] onto a `ProcessFeature`
/// and ultimately into `atlas-map::MapFeature` (`place_id`, `footprint`, `relations`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SubjectMeta {
    pub place_id: Option<Id>,
    pub footprint: Option<Geometry>,
    #[serde(default)]
    pub salience: Salience,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<SemanticRelation>,
}

impl SubjectMeta {
    pub fn with_place_id(mut self, place_id: Id) -> Self {
        self.place_id = Some(place_id);
        self
    }

    pub fn with_footprint(mut self, footprint: Geometry) -> Self {
        self.footprint = Some(footprint);
        self
    }

    pub fn with_salience(mut self, salience: Salience) -> Self {
        self.salience = salience;
        self
    }

    pub fn with_relation(mut self, relation: SemanticRelation) -> Self {
        if !self.relations.contains(&relation) {
            self.relations.push(relation);
        }
        self
    }

    pub fn with_relations(mut self, relations: impl IntoIterator<Item = SemanticRelation>) -> Self {
        for rel in relations {
            self = self.with_relation(rel);
        }
        self
    }
}

/// One geographic feature as every map scale holds it, stored in [`SubjectSet<D>`].
///
/// `D` is its family's own typed payload (ADR 0020). The record itself says what is decided
/// and what is open: an open subject carries a [`Population`] and no individual; an individual
/// carries a place with the slack still open on it, a [`Body`] once a map has drawn one, and
/// `parted` once a map has held its parts. [`Sizes`] says which map closes each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Subject<D> {
    #[serde(with = "compact_id")]
    pub place_id: Id,
    pub kind: String,
    #[serde(with = "compact_geometry")]
    pub geometry: Geometry,
    pub anchor: CarrierAnchor,
    pub roles: RoleSet,
    pub authority: Authority,
    pub salience: Salience,
    pub sizes: Sizes,
    /// Whether a map has already held this feature's parts as individuals.
    #[serde(default)]
    pub parted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<SemanticRelation>,
    pub domain: D,
}

impl<D> Subject<D> {
    pub fn new(place_id: Id, kind: impl Into<String>, geometry: Geometry, domain: D) -> Self {
        let rep = representative_point(&geometry);
        Self {
            place_id,
            kind: kind.into(),
            geometry,
            anchor: CarrierAnchor::Free,
            roles: RoleSet::default().with_locus(rep, 0.),
            authority: Authority::Generated,
            salience: Salience::Landmark,
            sizes: Sizes::default(),
            parted: false,
            relations: Vec::new(),
            domain,
        }
    }

    pub fn with_anchor(mut self, anchor: CarrierAnchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn with_roles(mut self, roles: RoleSet) -> Self {
        self.roles = roles;
        self
    }

    pub fn with_slack(mut self, slack_m: f64) -> Self {
        let pt = self
            .roles
            .locus
            .map_or_else(|| representative_point(&self.geometry), |l| l.point);
        self.roles.locus = Some(Locus::new(pt, slack_m));
        self
    }

    pub fn with_authority(mut self, authority: Authority) -> Self {
        self.authority = authority;
        self
    }

    pub fn with_salience(mut self, salience: Salience) -> Self {
        self.salience = salience;
        self
    }

    pub fn with_sizes(mut self, sizes: Sizes) -> Self {
        self.sizes = sizes;
        self
    }

    /// Whether this is an open population rather than an established individual.
    pub fn is_open(&self) -> bool {
        self.roles.population.is_some()
    }

    pub fn with_relation(mut self, relation: SemanticRelation) -> Self {
        if !self.relations.contains(&relation) {
            self.relations.push(relation);
        }
        self
    }

    pub fn locus_point(&self) -> Point {
        self.roles
            .locus
            .map_or_else(|| representative_point(&self.geometry), |l| l.point)
    }

    pub fn slack_m(&self) -> f64 {
        self.roles.locus.map_or(0., |l| l.slack_m)
    }

    /// Project this generation subject into lean cartographic publication metadata.
    pub fn to_meta(&self) -> SubjectMeta {
        let mut meta = SubjectMeta::default()
            .with_place_id(self.place_id)
            .with_salience(self.salience)
            .with_relations(self.relations.iter().cloned());
        if let Some(body) = &self.roles.body {
            meta = meta.with_footprint(body.geometry.clone());
        }
        meta
    }
}

impl<D> SpatialItem for Subject<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn item_id(&self) -> Id {
        self.place_id
    }

    fn item_bounds(&self) -> Bounds {
        let base = geometry_bounds(&self.geometry);
        self.roles.capture_bounds(base)
    }
}

/// Morton-chunked, range-readable persistent container of multiscale [`Subject<D>`] records.
///
/// Because [`Subject::item_bounds`] unions primary geometry, `slack_m`, `Body` aprons, and
/// `Effect::reach_m`, `query(child_frame)` and `slice_bounds(child_frame)` capture off-map
/// parent volcanoes and influences in $O(\text{intersecting chunks})$ byte-range reads.
#[derive(Clone)]
pub struct SubjectSet<D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static> {
    inner: SpatialSet<Subject<D>>,
}

impl<D> Default for SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn default() -> Self {
        Self::empty()
    }
}

impl<D> std::fmt::Debug for SubjectSet<D>
where
    D: Clone + std::fmt::Debug + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubjectSet")
            .field("len", &self.inner.len())
            .field("bounds", &self.inner.world_bounds())
            .finish()
    }
}

impl<D> PartialEq for SubjectSet<D>
where
    D: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn eq(&self, other: &Self) -> bool {
        self.inner.len() == other.inner.len() && self.all().ok() == other.all().ok()
    }
}

impl<D> Serialize for SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let items = self.all().map_err(serde::ser::Error::custom)?;
        items.serialize(serializer)
    }
}

impl<'de, D> Deserialize<'de> for SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn deserialize<De: serde::Deserializer<'de>>(deserializer: De) -> Result<Self, De::Error> {
        let items = Vec::<Subject<D>>::deserialize(deserializer)?;
        Ok(Self::from_subjects(items))
    }
}

impl<D> SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    pub fn empty() -> Self {
        Self {
            inner: SpatialSet::empty(),
        }
    }

    pub fn from_subjects(subjects: Vec<Subject<D>>) -> Self {
        Self {
            inner: SpatialSet::from_items(subjects),
        }
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn bounds(&self) -> Bounds {
        self.inner.world_bounds()
    }

    pub fn get(&self, place_id: Id) -> Result<Option<Subject<D>>, String> {
        self.inner.get(place_id)
    }

    pub fn query(&self, window: Bounds) -> Result<Vec<Subject<D>>, String> {
        self.inner.query(window)
    }

    pub fn all(&self) -> Result<Vec<Subject<D>>, String> {
        self.inner.load_all()
    }

    pub fn slice_bounds(&self, window: Bounds) -> Result<Self, String> {
        Ok(Self {
            inner: self.inner.slice_bounds(window)?,
        })
    }

    pub fn into_spatial_set(self) -> SpatialSet<Subject<D>> {
        self.inner
    }

    pub fn from_spatial_set(inner: SpatialSet<Subject<D>>) -> Self {
        Self { inner }
    }

    pub fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<ContainerKind, String> {
        self.inner.write_to(store, key)?;
        Ok(ContainerKind::SpatialSet)
    }

    pub fn load_from(
        store: std::sync::Arc<dyn ByteStore>,
        key: impl Into<String>,
        slice: Option<Bounds>,
    ) -> Result<Self, String> {
        let loaded = SpatialSet::<Subject<D>>::open(store, key.into())?;
        match slice {
            Some(window) => Ok(Self {
                inner: loaded.slice_bounds(window)?,
            }),
            None => Ok(Self { inner: loaded }),
        }
    }
}

pub(crate) fn representative_point(g: &Geometry) -> Point {
    match g {
        Geometry::Point { coordinates } => xy(*coordinates),
        Geometry::LineString { coordinates } if !coordinates.is_empty() => {
            xy(coordinates[coordinates.len() / 2])
        }
        Geometry::MultiLineString { coordinates } => coordinates
            .first()
            .and_then(|line| line.get(line.len() / 2))
            .map_or([0., 0.], |&p| xy(p)),
        _ => {
            let b = geometry_bounds(g);
            [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)]
        }
    }
}
