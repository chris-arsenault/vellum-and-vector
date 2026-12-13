//! Typed row codecs for cross-scale geographic feature profiles and named spatial roles (ADR 0029),
//! shared by both SQLite (`map_store`) and PostGIS (`postgres_maps`).
use crate::native_map_geometry::NativeMapGeometry;
use atlas_map::{
    regions::rectangle, AuthoringLevel, Bounds, Commitment, CourseReference, DimensionResolution,
    FeatureAuthority, GeographicProfile, Geometry, Id, NamedRole, Position, ResolutionDimension,
    ResolutionState, SpatialRoleKind,
};
use std::{collections::BTreeMap, io};

/// Typed column representation of [`GeographicProfile`] for SQLite and PostGIS storage.
#[derive(Clone, Debug)]
pub(crate) struct ProfileRow {
    pub commitment: i16,
    pub accounting: Option<i16>,
    pub resolved_complete: Option<bool>,
    pub res_existence: i16,
    pub res_location: i16,
    pub res_extent: i16,
    pub res_structure: i16,
    pub res_composition: i16,
    pub res_relationships: i16,
    pub authority_default: i16,
    pub authority_dimensions: Option<serde_json::Value>,
}

impl ProfileRow {
    pub(crate) fn from_profile(p: &GeographicProfile) -> io::Result<Self> {
        let authority_dimensions = if p.authority.dimensions.is_empty() {
            None
        } else {
            Some(serde_json::to_value(&p.authority.dimensions)?)
        };
        Ok(Self {
            commitment: p.commitment.kind_code(),
            accounting: p.commitment.accounting_code(),
            resolved_complete: p.commitment.resolved_complete(),
            res_existence: p.resolution.existence.code(),
            res_location: p.resolution.location.code(),
            res_extent: p.resolution.extent.code(),
            res_structure: p.resolution.structure.code(),
            res_composition: p.resolution.composition.code(),
            res_relationships: p.resolution.relationships.code(),
            authority_default: p.authority.default.code(),
            authority_dimensions,
        })
    }

    pub(crate) fn into_profile(self) -> io::Result<GeographicProfile> {
        let commitment =
            Commitment::from_codes(self.commitment, self.accounting, self.resolved_complete)
                .map_err(io::Error::other)?;
        let resolution = ResolutionState {
            existence: DimensionResolution::from_code(self.res_existence)
                .map_err(io::Error::other)?,
            location: DimensionResolution::from_code(self.res_location)
                .map_err(io::Error::other)?,
            extent: DimensionResolution::from_code(self.res_extent).map_err(io::Error::other)?,
            structure: DimensionResolution::from_code(self.res_structure)
                .map_err(io::Error::other)?,
            composition: DimensionResolution::from_code(self.res_composition)
                .map_err(io::Error::other)?,
            relationships: DimensionResolution::from_code(self.res_relationships)
                .map_err(io::Error::other)?,
        };
        let default = AuthoringLevel::from_code(self.authority_default).map_err(io::Error::other)?;
        let dimensions: BTreeMap<ResolutionDimension, AuthoringLevel> =
            match self.authority_dimensions {
                Some(v) => serde_json::from_value(v)?,
                None => BTreeMap::new(),
            };
        Ok(GeographicProfile {
            commitment,
            resolution,
            authority: FeatureAuthority {
                default,
                dimensions,
            },
        })
    }
}

/// Typed column representation of one [`NamedRole`] with encoded WKB geometry and capture bounds.
#[derive(Clone, Debug)]
pub(crate) struct RoleRow {
    pub ordinal: i32,
    pub role_name: String,
    pub role_kind: i16,
    pub geometry_wkb: Option<Vec<u8>>,
    pub capture_bounds: Option<Bounds>,
    pub capture_envelope_wkb: Option<Vec<u8>>,
    pub uncertainty_m: Option<f64>,
    pub characteristic_m: Option<f64>,
    pub reach_m: Option<f64>,
    pub strength: Option<f64>,
    pub clustering: Option<f64>,
    pub course_id: Option<Id>,
    pub start_m: Option<f64>,
    pub end_m: Option<f64>,
    pub total_m: Option<f64>,
    pub product: Option<String>,
    pub channel: Option<String>,
}

impl RoleRow {
    pub(crate) fn from_role(
        codec: &NativeMapGeometry,
        precision: f64,
        ordinal: usize,
        named: &NamedRole,
    ) -> io::Result<Self> {
        let ordinal = i32::try_from(ordinal).map_err(io::Error::other)?;
        let encoded_geom = named
            .role
            .geometry()
            .as_ref()
            .map(|g| codec.encode(g, precision))
            .transpose()?;
        let capture_bounds = match &named.role {
            SpatialRoleKind::Locus {
                position,
                uncertainty_m,
            } => {
                let [x, y, _] = position.coordinates();
                let r = uncertainty_m.unwrap_or(0.).max(0.);
                Some(Bounds(x - r, y - r, x + r, y + r))
            }
            SpatialRoleKind::Site { position } => {
                let [x, y, _] = position.coordinates();
                Some(Bounds(x, y, x, y))
            }
            SpatialRoleKind::Body { .. }
            | SpatialRoleKind::Region { .. }
            | SpatialRoleKind::Course { .. }
            | SpatialRoleKind::Network { .. } => encoded_geom.as_ref().map(|e| e.bounds),
            SpatialRoleKind::Influence { reach_m, .. } => {
                let r = reach_m.max(0.);
                encoded_geom
                    .as_ref()
                    .map(|e| Bounds(e.bounds.0 - r, e.bounds.1 - r, e.bounds.2 + r, e.bounds.3 + r))
            }
            SpatialRoleKind::FieldRef { bounds, .. } => Some(*bounds),
            SpatialRoleKind::Spacing { .. } => None,
        };
        let capture_envelope_wkb = capture_bounds
            .map(|b| {
                let env_geom = if (b.2 - b.0).abs() <= precision && (b.3 - b.1).abs() <= precision {
                    Geometry::Point {
                        coordinates: Position::xy(b.0, b.1),
                    }
                } else {
                    let eps = precision.max(1e-6);
                    rectangle(Bounds(
                        b.0,
                        b.1,
                        if b.2 <= b.0 { b.0 + eps } else { b.2 },
                        if b.3 <= b.1 { b.1 + eps } else { b.3 },
                    ))
                };
                codec.encode(&env_geom, precision).map(|e| e.bytes)
            })
            .transpose()?;

        let mut row = Self {
            ordinal,
            role_name: named.name.clone(),
            role_kind: named.role.kind_code(),
            geometry_wkb: encoded_geom.map(|e| e.bytes),
            capture_bounds,
            capture_envelope_wkb,
            uncertainty_m: None,
            characteristic_m: None,
            reach_m: None,
            strength: None,
            clustering: None,
            course_id: None,
            start_m: None,
            end_m: None,
            total_m: None,
            product: None,
            channel: None,
        };
        match &named.role {
            SpatialRoleKind::Locus { uncertainty_m, .. } => {
                row.uncertainty_m = *uncertainty_m;
            }
            SpatialRoleKind::Site { .. }
            | SpatialRoleKind::Region { .. }
            | SpatialRoleKind::Network { .. } => {}
            SpatialRoleKind::Body {
                characteristic_m, ..
            } => {
                row.characteristic_m = Some(*characteristic_m);
            }
            SpatialRoleKind::Course { interval, .. } => {
                if let Some(iv) = interval {
                    row.course_id = Some(iv.course_id);
                    row.start_m = Some(iv.start_m);
                    row.end_m = Some(iv.end_m);
                    row.total_m = Some(iv.total_m);
                }
            }
            SpatialRoleKind::Influence {
                reach_m, strength, ..
            } => {
                row.reach_m = Some(*reach_m);
                row.strength = Some(*strength);
            }
            SpatialRoleKind::Spacing {
                characteristic_m,
                clustering,
            } => {
                row.characteristic_m = Some(*characteristic_m);
                row.clustering = Some(*clustering);
            }
            SpatialRoleKind::FieldRef {
                product, channel, ..
            } => {
                row.product = Some(product.clone());
                row.channel = Some(channel.clone());
            }
        }
        Ok(row)
    }

    pub(crate) fn into_role(self, codec: &NativeMapGeometry) -> io::Result<NamedRole> {
        let decode_geom = |bytes: Option<Vec<u8>>| -> io::Result<Geometry> {
            let b = bytes.ok_or_else(|| io::Error::other("Role row missing WKB geometry"))?;
            codec.decode(&b)
        };
        let point_pos = |bytes: Option<Vec<u8>>| -> io::Result<Position> {
            match decode_geom(bytes)? {
                Geometry::Point { coordinates } => Ok(coordinates),
                other => Err(io::Error::other(format!(
                    "Expected point geometry for Locus/Site role, found {other:?}"
                ))),
            }
        };
        let role = match self.role_kind {
            0 => SpatialRoleKind::Locus {
                position: point_pos(self.geometry_wkb)?,
                uncertainty_m: self.uncertainty_m,
            },
            1 => SpatialRoleKind::Site {
                position: point_pos(self.geometry_wkb)?,
            },
            2 => SpatialRoleKind::Body {
                geometry: decode_geom(self.geometry_wkb)?,
                characteristic_m: self.characteristic_m.unwrap_or(0.),
            },
            3 => SpatialRoleKind::Region {
                geometry: decode_geom(self.geometry_wkb)?,
            },
            4 => SpatialRoleKind::Course {
                geometry: decode_geom(self.geometry_wkb)?,
                interval: self.course_id.map(|course_id| CourseReference {
                    course_id,
                    start_m: self.start_m.unwrap_or(0.),
                    end_m: self.end_m.unwrap_or(0.),
                    total_m: self.total_m.unwrap_or(0.),
                }),
            },
            5 => SpatialRoleKind::Network {
                geometry: decode_geom(self.geometry_wkb)?,
            },
            6 => SpatialRoleKind::Influence {
                origin: decode_geom(self.geometry_wkb)?,
                reach_m: self.reach_m.unwrap_or(0.),
                strength: self.strength.unwrap_or(0.),
            },
            7 => SpatialRoleKind::Spacing {
                characteristic_m: self.characteristic_m.unwrap_or(0.),
                clustering: self.clustering.unwrap_or(0.),
            },
            8 => SpatialRoleKind::FieldRef {
                product: self.product.unwrap_or_default(),
                channel: self.channel.unwrap_or_default(),
                bounds: self.capture_bounds.unwrap_or(Bounds(0., 0., 0., 0.)),
            },
            other => {
                return Err(io::Error::other(format!(
                    "Unknown SpatialRoleKind code {other}"
                )));
            }
        };
        Ok(NamedRole {
            name: self.role_name,
            role,
        })
    }
}
