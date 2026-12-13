//! Named spatial roles, lightweight 2D course stretches, lineage identity, and stored semantic
//! relations.
//!
//! All distance, containment, and line queries delegate to the shared [`SpatialKernel`] in
//! `atlas-map` (GEOS + R-trees). Positions across scales are cartographically plausible rather
//! than exact surveyor chainage: courses use 2D stretch geometries directly instead of 1D
//! metre-station intervals.
use crate::spatial::{xy, Point};
use atlas_map::{
    spatial::SpatialKernel, Bounds, GeographicProfile, Geometry, Id, MapRelation, NamedRole,
    Position, SpatialRoleKind,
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

    /// Whether `candidate` lies within this locus's search domain via [`SpatialKernel::distance`].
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

    pub fn to_named_role(&self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Region {
                geometry: self.geometry.clone(),
            },
        )
    }
}

/// A 2D stretch along a named reference course (river reach, fault segment, road stretch).
///
/// Uses 2D geometry directly rather than 1D metre chainage so clipped or meandering child courses
/// relate to parent stretches spatially without fragile station remapping.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseStretch {
    pub course: Id,
    pub geometry: Geometry,
}

impl CourseStretch {
    pub fn new(course: Id, geometry: Geometry) -> Self {
        Self { course, geometry }
    }

    pub fn capture_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        k.bounds(&self.geometry)
    }

    pub fn length_m(&self, k: &dyn SpatialKernel) -> Result<f64, String> {
        k.length(&self.geometry)
    }

    /// Midpoint and approximate unit downstream tangent of this stretch.
    pub fn midpoint_and_tangent(&self, k: &dyn SpatialKernel) -> Result<(Point, Point), String> {
        sample_line_fraction(k, &self.geometry, 0.5)
    }

    pub fn to_named_role(&self, name: impl Into<String>) -> NamedRole {
        NamedRole::new(
            name,
            SpatialRoleKind::Course {
                geometry: self.geometry.clone(),
                course_id: Some(self.course),
            },
        )
    }
}

/// Sample position and approximate unit tangent at fraction `frac` (`0..=1`) along a line via
/// [`SpatialKernel::line_at`].
pub fn sample_line_fraction(
    k: &dyn SpatialKernel,
    line: &Geometry,
    frac: f64,
) -> Result<(Point, Point), String> {
    let f = frac.clamp(0., 1.);
    let pos = xy(k.line_at(line, f)?);
    let df = 1e-3;
    let p0 = xy(k.line_at(line, (f - df).max(0.))?);
    let p1 = xy(k.line_at(line, (f + df).min(1.))?);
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

/// Slice a sub-polyline covering fraction `[f0, f1]` of `line` at physical resolution `step_m`.
pub fn slice_line_fraction(
    k: &dyn SpatialKernel,
    line: &Geometry,
    f0: f64,
    f1: f64,
    step_m: f64,
) -> Result<Geometry, String> {
    let a = f0.clamp(0., 1.);
    let b = f1.clamp(a, 1.);
    let total = k.length(line)?;
    let span_m = (b - a) * total;
    let steps = if step_m > 0. && span_m > 0. {
        (span_m / step_m).ceil().max(1.) as usize
    } else {
        1
    };
    let mut coords = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = a + (b - a) * (i as f64 / steps as f64);
        coords.push(k.line_at(line, f)?);
    }
    Ok(Geometry::LineString {
        coordinates: coords,
    })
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

    pub fn capture_bounds(&self, k: &dyn SpatialKernel) -> Result<Bounds, String> {
        let b = k.bounds(&self.origin)?;
        let r = self.reach_m;
        Ok(Bounds(b.0 - r, b.1 - r, b.2 + r, b.3 + r))
    }

    pub fn distance_within(&self, k: &dyn SpatialKernel, p: Point) -> Result<Option<f64>, String> {
        let pt = Geometry::Point {
            coordinates: Position::XY(p),
        };
        let d = k.distance(&self.origin, &pt)?;
        Ok((d <= self.reach_m).then_some(d))
    }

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
    /// `0.0` = regular spacing; higher values in `0..=1` allow tighter clustering.
    pub clustering: f64,
}

impl Spacing {
    pub fn new(characteristic_m: f64, clustering: f64) -> Self {
        Self {
            characteristic_m: characteristic_m.max(0.),
            clustering: clustering.clamp(0., 1.),
        }
    }

    pub fn min_separation(self, neighbor_size_m: f64, candidate_size_m: f64) -> f64 {
        let base = self
            .characteristic_m
            .max(0.5 * (neighbor_size_m + candidate_size_m));
        base * (1. - self.clustering)
    }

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

/// Stored semantic relationships between geographic subjects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Relation {
    RepresentationOf { subject: Id, role: String },
    PartOf { whole: Id },
    ManifestationOf { causes: Vec<Id>, reason: String },
}

impl Relation {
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
/// [`Lineage`], semantic parent scope, role tag, and discovery ordinal—never from coordinates.
pub fn lineage_discovery_id(lineage: Lineage, parent_scope: Id, tag: &str, ordinal: usize) -> Id {
    let mut name = Vec::with_capacity(16 + 8);
    name.extend_from_slice(&parent_scope.to_bytes());
    name.extend_from_slice(&(ordinal as u64).to_le_bytes());
    lineage.made(tag.as_bytes(), &name)
}

/// Cross-scale geographic representation metadata attached to a generation
/// [`crate::stage::ProcessFeature`] and published directly into GIS [`atlas_map::MapFeature`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubjectMeta {
    /// Durable cross-map geographic identity (published as `MapFeature.place_id`, distinct from
    /// `MapFeature.entity_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place_id: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<GeographicProfile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<NamedRole>,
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
