//! Unified multiscale single-feature container (`Subject<D>` and `SubjectSet<D>`) persisted in
//! `ByteStore` via ADR 0026 `SpatialSet`, paired with lean cartographic `SubjectMeta`
//! projection for published GIS maps (ADR 0030).
use crate::{
    spatial::{xy, Point},
    store::{
        compact_geometry, compact_id, geometry_bounds, pack::union_bounds, ByteStore,
        ContainerKind, PersistentProduct, SpatialItem, SpatialSet,
    },
};
use atlas_map::{Bounds, Geometry, Id, MapRelation};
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

/// How an unresolved parent distribution accounts for already-established giants within its
/// support when finer scales discover peer instances.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PopulationAccounting {
    /// Total budget includes established giants; child peer discovery subtracts their share.
    #[default]
    WholePopulation,
    /// Total budget already represents only the unplaced remainder.
    RemainderOnly,
}

impl PopulationAccounting {
    /// Remaining discovery budget in `[0, total_budget]` after accounting for `established_sum`.
    pub fn remaining_budget(self, total_budget: f64, established_sum: f64) -> f64 {
        let total = total_budget.max(0.);
        match self {
            Self::WholePopulation => (total - established_sum.max(0.)).max(0.),
            Self::RemainderOnly => total,
        }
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

/// Physical areal support of a subject (e.g. volcanic edifice apron, wetland basin, plunge pool).
///
/// `parent_baked` records whether macro elevation relief for this body is already baked into the
/// parent handoff surface so child maps capture off-map aprons without double-applying relief.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Body {
    #[serde(with = "compact_geometry")]
    pub geometry: Geometry,
    pub characteristic_m: f64,
    #[serde(default)]
    pub parent_baked: bool,
}

impl Body {
    pub fn new(geometry: Geometry, characteristic_m: f64) -> Self {
        Self {
            geometry,
            characteristic_m: characteristic_m.max(0.),
            parent_baked: false,
        }
    }

    pub fn with_parent_baked(mut self, baked: bool) -> Self {
        self.parent_baked = baked;
        self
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

/// Radial physical influence (geothermal heat, waterfall mist, magical aura) whose `reach_m`
/// expands `Subject::item_bounds()` so off-map parent causes are sliced into child frames.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Influence {
    pub origin: Point,
    pub reach_m: f64,
    pub strength: f64,
    pub decay_power: f64,
}

impl Influence {
    pub fn new(origin: Point, reach_m: f64, strength: f64) -> Self {
        Self {
            origin,
            reach_m: reach_m.max(0.),
            strength,
            decay_power: 2.0,
        }
    }

    pub fn with_decay_power(mut self, power: f64) -> Self {
        self.decay_power = power.max(0.25);
        self
    }

    pub fn capture_bounds(&self) -> Bounds {
        let r = self.reach_m.max(0.);
        Bounds(
            self.origin[0] - r,
            self.origin[1] - r,
            self.origin[0] + r,
            self.origin[1] + r,
        )
    }

    /// Smoothly attenuated influence value at `p`, zero outside `reach_m`.
    pub fn weight_at(&self, p: Point) -> f64 {
        if self.reach_m <= 0. || self.strength == 0. {
            return 0.;
        }
        let d = (p[0] - self.origin[0]).hypot(p[1] - self.origin[1]);
        if d >= self.reach_m {
            return 0.;
        }
        let u = 1. - (d / self.reach_m).powi(2);
        self.strength * u.powf(self.decay_power)
    }
}

/// Population distribution envelope for coarse belts/provinces/wetland complexes that decompose
/// or nucleate additional peers at finer scales.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DistributionRole {
    #[serde(with = "compact_geometry")]
    pub support: Geometry,
    pub characteristic_spacing_m: f64,
    pub accounting: PopulationAccounting,
    pub total_budget: f64,
}

impl DistributionRole {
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
    pub influences: Vec<Influence>,
    pub distribution: Option<DistributionRole>,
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

    pub fn with_influence(mut self, influence: Influence) -> Self {
        self.influences.push(influence);
        self
    }

    pub fn with_distribution(mut self, distribution: DistributionRole) -> Self {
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
        for inf in &self.influences {
            out = union_bounds(out, inf.capture_bounds());
        }
        if let Some(dist) = &self.distribution {
            out = union_bounds(out, dist.capture_bounds());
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

/// Unified multiscale single-feature record stored in [`SubjectSet<D>`].
///
/// `D` is the process's strongly-typed domain payload (ADR 0020), keeping physical attributes
/// in native Rust structs while `Subject<D>` manages cross-scale `place_id`, carrier anchoring,
/// `slack_m` reconciliation, off-map role capture bounds, and lean GIS projection.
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
    pub decomposable: bool,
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
            decomposable: false,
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

    pub fn with_decomposable(mut self, decomposable: bool) -> Self {
        self.decomposable = decomposable;
        self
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
/// `Influence::reach_m`, `query(child_frame)` and `slice_bounds(child_frame)` capture off-map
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
