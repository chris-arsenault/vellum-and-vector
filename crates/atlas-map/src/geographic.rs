//! First-class cross-scale geographic feature axes shared by GIS and generation (ADR 0029).
//!
//! A geographic feature sits at the intersection of orthogonal axes rather than a single geometry
//! type or 1D completeness ladder:
//! - [`Commitment`]: what the map actually knows (`Potential`, `Distribution`, `Established`,
//!   `Resolved`) and whether an aggregate covers the whole population or only the remainder.
//! - [`ResolutionState`]: six *independent* geographic resolution dimensions (`existence`,
//!   `location`, `extent`, `structure`, `composition`, `relationships`), each `Open`,
//!   `Approximate`, or `Determined`.
//! - [`FeatureAuthority`]: authoring intent (`Generated`, `Preferred`, `Required`, `Pinned`)
//!   independent of geographic resolution, with optional per-dimension overrides.
//! - [`NamedRole`] / [`SpatialRoleKind`]: multiple named spatial roles on one subject separating
//!   physical `Body`, search `Locus`, downstream `Influence`, neighbor `Spacing`, reference-course
//!   `Course`, `Network`, `Region`, `Site`, and HPC `FieldRef` pointers.
use crate::{spatial::SpatialKernel, Bounds, Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

/// Whether an aggregate [`Commitment::Distribution`] describes the whole population or only the
/// unresolved remainder after already-established landmarks have been accounted for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PopulationAccounting {
    #[default]
    WholePopulation,
    UnresolvedRemainder,
}

impl PopulationAccounting {
    pub fn code(self) -> i16 {
        match self {
            Self::WholePopulation => 0,
            Self::UnresolvedRemainder => 1,
        }
    }

    pub fn from_code(code: i16) -> Result<Self, String> {
        match code {
            0 => Ok(Self::WholePopulation),
            1 => Ok(Self::UnresolvedRemainder),
            other => Err(format!("Unknown PopulationAccounting code {other}")),
        }
    }
}

/// What a map actually commits to knowing about this geographic subject.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Commitment {
    /// Favorable conditions exist; zero, one, or several outcomes are all valid under refinement.
    Potential,
    /// Phenomenon exists in aggregate; a small crop may legitimately resolve empty.
    Distribution {
        #[serde(default)]
        accounting: PopulationAccounting,
    },
    /// A particular named/identified occurrence exists and must be continued under refinement.
    #[default]
    Established,
    /// Particular internal parts or arrangements are already known.
    Resolved {
        /// True when no additional peer parts should be synthesized under this whole.
        #[serde(default)]
        complete: bool,
    },
}

impl Commitment {
    pub fn kind_code(self) -> i16 {
        match self {
            Self::Potential => 0,
            Self::Distribution { .. } => 1,
            Self::Established => 2,
            Self::Resolved { .. } => 3,
        }
    }

    pub fn accounting_code(self) -> Option<i16> {
        match self {
            Self::Distribution { accounting } => Some(accounting.code()),
            _ => None,
        }
    }

    pub fn resolved_complete(self) -> Option<bool> {
        match self {
            Self::Resolved { complete } => Some(complete),
            _ => None,
        }
    }

    pub fn from_codes(
        kind: i16,
        accounting: Option<i16>,
        complete: Option<bool>,
    ) -> Result<Self, String> {
        match kind {
            0 => Ok(Self::Potential),
            1 => Ok(Self::Distribution {
                accounting: PopulationAccounting::from_code(accounting.unwrap_or(0))?,
            }),
            2 => Ok(Self::Established),
            3 => Ok(Self::Resolved {
                complete: complete.unwrap_or(false),
            }),
            other => Err(format!("Unknown Commitment kind code {other}")),
        }
    }
}

/// Resolution level along one independent geographic dimension.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS,
)]
#[serde(rename_all = "camelCase")]
pub enum DimensionResolution {
    #[default]
    Open,
    Approximate,
    Determined,
}

impl DimensionResolution {
    pub fn code(self) -> i16 {
        match self {
            Self::Open => 0,
            Self::Approximate => 1,
            Self::Determined => 2,
        }
    }

    pub fn from_code(code: i16) -> Result<Self, String> {
        match code {
            0 => Ok(Self::Open),
            1 => Ok(Self::Approximate),
            2 => Ok(Self::Determined),
            other => Err(format!("Unknown DimensionResolution code {other}")),
        }
    }
}

/// The six independent dimensions of geographic resolution (no global completeness score).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ResolutionDimension {
    Existence,
    Location,
    Extent,
    Structure,
    Composition,
    Relationships,
}

/// Independent resolution status across all six geographic dimensions.
///
/// A named fortress can have `location = Determined` and `structure = Open`; an iconic world
/// waterfall can have `existence = Determined`, `relationships = Determined`, `location =
/// Approximate`, and `extent`/`structure`/`composition = Open`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolutionState {
    pub existence: DimensionResolution,
    pub location: DimensionResolution,
    pub extent: DimensionResolution,
    pub structure: DimensionResolution,
    pub composition: DimensionResolution,
    pub relationships: DimensionResolution,
}

impl ResolutionState {
    pub fn get(self, dimension: ResolutionDimension) -> DimensionResolution {
        match dimension {
            ResolutionDimension::Existence => self.existence,
            ResolutionDimension::Location => self.location,
            ResolutionDimension::Extent => self.extent,
            ResolutionDimension::Structure => self.structure,
            ResolutionDimension::Composition => self.composition,
            ResolutionDimension::Relationships => self.relationships,
        }
    }

    pub fn set(&mut self, dimension: ResolutionDimension, value: DimensionResolution) {
        match dimension {
            ResolutionDimension::Existence => self.existence = value,
            ResolutionDimension::Location => self.location = value,
            ResolutionDimension::Extent => self.extent = value,
            ResolutionDimension::Structure => self.structure = value,
            ResolutionDimension::Composition => self.composition = value,
            ResolutionDimension::Relationships => self.relationships = value,
        }
    }

    /// Coarse swath or favorable corridor: existence open, location approximate, everything else open.
    pub fn swath(relationships: DimensionResolution) -> Self {
        Self {
            existence: DimensionResolution::Open,
            location: DimensionResolution::Approximate,
            extent: DimensionResolution::Open,
            structure: DimensionResolution::Open,
            composition: DimensionResolution::Open,
            relationships,
        }
    }

    /// Coarse established landmark (e.g. world Niagara or giant volcano): existence known,
    /// approximate location/extent, open internal anatomy.
    pub fn coarse_landmark(
        extent: DimensionResolution,
        relationships: DimensionResolution,
    ) -> Self {
        Self {
            existence: DimensionResolution::Determined,
            location: DimensionResolution::Approximate,
            extent,
            structure: DimensionResolution::Open,
            composition: DimensionResolution::Open,
            relationships,
        }
    }

    /// Fully localized and articulated subject.
    pub fn determined() -> Self {
        Self {
            existence: DimensionResolution::Determined,
            location: DimensionResolution::Determined,
            extent: DimensionResolution::Determined,
            structure: DimensionResolution::Determined,
            composition: DimensionResolution::Determined,
            relationships: DimensionResolution::Determined,
        }
    }

    /// Monotonically combine a parent's resolution state with finer child evidence so matched
    /// subjects advance newly resolved dimensions without losing what the parent already settled.
    pub fn advance(self, finer: Self) -> Self {
        Self {
            existence: self.existence.max(finer.existence),
            location: self.location.max(finer.location),
            extent: self.extent.max(finer.extent),
            structure: self.structure.max(finer.structure),
            composition: self.composition.max(finer.composition),
            relationships: self.relationships.max(finer.relationships),
        }
    }
}

/// Authoring authority, independent of geographic resolution.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS,
)]
#[serde(rename_all = "camelCase")]
pub enum AuthoringLevel {
    /// Produced by generation and accepted; survives compatible refinement.
    #[default]
    Generated,
    /// Soft worldbuilder preference; favors compatible placement without failing if unavailable.
    Preferred,
    /// Hard worldbuilder requirement (may still have open/approximate location or structure).
    Required,
    /// Explicitly locked by the author; refinement must not move or replace this dimension.
    Pinned,
}

impl AuthoringLevel {
    pub fn is_locked(self) -> bool {
        matches!(self, Self::Required | Self::Pinned)
    }

    pub fn code(self) -> i16 {
        match self {
            Self::Generated => 0,
            Self::Preferred => 1,
            Self::Required => 2,
            Self::Pinned => 3,
        }
    }

    pub fn from_code(code: i16) -> Result<Self, String> {
        match code {
            0 => Ok(Self::Generated),
            1 => Ok(Self::Preferred),
            2 => Ok(Self::Required),
            3 => Ok(Self::Pinned),
            other => Err(format!("Unknown AuthoringLevel code {other}")),
        }
    }
}

/// Authoring authority across a feature, with optional per-dimension overrides (e.g. a fortress
/// whose `location` is `Pinned` while its `structure` remains `Generated`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeatureAuthority {
    #[serde(default)]
    pub default: AuthoringLevel,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dimensions: BTreeMap<ResolutionDimension, AuthoringLevel>,
}

impl FeatureAuthority {
    pub fn generated() -> Self {
        Self::default()
    }

    pub fn preferred() -> Self {
        Self {
            default: AuthoringLevel::Preferred,
            dimensions: BTreeMap::new(),
        }
    }

    pub fn required() -> Self {
        Self {
            default: AuthoringLevel::Required,
            dimensions: BTreeMap::new(),
        }
    }

    pub fn pinned() -> Self {
        Self {
            default: AuthoringLevel::Pinned,
            dimensions: BTreeMap::new(),
        }
    }

    pub fn with_dimension(mut self, dim: ResolutionDimension, level: AuthoringLevel) -> Self {
        self.dimensions.insert(dim, level);
        self
    }

    pub fn level_for(&self, dim: ResolutionDimension) -> AuthoringLevel {
        self.dimensions.get(&dim).copied().unwrap_or(self.default)
    }

    pub fn is_locked(&self, dim: ResolutionDimension) -> bool {
        self.level_for(dim).is_locked()
    }

    pub fn is_any_locked(&self) -> bool {
        self.default.is_locked() || self.dimensions.values().any(|l| l.is_locked())
    }
}

/// Complete cross-scale epistemic, resolution, and authority profile of a geographic feature.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeographicProfile {
    pub commitment: Commitment,
    pub resolution: ResolutionState,
    #[serde(default)]
    pub authority: FeatureAuthority,
}

impl GeographicProfile {
    pub fn new(
        commitment: Commitment,
        resolution: ResolutionState,
        authority: FeatureAuthority,
    ) -> Self {
        Self {
            commitment,
            resolution,
            authority,
        }
    }
}

/// Physical station interval anchored to a directed reference course (river reach, road, fault).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CourseReference {
    pub course_id: Id,
    pub start_m: f64,
    pub end_m: f64,
    pub total_m: f64,
}

/// Spatial role payload distinguishing geographic meaning behind shared geometry primitives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SpatialRoleKind {
    /// Organizing location with optional positional uncertainty (search domain, never a physical circle).
    Locus {
        position: Position,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        uncertainty_m: Option<f64>,
    },
    /// Individually situated occurrence (spring, particular waterfall lip, entrance).
    Site { position: Position },
    /// Occupied physical extent of a discrete thing (edifice, urban footprint, cataract body).
    Body {
        geometry: Geometry,
        characteristic_m: f64,
    },
    /// Ground sharing a character or classification (province, marsh complex, swath).
    Region { geometry: Geometry },
    /// Directed path or reference-course stretch (river centerline, crest line, road).
    Course {
        geometry: Geometry,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        interval: Option<CourseReference>,
    },
    /// Connected courses and junctions (fissure system, channel network, streets).
    Network { geometry: Geometry },
    /// Reach of downstream effect (thermal warmth, spray, ward, brine seepage); pads capture bounds.
    Influence {
        origin: Geometry,
        reach_m: f64,
        strength: f64,
    },
    /// Characteristic neighbor spacing and clustering factor (no circular boundary implied).
    Spacing {
        characteristic_m: f64,
        clustering: f64,
    },
    /// Pointer to a typed numerical/raster band owned by a generation product (zero grid duplication).
    FieldRef {
        product: String,
        channel: String,
        bounds: Bounds,
    },
}

impl SpatialRoleKind {
    pub fn kind_code(&self) -> i16 {
        match self {
            Self::Locus { .. } => 0,
            Self::Site { .. } => 1,
            Self::Body { .. } => 2,
            Self::Region { .. } => 3,
            Self::Course { .. } => 4,
            Self::Network { .. } => 5,
            Self::Influence { .. } => 6,
            Self::Spacing { .. } => 7,
            Self::FieldRef { .. } => 8,
        }
    }

    /// Underlying GIS geometry carried by this role, if any (`Spacing` and `FieldRef` carry bounds
    /// or parameters without a vector geometry).
    pub fn geometry(&self) -> Option<Geometry> {
        match self {
            Self::Locus { position, .. } | Self::Site { position } => Some(Geometry::Point {
                coordinates: *position,
            }),
            Self::Body { geometry, .. }
            | Self::Region { geometry }
            | Self::Course { geometry, .. }
            | Self::Network { geometry } => Some(geometry.clone()),
            Self::Influence { origin, .. } => Some(origin.clone()),
            Self::Spacing { .. } | Self::FieldRef { .. } => None,
        }
    }

    /// Spatial capture bounds covering this role's geometry plus any search uncertainty or
    /// downstream influence reach so off-map causes intersecting a child frame are captured.
    pub fn capture_bounds(&self, kernel: &dyn SpatialKernel) -> Result<Option<Bounds>, String> {
        match self {
            Self::Locus {
                position,
                uncertainty_m,
            } => {
                let [x, y, _] = position.coordinates();
                let r = uncertainty_m.unwrap_or(0.).max(0.);
                Ok(Some(Bounds(x - r, y - r, x + r, y + r)))
            }
            Self::Site { position } => {
                let [x, y, _] = position.coordinates();
                Ok(Some(Bounds(x, y, x, y)))
            }
            Self::Body { geometry, .. }
            | Self::Region { geometry }
            | Self::Course { geometry, .. }
            | Self::Network { geometry } => Ok(Some(kernel.bounds(geometry)?)),
            Self::Influence {
                origin, reach_m, ..
            } => {
                let Bounds(w, s, e, n) = kernel.bounds(origin)?;
                let r = reach_m.max(0.);
                Ok(Some(Bounds(w - r, s - r, e + r, n + r)))
            }
            Self::FieldRef { bounds, .. } => Ok(Some(*bounds)),
            Self::Spacing { .. } => Ok(None),
        }
    }
}

/// A named spatial role exposed by a geographic subject (e.g. `"edifice"`, `"geothermal"`,
/// `"reach-interval"`, `"crest"`, `"mist"`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NamedRole {
    pub name: String,
    pub role: SpatialRoleKind,
}

impl NamedRole {
    pub fn new(name: impl Into<String>, role: SpatialRoleKind) -> Self {
        Self {
            name: name.into(),
            role,
        }
    }

    pub fn capture_bounds(&self, kernel: &dyn SpatialKernel) -> Result<Option<Bounds>, String> {
        self.role.capture_bounds(kernel)
    }
}

/// TypeScript contract declarations for the cross-scale geographic feature model.
pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    vec![
        PopulationAccounting::decl(cfg),
        Commitment::decl(cfg),
        DimensionResolution::decl(cfg),
        ResolutionDimension::decl(cfg),
        ResolutionState::decl(cfg),
        AuthoringLevel::decl(cfg),
        FeatureAuthority::decl(cfg),
        GeographicProfile::decl(cfg),
        CourseReference::decl(cfg),
        SpatialRoleKind::decl(cfg),
        NamedRole::decl(cfg),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolution_dimensions_and_authority_stay_independent() {
        let mut res = ResolutionState::coarse_landmark(
            DimensionResolution::Open,
            DimensionResolution::Determined,
        );
        assert_eq!(res.existence, DimensionResolution::Determined);
        assert_eq!(res.location, DimensionResolution::Approximate);
        assert_eq!(res.structure, DimensionResolution::Open);
        assert_eq!(res.relationships, DimensionResolution::Determined);
        res.set(
            ResolutionDimension::Location,
            DimensionResolution::Determined,
        );
        assert_eq!(
            res.get(ResolutionDimension::Location),
            DimensionResolution::Determined
        );
        assert_eq!(
            res.get(ResolutionDimension::Structure),
            DimensionResolution::Open
        );

        let auth = FeatureAuthority::generated()
            .with_dimension(ResolutionDimension::Existence, AuthoringLevel::Required)
            .with_dimension(ResolutionDimension::Location, AuthoringLevel::Pinned);
        assert!(auth.is_locked(ResolutionDimension::Existence));
        assert!(auth.is_locked(ResolutionDimension::Location));
        assert!(!auth.is_locked(ResolutionDimension::Structure));
        assert!(auth.is_any_locked());
    }

    #[test]
    fn commitment_and_enum_codes_round_trip() {
        for c in [
            Commitment::Potential,
            Commitment::Distribution {
                accounting: PopulationAccounting::WholePopulation,
            },
            Commitment::Distribution {
                accounting: PopulationAccounting::UnresolvedRemainder,
            },
            Commitment::Established,
            Commitment::Resolved { complete: false },
            Commitment::Resolved { complete: true },
        ] {
            let decoded =
                Commitment::from_codes(c.kind_code(), c.accounting_code(), c.resolved_complete())
                    .unwrap();
            assert_eq!(decoded, c);
        }
    }
}
