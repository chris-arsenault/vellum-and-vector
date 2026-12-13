//! Named spatial roles, kernel-backed reference-course stationing, lineage identity, and stored
//! semantic relations.
//!
//! All distance, containment, projection, and line-stationing queries delegate to the shared
//! [`SpatialKernel`] in `atlas-map` (backed by GEOS and R-trees). New discovery identities derive
//! from [`Lineage`] and semantic ownership—never from rounded coordinates or clipped-line station
//! buckets.
use crate::spatial::{xy, Point};
use atlas_map::{
    spatial::SpatialKernel, Bounds, CourseReference, GeographicProfile, Geometry, Id, MapRelation,
    NamedRole, Position, SpatialRoleKind,
};
use atlas_publication::identity::Lineage;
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

    /// Whether `candidate` lies within this locus's search domain using the shared spatial kernel.
    pub fn accepts(
        self,
        k: &dyn SpatialKernel,
        candidate: Point,
        fallback_m: f64,
    ) -> Result<bool, String> {
        let limit = self.uncertainty_m.unwrap_or(fallback_m).max(0.);
        let a = Geometry::Point {
            coordinates: Position::XY(self.position),
        };
        let b = Geometry::Point {
            coordinates: Position::XY(candidate),
        };
        Ok(k.distance(&a, &b)? <= limit)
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
    pub fn distance_within(&self, k: &dyn SpatialKernel, p: Point) -> Result<Option<f64>, String> {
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
    /// `0.0` = regular spacing; higher values in `0..=1` allow tighter clustering and overlapping
    /// aprons where geology or ecology supports them.
    pub clustering: f64,
}

impl Spacing {
    pub fn new(characteristic_m: f64, clustering: f64) -> Self {
        Self {
            characteristic_m: characteristic_m.max(0.),
            clustering: clustering.clamp(0., 1.),
        }
    }

    /// Minimum permissible separation for a candidate whose own characteristic size is `size_m`.
    pub fn min_separation(self, neighbor_size_m: f64, candidate_size_m: f64) -> f64 {
        let base = self
            .characteristic_m
            .max(0.5 * (neighbor_size_m + candidate_size_m));
        base * (1. - self.clustering)
    }

    /// Convert into a canonical GIS [`NamedRole`] (`SpatialRoleKind::Spacing`).
    pub fn to_named_role(self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Spacing {
                characteristic_m: self.characteristic_m,
                clustering: self.clustering,
            },
        )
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

/// Directed reference course backed by [`Geometry::LineString`] and queried through the shared
/// [`SpatialKernel`] (GEOS linear referencing) so stationing, projection, slicing, and interval
/// remapping never duplicate polyline math.
#[derive(Clone, Debug)]
pub struct CourseProfile {
    pub course: Id,
    line: Geometry,
    total_m: f64,
}

impl CourseProfile {
    pub fn from_points(
        k: &dyn SpatialKernel,
        course: Id,
        points: Vec<Point>,
    ) -> Result<Option<Self>, String> {
        if points.len() < 2 {
            return Ok(None);
        }
        let line = Geometry::LineString {
            coordinates: points.into_iter().map(Position::XY).collect(),
        };
        let total_m = k.length(&line)?;
        if !total_m.is_finite() || total_m <= 0. {
            return Ok(None);
        }
        Ok(Some(Self {
            course,
            line,
            total_m,
        }))
    }

    pub fn from_positions(
        k: &dyn SpatialKernel,
        course: Id,
        path: &[Position],
    ) -> Result<Option<Self>, String> {
        Self::from_points(k, course, path.iter().copied().map(xy).collect())
    }

    pub fn geometry(&self) -> &Geometry {
        &self.line
    }

    pub fn total_m(&self) -> f64 {
        self.total_m
    }

    /// Interpolated world position and unit downstream tangent at `station_m` via [`SpatialKernel::line_at`].
    pub fn sample_at(
        &self,
        k: &dyn SpatialKernel,
        station_m: f64,
    ) -> Result<(Point, Point), String> {
        let s = station_m.clamp(0., self.total_m);
        let frac = (s / self.total_m).clamp(0., 1.);
        let pos = xy(k.line_at(&self.line, frac)?);
        let delta = (self.total_m * 1e-4).clamp(1e-3, 1.0);
        let f0 = ((s - delta).max(0.) / self.total_m).clamp(0., 1.);
        let f1 = ((s + delta).min(self.total_m) / self.total_m).clamp(0., 1.);
        let p0 = xy(k.line_at(&self.line, f0)?);
        let p1 = xy(k.line_at(&self.line, f1)?);
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len = dx.hypot(dy);
        let tangent = if len > 0. {
            [dx / len, dy / len]
        } else {
            [1., 0.]
        };
        Ok((pos, tangent))
    }

    /// Project a world point onto this course via [`SpatialKernel::line_fraction`] and
    /// [`SpatialKernel::distance`], returning `(CoursePos, lateral_distance_m)`.
    pub fn project(&self, k: &dyn SpatialKernel, p: Point) -> Result<(CoursePos, f64), String> {
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        let lateral = k.distance(&self.line, &pt)?;
        let frac = k.line_fraction(&self.line, Position::XY(p))?.clamp(0., 1.);
        Ok((
            CoursePos {
                course: self.course,
                station_m: frac * self.total_m,
                total_m: self.total_m,
            },
            lateral,
        ))
    }

    /// Extract a traced polyline covering `[start_m, end_m]` at physical resolution `step_m` via
    /// [`SpatialKernel::line_at`].
    pub fn slice(
        &self,
        k: &dyn SpatialKernel,
        start_m: f64,
        end_m: f64,
        step_m: f64,
    ) -> Result<Geometry, String> {
        let a = start_m.clamp(0., self.total_m);
        let b = end_m.clamp(a, self.total_m);
        let span = b - a;
        let steps = if step_m > 0. && span > 0. {
            (span / step_m).ceil().max(1.) as usize
        } else {
            1
        };
        let mut coords = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let s = a + span * (i as f64 / steps as f64);
            coords.push(k.line_at(&self.line, (s / self.total_m).clamp(0., 1.))?);
        }
        Ok(Geometry::LineString {
            coordinates: coords,
        })
    }

    /// Remap a station from an ancestor course onto this clipped/refined child course using
    /// kernel projection, returning `None` if it lies beyond `max_lateral_m`.
    pub fn remap_pos(
        &self,
        k: &dyn SpatialKernel,
        parent: &CourseProfile,
        pos: CoursePos,
        max_lateral_m: f64,
    ) -> Result<Option<CoursePos>, String> {
        let (world_pt, _) = parent.sample_at(k, pos.station_m)?;
        let (mapped, lateral) = self.project(k, world_pt)?;
        Ok((lateral <= max_lateral_m).then_some(mapped))
    }

    /// Remap an interval from an ancestor course onto this clipped/refined child course, stepping
    /// continuously at physical `step_m` (no fixed step cap) and preserving partial coverage.
    pub fn remap_interval(
        &self,
        k: &dyn SpatialKernel,
        parent: &CourseProfile,
        interval: CourseInterval,
        step_m: f64,
        max_lateral_m: f64,
    ) -> Result<Option<CourseInterval>, String> {
        let len = interval.length_m();
        let step = step_m.max(1e-3);
        let steps = ((len / step).ceil() as usize).max(2);
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for i in 0..=steps {
            let s = interval.start_m + len * (i as f64 / steps as f64);
            let (world_pt, _) = parent.sample_at(k, s)?;
            let (mapped, lateral) = self.project(k, world_pt)?;
            if lateral <= max_lateral_m {
                lo = lo.min(mapped.station_m);
                hi = hi.max(mapped.station_m);
            }
        }
        if lo.is_finite() && hi.is_finite() {
            Ok(Some(CourseInterval::new(self.course, lo, hi, self.total_m)))
        } else {
            Ok(None)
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

/// Mint a deterministic identity for a newly discovered subject strictly from the map's
/// [`Lineage`], semantic parent scope, role tag, and discovery ordinal—never from rounded
/// coordinates or clipped-line station offsets.
///
/// Later child maps preserve this identity through reconciliation rather than re-hashing where
/// the subject landed.
pub fn lineage_discovery_id(lineage: Lineage, parent_scope: Id, tag: &str, ordinal: usize) -> Id {
    let mut name = Vec::with_capacity(16 + 8);
    name.extend_from_slice(&parent_scope.to_bytes());
    name.extend_from_slice(&(ordinal as u64).to_le_bytes());
    lineage.made(tag.as_bytes(), &name)
}

/// Cross-scale geographic representation metadata attached to a generation
/// [`crate::stage::ProcessFeature`] and published directly into GIS [`atlas_map::MapFeature`]
/// columns and tables (ADR 0029).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubjectMeta {
    /// Durable cross-map geographic identity (published as `MapFeature.place_id`, distinct from
    /// `MapFeature.entity_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_id: Option<Id>,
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
    pub fn with_place_id(mut self, id: Id) -> Self {
        self.place_id = Some(id);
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
