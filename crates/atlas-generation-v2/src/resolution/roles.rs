//! Named spatial roles, reference-course stationing, and stored semantic relations.
//!
//! Two visually identical polygons—or two identical `(point, distance)` pairs—can carry opposite
//! refinement semantics ("the Radius Test"). These value types separate:
//! - [`Locus`]: approximate or pinned organizing location with optional positional uncertainty
//! - [`Body`]: occupied physical extent of a discrete thing (edifice, urban footprint, cataract)
//! - [`Region`]: ground sharing a classification or character (province, wetland complex, belt)
//! - [`Influence`]: downstream reach of effect (thermal warmth, spray, ward), padding capture bounds
//! - [`Spacing`]: characteristic separation organizing neighboring occurrences
//! - [`CourseProfile`] / [`CoursePos`] / [`CourseInterval`]: physical stationing along a directed
//!   course with remapping onto clipped or refined child courses
//! - [`Relation`]: explicit stored semantic relationships (`RepresentationOf`, `PartOf`,
//!   `ManifestationOf`); incidental spatial containment (`LocatedWithin`) is answered by spatial
//!   queries rather than stored ownership.
use crate::spatial::{xy, Point};
use atlas_map::{
    spatial::SpatialKernel, Bounds, CourseReference, GeographicProfile, Geometry, Id, MapRelation,
    NamedRole, Position, SpatialRoleKind,
};
use serde::{Deserialize, Serialize};

/// Location around which a geographic subject is organized, with optional positional uncertainty.
///
/// `uncertainty_m` is a search domain, never an implied physical footprint or circular boundary.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Locus {
    pub position: Point,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertainty_m: Option<f64>,
}

impl Locus {
    pub fn exact(position: Point) -> Self {
        Self {
            position,
            uncertainty_m: None,
        }
    }

    pub fn within(position: Point, uncertainty_m: f64) -> Self {
        Self {
            position,
            uncertainty_m: Some(uncertainty_m.max(0.)),
        }
    }

    /// Capture bounds covering the locus and its positional uncertainty domain.
    pub fn capture_bounds(self) -> Bounds {
        let r = self.uncertainty_m.unwrap_or(0.);
        Bounds(
            self.position[0] - r,
            self.position[1] - r,
            self.position[0] + r,
            self.position[1] + r,
        )
    }

    /// Whether `candidate` lies within this locus's search domain (plus optional tolerance).
    pub fn accepts(self, candidate: Point, fallback_m: f64) -> bool {
        let limit = self.uncertainty_m.unwrap_or(fallback_m).max(0.);
        (self.position[0] - candidate[0]).hypot(self.position[1] - candidate[1]) <= limit
    }

    /// Convert into a canonical GIS [`NamedRole`] (`SpatialRoleKind::Locus`).
    pub fn to_named_role(self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Locus {
                position: Position::XY(self.position),
                uncertainty_m: self.uncertainty_m,
            },
        )
    }
}

/// Occupied physical extent of a discrete geographic thing (edifice, lake body, urban footprint).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Body {
    pub geometry: Geometry,
    /// Characteristic linear size (`sqrt(area)` or diameter) in metres.
    pub characteristic_m: f64,
}

impl Body {
    pub fn new(geometry: Geometry, characteristic_m: f64) -> Self {
        Self {
            geometry,
            characteristic_m: characteristic_m.max(0.),
        }
    }

    pub fn capture_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        k.bounds(&self.geometry)
    }

    /// Convert into a canonical GIS [`NamedRole`] (`SpatialRoleKind::Body`).
    pub fn to_named_role(&self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Body {
                geometry: self.geometry.clone(),
                characteristic_m: self.characteristic_m,
            },
        )
    }
}

/// Ground sharing a character or classification (province, marsh complex, climate belt).
///
/// A region carries no implied centerline or discrete physical edifice boundary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub geometry: Geometry,
}

impl Region {
    pub fn new(geometry: Geometry) -> Self {
        Self { geometry }
    }

    pub fn capture_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        k.bounds(&self.geometry)
    }

    /// Convert into a canonical GIS [`NamedRole`] (`SpatialRoleKind::Region`).
    pub fn to_named_role(&self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Region {
                geometry: self.geometry.clone(),
            },
        )
    }
}

/// Reach of an upstream subject's downstream effect (warmth, spray, ward, brine seepage).
///
/// `capture_bounds` pads the origin geometry by `reach_m` so causes centered outside a child
/// map frame still explain local effects inside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Influence {
    pub cause: Id,
    pub origin: Geometry,
    pub reach_m: f64,
    pub strength: f64,
}

impl Influence {
    pub fn new(cause: Id, origin: Geometry, reach_m: f64, strength: f64) -> Self {
        Self {
            cause,
            origin,
            reach_m: reach_m.max(0.),
            strength: strength.max(0.),
        }
    }

    /// Bounds padded by `reach_m` so off-map causes whose effect enters a child frame are captured.
    pub fn capture_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        let b = k.bounds(&self.origin)?;
        let r = self.reach_m;
        Ok(Bounds(b.0 - r, b.1 - r, b.2 + r, b.3 + r))
    }

    /// Distance from `p` to the influence's origin geometry, if within `reach_m`.
    pub fn distance_within(
        &self,
        k: &dyn SpatialKernel,
        p: Point,
    ) -> Result<Option<f64>, String> {
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        let d = k.distance(&self.origin, &pt)?;
        Ok((d <= self.reach_m).then_some(d))
    }

    /// Convert into a canonical GIS [`NamedRole`] (`SpatialRoleKind::Influence`).
    pub fn to_named_role(&self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Influence {
                origin: self.origin.clone(),
                reach_m: self.reach_m,
                strength: self.strength,
            },
        )
    }
}

/// Characteristic distance organizing neighboring occurrences (never implies a circular boundary).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Spacing {
    /// Typical center-to-center distance in metres between peer occurrences.
    pub characteristic_m: f64,
    /// `0.0` = regular spacing; higher values (e.g. `0.5..=0.85`) allow tighter clustering and
    /// overlapping aprons where geology or ecology supports them.
    pub clustering: f64,
}

impl Spacing {
    pub fn new(characteristic_m: f64, clustering: f64) -> Self {
        Self {
            characteristic_m: characteristic_m.max(0.),
            clustering: clustering.clamp(0., 0.95),
        }
    }

    /// Minimum permissible separation for a candidate whose own characteristic size is `size_m`.
    pub fn min_separation(self, neighbor_size_m: f64, candidate_size_m: f64) -> f64 {
        let base = self
            .characteristic_m
            .max(0.5 * (neighbor_size_m + candidate_size_m));
        base * (1. - self.clustering)
    }
}

/// Station along a directed reference course (river reach, road, fault trace), measured in
/// physical metres from the course's upstream/start origin.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursePos {
    pub course: Id,
    pub station_m: f64,
    pub total_m: f64,
}

impl CoursePos {
    pub fn fraction(self) -> f64 {
        if self.total_m > 0. {
            (self.station_m / self.total_m).clamp(0., 1.)
        } else {
            0.
        }
    }
}

/// Contiguous physical interval along a directed reference course (e.g. a cataract reach,
/// gorge, or bridge approach).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseInterval {
    pub course: Id,
    pub start_m: f64,
    pub end_m: f64,
    pub total_m: f64,
}

impl CourseInterval {
    pub fn new(course: Id, start_m: f64, end_m: f64, total_m: f64) -> Self {
        let (a, b) = if start_m <= end_m {
            (start_m, end_m)
        } else {
            (end_m, start_m)
        };
        let total = total_m.max(b).max(0.);
        Self {
            course,
            start_m: a.clamp(0., total),
            end_m: b.clamp(0., total),
            total_m: total,
        }
    }

    pub fn length_m(self) -> f64 {
        (self.end_m - self.start_m).max(0.)
    }

    pub fn midpoint_m(self) -> f64 {
        0.5 * (self.start_m + self.end_m)
    }

    /// Physical overlap length in metres with another interval on the same course.
    pub fn overlap_m(self, other: Self) -> f64 {
        if self.course != other.course {
            return 0.;
        }
        (self.end_m.min(other.end_m) - self.start_m.max(other.start_m)).max(0.)
    }

    /// Convert into a canonical GIS [`CourseReference`].
    pub fn to_course_reference(self) -> CourseReference {
        CourseReference {
            course_id: self.course,
            start_m: self.start_m,
            end_m: self.end_m,
            total_m: self.total_m,
        }
    }

    /// Convert this interval together with its traced geometry into a canonical GIS [`NamedRole`].
    pub fn to_named_role(self, name: impl Into<String>, geometry: Geometry) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Course {
                geometry,
                interval: Some(self.to_course_reference()),
            },
        )
    }
}

/// Arc-length parameterized polyline for a directed reference course.
///
/// Supports physical station sampling, projection, slicing, and remapping intervals cleanly
/// onto clipped or refined child courses without losing correspondence when vertices change.
#[derive(Clone, Debug)]
pub struct CourseProfile {
    pub course: Id,
    points: Vec<Point>,
    stations_m: Vec<f64>,
}

impl CourseProfile {
    pub fn from_points(course: Id, points: Vec<Point>) -> Option<Self> {
        if points.len() < 2 {
            return None;
        }
        let mut stations_m = Vec::with_capacity(points.len());
        let mut acc = 0.;
        stations_m.push(0.);
        for pair in points.windows(2) {
            acc += (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]);
            stations_m.push(acc);
        }
        if acc <= 1e-6 {
            return None;
        }
        Some(Self {
            course,
            points,
            stations_m,
        })
    }

    pub fn from_positions(course: Id, path: &[Position]) -> Option<Self> {
        Self::from_points(course, path.iter().copied().map(xy).collect())
    }

    pub fn total_m(&self) -> f64 {
        *self.stations_m.last().unwrap_or(&0.)
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn stations_m(&self) -> &[f64] {
        &self.stations_m
    }

    /// Interpolated world position and unit tangent at physical distance `station_m`.
    pub fn sample_at(&self, station_m: f64) -> (Point, Point) {
        let total = self.total_m();
        let s = station_m.clamp(0., total);
        let idx = self
            .stations_m
            .partition_point(|&m| m < s)
            .clamp(1, self.points.len() - 1);
        let a = self.points[idx - 1];
        let b = self.points[idx];
        let sa = self.stations_m[idx - 1];
        let sb = self.stations_m[idx];
        let seg = (sb - sa).max(1e-9);
        let t = ((s - sa) / seg).clamp(0., 1.);
        let pos = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-9);
        let tangent = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        (pos, tangent)
    }

    /// Project a world point onto the nearest point of this course, returning
    /// `(CoursePos, lateral_distance_m)`.
    pub fn project(&self, p: Point) -> (CoursePos, f64) {
        let mut best_d2 = f64::INFINITY;
        let mut best_station = 0.;
        for i in 0..self.points.len() - 1 {
            let a = self.points[i];
            let b = self.points[i + 1];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let len2 = dx * dx + dy * dy;
            let t = if len2 > 1e-12 {
                (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
            } else {
                0.
            };
            let qx = a[0] + dx * t;
            let qy = a[1] + dy * t;
            let d2 = (p[0] - qx).powi(2) + (p[1] - qy).powi(2);
            if d2 < best_d2 {
                best_d2 = d2;
                let sa = self.stations_m[i];
                let sb = self.stations_m[i + 1];
                best_station = sa + (sb - sa) * t;
            }
        }
        (
            CoursePos {
                course: self.course,
                station_m: best_station,
                total_m: self.total_m(),
            },
            best_d2.sqrt(),
        )
    }

    /// Extract the polyline covering `[start_m, end_m]` along this course.
    pub fn slice(&self, start_m: f64, end_m: f64) -> Vec<Point> {
        let total = self.total_m();
        let a = start_m.clamp(0., total);
        let b = end_m.clamp(a, total);
        let mut out = vec![self.sample_at(a).0];
        for (&s, &pt) in self.stations_m.iter().zip(&self.points) {
            if s > a + 1e-6 && s < b - 1e-6 {
                out.push(pt);
            }
        }
        let end_pt = self.sample_at(b).0;
        if out
            .last()
            .is_none_or(|&last| (last[0] - end_pt[0]).hypot(last[1] - end_pt[1]) > 1e-6)
        {
            out.push(end_pt);
        }
        out
    }

    /// Remap a station from an ancestor course onto this clipped/refined child course using
    /// spatial projection, returning `None` if the ancestor station lies outside `max_lateral_m`
    /// of the child course (e.g. clipped outside the child frame).
    pub fn remap_pos(
        &self,
        parent: &CourseProfile,
        pos: CoursePos,
        max_lateral_m: f64,
    ) -> Option<CoursePos> {
        let (world_pt, _) = parent.sample_at(pos.station_m);
        let (mapped, lateral) = self.project(world_pt);
        (lateral <= max_lateral_m).then_some(mapped)
    }

    /// Remap an interval from an ancestor course onto this clipped/refined child course.
    ///
    /// Samples points along the parent interval and projects those lying within `max_lateral_m`
    /// onto this course, preserving partial coverage when a child frame clips part of the interval.
    pub fn remap_interval(
        &self,
        parent: &CourseProfile,
        interval: CourseInterval,
        max_lateral_m: f64,
    ) -> Option<CourseInterval> {
        let len = interval.length_m();
        let steps = ((len / (max_lateral_m * 0.25).max(25.)).ceil() as usize).clamp(4, 64);
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for i in 0..=steps {
            let s = interval.start_m + len * (i as f64 / steps as f64);
            let (world_pt, _) = parent.sample_at(s);
            let (mapped, lateral) = self.project(world_pt);
            if lateral <= max_lateral_m {
                lo = lo.min(mapped.station_m);
                hi = hi.max(mapped.station_m);
            }
        }
        if lo.is_finite() && hi.is_finite() {
            Some(CourseInterval::new(self.course, lo, hi, self.total_m()))
        } else {
            None
        }
    }
}

/// Stored semantic relationships between geographic subjects.
///
/// Incidental spatial containment (`LocatedWithin`, e.g. a monastery inside a valley) is
/// deliberately omitted here: answer it from current geometry via the spatial index so editing
/// one feature never requires mutating unrelated owners.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Relation {
    /// Another spatial role or map record for the exact same geographic subject.
    RepresentationOf { subject: Id, role: String },
    /// A distinct constituent belonging to a meaningful parent complex (e.g. drop in a cataract
    /// complex, flank vent on a volcano, district in a city).
    PartOf { whole: Id },
    /// A distinct downstream phenomenon sustained by one or more upstream causes (e.g. thermal
    /// spring sustained by heated rock + groundwater, mist-fed habitat beside a waterfall).
    ManifestationOf { causes: Vec<Id>, reason: String },
}

impl Relation {
    /// Convert into published GIS [`MapRelation`] entries.
    pub fn to_map_relations(&self, name_of: &dyn Fn(Id) -> String) -> Vec<MapRelation> {
        match self {
            Self::RepresentationOf { subject, role } => vec![MapRelation {
                target_id: *subject,
                target_map_id: None,
                target_name: name_of(*subject),
                kind: format!("representationOf:{role}"),
            }],
            Self::PartOf { whole } => vec![MapRelation {
                target_id: *whole,
                target_map_id: None,
                target_name: name_of(*whole),
                kind: "partOf".into(),
            }],
            Self::ManifestationOf { causes, .. } => causes
                .iter()
                .map(|&cause| MapRelation {
                    target_id: cause,
                    target_map_id: None,
                    target_name: name_of(cause),
                    kind: "manifestationOf".into(),
                })
                .collect(),
        }
    }
}

/// Deterministic identity for a newly discovered occurrence along a course, keyed by
/// `(course_id, tag, quantized_station_bucket)` rather than a single `(course_id, kind)` slot.
pub fn deterministic_course_id(course_id: Id, tag: &str, station_m: f64, bucket_m: f64) -> Id {
    let q = (station_m / bucket_m.max(1.)).round() as i64;
    let mut bytes = tag.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend_from_slice(&q.to_le_bytes());
    Id::v5(course_id, &bytes)
}

/// Deterministic identity for a newly discovered 2D occurrence under a parent scope/lineage,
/// keyed by `(scope_id, tag, quantized_xy_bucket)` rather than rank or iteration order.
pub fn deterministic_site_id(scope_id: Id, tag: &str, position: Point, bucket_m: f64) -> Id {
    let step = bucket_m.max(1.);
    let qx = (position[0] / step).round() as i64;
    let qy = (position[1] / step).round() as i64;
    let mut bytes = tag.as_bytes().to_vec();
    bytes.push(0);
    bytes.extend_from_slice(&qx.to_le_bytes());
    bytes.extend_from_slice(&qy.to_le_bytes());
    Id::v5(scope_id, &bytes)
}

/// Cross-scale geographic representation metadata attached to a generation [`crate::stage::ProcessFeature`]
/// and published directly into GIS [`atlas_map::MapFeature`] columns and tables (ADR 0029).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubjectMeta {
    /// Durable cross-map geographic subject identity (published as `MapFeature.entity_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_id: Option<Id>,
    /// Commitment, independent 6D resolution state, and authoring authority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<GeographicProfile>,
    /// Named spatial roles exposing locus, body, course, network, influence, spacing, or field refs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<NamedRole>,
    /// Stored semantic relationships (`RepresentationOf`, `PartOf`, `ManifestationOf`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<Relation>,
}

impl SubjectMeta {
    pub fn with_subject_id(mut self, id: Id) -> Self {
        self.subject_id = Some(id);
        self
    }

    pub fn with_profile(mut self, profile: GeographicProfile) -> Self {
        self.profile = Some(profile);
        self
    }

    pub fn with_role(mut self, role: NamedRole) -> Self {
        self.roles.push(role);
        self
    }

    pub fn with_relation(mut self, relation: Relation) -> Self {
        self.relations.push(relation);
        self
    }
}
