//! Multiscale geographic subject record (`Subject<D>`) and persisted spatial container
//! (`SubjectSet<D>`, an ADR 0026 `SpatialSet`), with the lean `SubjectMeta` projected into
//! published GIS maps (ADR 0030).
//!
//! Grounded directly in the Generation V2 Geographic Resolution design study:
//! - **Epistemic commitment (§02):** A subject is either an aggregate [`Distribution`] over a
//!   `Course`, `Network`, or `Region` support, or an `Established` individual occurrence whose
//!   exact site ([`Locus::uncertainty_m`]), physical [`Body`], constituent parts (`decomposed`),
//!   and [`Effect`] footprints resolve progressively across scales.
//! - **The Radius Test (§03):** Physical body extent ([`Radii::extent_m`]), positional uncertainty
//!   ([`Locus::uncertainty_m`]), reach of influence ([`Effect::reach_m`]), and characteristic
//!   spacing ([`Distribution::spacing_m`]) remain distinct stored dimensions.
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

/// Authoring and generation authority on a subject's existence and location (Essay §02).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Authority {
    /// Localized by generation; stays put within `uncertainty_m` once established.
    #[default]
    Generated,
    /// Softly requested by an authored preference; yields only where physical ground forbids it.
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

    pub fn locks_position(self) -> bool {
        self == Self::Pinned
    }
}

/// Whether an established subject stands as a named landmark or a subordinate constituent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Salience {
    /// Eligible for gazetteer place naming when its `FeatureKindFacts` treatment is `Named`.
    #[default]
    Landmark,
    /// Drawn as mapped geometry and linked via `PartOf`, without minting a top-level place name.
    Subordinate,
}

/// Physical extents from the Essay §03 Radius Test that govern when a map localizes, articulates,
/// and decomposes an established subject against `ScaleContext`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Radii {
    /// Characteristic physical span across the subject's occupied [`Body`] or [`CourseStretch`].
    /// Articulated (`Body` + `Ground` built once) when `ScaleContext` resolves this extent on its
    /// fine mesh.
    pub extent_m: f64,
    /// Physical scale of the hydro-geomorphic or structural system anomaly at which a map's base
    /// sampling lattice localizes the occurrence out of a [`Distribution`].
    pub localize_m: f64,
    /// Physical scale at which internal `PartOf` constituents become distinct occurrences on a
    /// map's base sampling lattice (`Decompose`).
    pub constituent_m: Option<f64>,
}

impl Radii {
    /// A subject of physical span `extent_m` localized at its own physical extent, with no parts.
    pub fn of_extent(extent_m: f64) -> Self {
        let extent_m = extent_m.max(0.);
        Self {
            extent_m,
            localize_m: extent_m,
            constituent_m: None,
        }
    }

    /// Set the system localization scale at which maps establish identity out of a distribution.
    pub fn with_localize(mut self, localize_m: f64) -> Self {
        self.localize_m = localize_m.max(0.);
        self
    }

    /// Mark this subject as decomposable into `PartOf` constituents once `constituent_m` resolves.
    pub fn with_constituents(mut self, constituent_m: f64) -> Self {
        self.constituent_m = Some(constituent_m.max(0.));
        self
    }
}

/// Structural zone of a host areal body that an `OnBody` constituent attaches to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BodyZone {
    #[default]
    Interior,
    Rim,
    Flank,
    Margin,
}

/// Manifold carrier attachment so inherited subjects re-project onto refined meandering courses
/// or articulated host bodies rather than floating on coarse parent chords.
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

/// Representative anchor location and positional uncertainty (`uncertainty_m`, Essay §03 Radius
/// Test) for stay-put localization across scales.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Locus {
    pub point: Point,
    pub uncertainty_m: f64,
}

impl Locus {
    pub fn new(point: Point, uncertainty_m: f64) -> Self {
        Self {
            point,
            uncertainty_m: uncertainty_m.max(0.),
        }
    }

    pub fn capture_bounds(&self) -> Bounds {
        let u = self.uncertainty_m.max(0.);
        Bounds(
            self.point[0] - u,
            self.point[1] - u,
            self.point[0] + u,
            self.point[1] + u,
        )
    }
}

/// Occupied physical extent of an articulated subject (Essay §03 `Body`: a volcanic edifice and
/// apron, a cataract envelope, or a waterfall brink-and-plunge basin).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

/// Oriented 1D interval along a linear carrier with physical drop and corridor width (Essay §03
/// `Course` role).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

/// Environmental medium carrying a cross-process manifestation (`Manifest`, Essay §04).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum EffectMedium {
    /// Conductive and hydrothermal warmth around volcanic centers and rifts.
    Heat,
    /// Mist and wind-borne spray plumes below plunging waterfalls and cataracts.
    Spray,
    /// Resonant magical field radiated across map borders by craft loci and confluences.
    CraftAura,
}

/// Catalogue facts for one [`EffectMedium`] in [`MEDIA`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EffectMediumFacts {
    #[serde(flatten)]
    pub entry: Entry<EffectMedium>,
    /// Radial falloff exponent between origin and `reach_m`.
    pub thinning: f64,
}

impl EffectMedium {
    pub const ALL: [Self; 3] = [Self::Heat, Self::Spray, Self::CraftAura];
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

/// Catalogue of environmental media queried through [`super::Presences`].
pub static MEDIA: Catalogue<EffectMediumFacts> = Catalogue {
    id: "effectMedia",
    name: "Effect media",
    about: "Environmental media through which geographic features manifest effects on surrounding ground.",
    items: &[
        EffectMediumFacts {
            entry: Entry::new(EffectMedium::Heat, "Heat")
                .about("Ground and groundwater warmed by volcanic centers and active fissures."),
            thinning: 2.0,
        },
        EffectMediumFacts {
            entry: Entry::new(EffectMedium::Spray, "Spray")
                .about("Air and valley walls kept mist-soaked below plunging falls and cataracts."),
            thinning: 3.0,
        },
        EffectMediumFacts {
            entry: Entry::new(EffectMedium::CraftAura, "Craft aura").about(
                "Ambient craft resonance radiated across map boundaries by magical loci and confluences.",
            ),
            thinning: 2.2,
        },
    ],
};

/// Manifested cross-process influence (`Manifest`, Essay §§03–04), distinct from occupied [`Body`].
/// `reach_m` expands [`Subject::item_bounds`] so off-map parent sources are captured automatically.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    pub medium: EffectMedium,
    pub origin: Point,
    pub reach_m: f64,
    pub strength: f64,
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

/// Aggregate abundance commitment (Essay §§02, 05: `Distribution or abundance`): the phenomenon
/// exists collectively over `support`, with characteristic `spacing_m`, inequality
/// (`concentration`), and `clustering`, before particular occurrences are localized.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Distribution {
    #[serde(with = "compact_geometry")]
    pub support: Geometry,
    /// Total aggregate abundance in the family's physical measure.
    pub budget: f64,
    /// Portion already accounted for by pre-existing or authored occurrences when opened.
    pub claimed: f64,
    /// Characteristic spacing between neighboring occurrences (Essay §03 Radius Test).
    pub spacing_m: f64,
    /// Positional search radius within which a drawn occurrence localizes onto physical sites.
    pub uncertainty_m: f64,
    /// Size inequality across occurrences in `[0, 1]` (few dominant giants vs many similar peers).
    pub concentration: f64,
    /// Spatial bunching along/across `support` in `[0, 1]`.
    pub clustering: f64,
}

impl Distribution {
    pub fn new(support: Geometry, budget: f64, spacing_m: f64) -> Self {
        let spacing = spacing_m.max(0.);
        Self {
            support,
            budget: budget.max(0.),
            claimed: 0.,
            spacing_m: spacing,
            uncertainty_m: spacing,
            concentration: 0.5,
            clustering: 0.,
        }
    }

    pub fn with_uncertainty(mut self, uncertainty_m: f64) -> Self {
        self.uncertainty_m = uncertainty_m.max(self.spacing_m);
        self
    }

    pub fn with_character(mut self, concentration: f64, clustering: f64) -> Self {
        self.concentration = concentration.clamp(0., 1.);
        self.clustering = clustering.clamp(0., 1.);
        self
    }

    pub fn open_budget(&self) -> f64 {
        (self.budget - self.claimed).max(0.)
    }

    pub fn capture_bounds(&self) -> Bounds {
        geometry_bounds(&self.support)
    }
}

/// Named multiscale spatial roles carried by a [`Subject`] in `ByteStore` (Essay §03).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleSet {
    pub locus: Option<Locus>,
    pub body: Option<Body>,
    pub stretch: Option<CourseStretch>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// Present on an aggregate `Distribution` commitment; `None` on an `Established` occurrence.
    pub distribution: Option<Distribution>,
}

impl RoleSet {
    pub fn with_locus(mut self, point: Point, uncertainty_m: f64) -> Self {
        self.locus = Some(Locus::new(point, uncertainty_m));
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

    pub fn with_distribution(mut self, distribution: Distribution) -> Self {
        self.distribution = Some(distribution);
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
        if let Some(dist) = &self.distribution {
            out = union_bounds(out, dist.capture_bounds());
        }
        out
    }
}

/// Stored semantic relationship projected into `MapFeature.relations` (Essay §06).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SemanticRelation {
    /// Constituent belongs to an enclosing geographic complex (`whole`).
    PartOf {
        #[serde(with = "compact_id")]
        whole: Id,
    },
    /// Distinct phenomenon physically sustained or caused by `cause`.
    ManifestationOf {
        #[serde(with = "compact_id")]
        cause: Id,
    },
    /// Secondary published mark representing a specific role of `subject`.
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

/// Lean cartographic publication metadata projected onto `ProcessFeature` and `MapFeature`.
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

/// Unified multiscale geographic subject record persisted in [`SubjectSet<D>`].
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
    pub radii: Radii,
    /// True once a map's fine mesh has articulated this subject's `Body` and physical `Ground`.
    #[serde(default)]
    pub articulated: bool,
    /// True once a map's base sampling lattice has decomposed this subject into `PartOf` parts.
    #[serde(default)]
    pub decomposed: bool,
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
            radii: Radii::default(),
            articulated: false,
            decomposed: false,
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

    pub fn with_uncertainty(mut self, uncertainty_m: f64) -> Self {
        let pt = self
            .roles
            .locus
            .map_or_else(|| representative_point(&self.geometry), |l| l.point);
        self.roles.locus = Some(Locus::new(pt, uncertainty_m));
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

    pub fn with_radii(mut self, radii: Radii) -> Self {
        self.radii = radii;
        self
    }

    pub fn with_articulated(mut self, articulated: bool) -> Self {
        self.articulated = articulated;
        self
    }

    /// True when this record holds an aggregate [`Distribution`] rather than an `Established`
    /// individual occurrence.
    pub fn is_distribution(&self) -> bool {
        self.roles.distribution.is_some()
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

    pub fn uncertainty_m(&self) -> f64 {
        self.roles.locus.map_or(0., |l| l.uncertainty_m)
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
#[derive(Clone)]
pub struct SubjectSet<D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static> {
    inner: SpatialSet<Subject<D>>,
    window: Option<Bounds>,
    known_ids: Option<std::sync::Arc<[Id]>>,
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
            .field("window", &self.window)
            .finish()
    }
}

impl<D> PartialEq for SubjectSet<D>
where
    D: Clone + PartialEq + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn eq(&self, other: &Self) -> bool {
        if self.window.is_none() && other.window.is_none() && self.inner.len() != other.inner.len()
        {
            return false;
        }
        self.all().ok() == other.all().ok()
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
            window: None,
            known_ids: None,
        }
    }

    pub fn from_subjects(subjects: Vec<Subject<D>>) -> Self {
        Self {
            inner: SpatialSet::from_items(subjects),
            window: None,
            known_ids: None,
        }
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    pub fn has_known_ids(&self) -> bool {
        !self.inner.is_empty() || self.known_ids.as_ref().is_some_and(|ids| !ids.is_empty())
    }

    pub fn contains_id(&self, place_id: Id) -> bool {
        self.inner.contains_id(place_id)
            || self
                .known_ids
                .as_ref()
                .is_some_and(|ids| ids.binary_search(&place_id).is_ok())
    }

    pub fn known_ids_arc(&self) -> std::sync::Arc<[Id]> {
        match &self.known_ids {
            Some(ids) => ids.clone(),
            None => std::sync::Arc::from(self.inner.sorted_ids()),
        }
    }

    pub fn with_known_ids(mut self, ids: std::sync::Arc<[Id]>) -> Self {
        self.known_ids = Some(ids);
        self
    }

    pub fn scoped(&self, window: Bounds) -> Self {
        Self {
            inner: self.inner.clone(),
            window: Some(window),
            known_ids: Some(self.known_ids_arc()),
        }
    }

    pub fn bounds(&self) -> Bounds {
        self.window.unwrap_or_else(|| self.inner.world_bounds())
    }

    pub fn get(&self, place_id: Id) -> Result<Option<Subject<D>>, String> {
        self.inner.get(place_id)
    }

    pub fn query(&self, window: Bounds) -> Result<Vec<Subject<D>>, String> {
        self.inner.query(window)
    }

    pub fn all(&self) -> Result<Vec<Subject<D>>, String> {
        match self.window {
            Some(w) => self.inner.query(w),
            None => self.inner.load_all(),
        }
    }

    pub fn slice_bounds(&self, window: Bounds) -> Result<Self, String> {
        Ok(Self {
            inner: self.inner.slice_bounds(window)?,
            window: None,
            known_ids: Some(self.known_ids_arc()),
        })
    }

    pub fn write_to(&self, store: &dyn ByteStore, key: &str) -> Result<ContainerKind, String> {
        match self.window {
            Some(w) => self.inner.slice_bounds(w)?.write_to(store, key)?,
            None => self.inner.write_to(store, key)?,
        }
        Ok(ContainerKind::SpatialSet)
    }

    pub fn load_from(
        store: std::sync::Arc<dyn ByteStore>,
        key: impl Into<String>,
        slice: Option<Bounds>,
    ) -> Result<Self, String> {
        let loaded = SpatialSet::<Subject<D>>::open(store, key.into())?;
        let known_ids = slice.map(|_| std::sync::Arc::from(loaded.sorted_ids()));
        Ok(Self {
            inner: loaded,
            window: slice,
            known_ids,
        })
    }
}

pub(crate) fn representative_point(geometry: &Geometry) -> Point {
    match geometry {
        Geometry::Point { coordinates } => xy(*coordinates),
        Geometry::MultiPoint { coordinates } | Geometry::LineString { coordinates } => {
            if coordinates.is_empty() {
                [0., 0.]
            } else {
                xy(coordinates[coordinates.len() / 2])
            }
        }
        Geometry::MultiLineString { coordinates } | Geometry::Polygon { coordinates } => {
            coordinates
                .first()
                .and_then(|ring| {
                    if ring.is_empty() {
                        None
                    } else {
                        Some(xy(ring[ring.len() / 2]))
                    }
                })
                .unwrap_or([0., 0.])
        }
        Geometry::MultiPolygon { coordinates } => coordinates
            .first()
            .and_then(|poly| poly.first())
            .and_then(|ring| {
                if ring.is_empty() {
                    None
                } else {
                    Some(xy(ring[ring.len() / 2]))
                }
            })
            .unwrap_or([0., 0.]),
        Geometry::GeometryCollection { .. } => {
            let b = geometry_bounds(geometry);
            [0.5 * (b.0 + b.2), 0.5 * (b.1 + b.3)]
        }
    }
}
