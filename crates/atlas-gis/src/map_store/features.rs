//! Features from their rows: typed columns, WKB geometry, profiles, named roles, and relations.
use super::{description::unpack, MapStore};
use crate::{
    geographic_rows::{ProfileRow, RoleRow},
    sql::{column, Row, Value},
};
use atlas_map::{
    regions::as_region, Bounds, GeographicProfile, Id, MapFeature, MapFeatureCatalog, MapRelation,
    NamedRole,
};
use serde::Deserialize;
use std::{collections::BTreeMap, io};

#[derive(Deserialize)]
struct Catalog {
    values: BTreeMap<String, serde_json::Value>,
}
impl MapStore {
    /// Features from `map_features` rows, with their profiles, named roles, and relations.
    pub(super) fn features_from(&self, rows: &[Row]) -> io::Result<Vec<MapFeature>> {
        let mut features = Vec::with_capacity(rows.len());
        for row in rows {
            let mut feature = self.feature(row)?;
            let map_id = column(row, "map_id")?.clone();
            let revision = column(row, "revision")?.clone();
            feature.profile = self.profile(map_id.clone(), revision.clone(), feature.id)?;
            feature.roles = self.roles(map_id.clone(), revision.clone(), feature.id)?;
            feature.relations = self.relations(map_id, revision, feature.id)?;
            features.push(feature);
        }
        Ok(features)
    }
    fn profile(
        &self,
        map_id: Value,
        revision: Value,
        feature: Id,
    ) -> io::Result<Option<GeographicProfile>> {
        let Some(row) = self
            .db
            .query(
                "SELECT commitment,accounting,resolved_complete,res_existence,res_location,res_extent,res_structure,res_composition,res_relationships,authority_default,authority_dimensions FROM map_feature_profiles WHERE map_id=? AND revision=? AND feature_id=?",
                &[map_id, revision, feature.into()],
            )?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        let to_i16 = |v: i64| i16::try_from(v).map_err(io::Error::other);
        let profile = ProfileRow {
            commitment: to_i16(column(&row, "commitment")?.integer()?)?,
            accounting: column(&row, "accounting")?
                .optional_integer()?
                .map(to_i16)
                .transpose()?,
            resolved_complete: column(&row, "resolved_complete")?
                .optional_integer()?
                .map(|v| v != 0),
            res_existence: to_i16(column(&row, "res_existence")?.integer()?)?,
            res_location: to_i16(column(&row, "res_location")?.integer()?)?,
            res_extent: to_i16(column(&row, "res_extent")?.integer()?)?,
            res_structure: to_i16(column(&row, "res_structure")?.integer()?)?,
            res_composition: to_i16(column(&row, "res_composition")?.integer()?)?,
            res_relationships: to_i16(column(&row, "res_relationships")?.integer()?)?,
            authority_default: to_i16(column(&row, "authority_default")?.integer()?)?,
            authority_dimensions: column(&row, "authority_dimensions")?
                .optional_text()?
                .map(|t| serde_json::from_str(&t))
                .transpose()?,
        }
        .into_profile()?;
        Ok(Some(profile))
    }
    fn roles(&self, map_id: Value, revision: Value, feature: Id) -> io::Result<Vec<NamedRole>> {
        self.db
            .query(
                "SELECT ordinal,role_name,role_kind,geometry,uncertainty_m,characteristic_m,reach_m,strength,clustering,course_id,start_m,end_m,total_m,product,channel,bound_west,bound_south,bound_east,bound_north FROM map_feature_roles WHERE map_id=? AND revision=? AND feature_id=? ORDER BY ordinal",
                &[map_id, revision, feature.into()],
            )?
            .iter()
            .map(|row| {
                let geometry_wkb = match column(row, "geometry")? {
                    Value::Null => None,
                    v => Some(v.bytes()?.to_vec()),
                };
                let capture_bounds = match (
                    column(row, "bound_west")?.optional_real()?,
                    column(row, "bound_south")?.optional_real()?,
                    column(row, "bound_east")?.optional_real()?,
                    column(row, "bound_north")?.optional_real()?,
                ) {
                    (Some(w), Some(s), Some(e), Some(n)) => Some(Bounds(w, s, e, n)),
                    _ => None,
                };
                RoleRow {
                    ordinal: i32::try_from(column(row, "ordinal")?.integer()?)
                        .map_err(io::Error::other)?,
                    role_name: column(row, "role_name")?.text()?.into(),
                    role_kind: i16::try_from(column(row, "role_kind")?.integer()?)
                        .map_err(io::Error::other)?,
                    geometry_wkb,
                    capture_bounds,
                    capture_envelope_wkb: None,
                    uncertainty_m: column(row, "uncertainty_m")?.optional_real()?,
                    characteristic_m: column(row, "characteristic_m")?.optional_real()?,
                    reach_m: column(row, "reach_m")?.optional_real()?,
                    strength: column(row, "strength")?.optional_real()?,
                    clustering: column(row, "clustering")?.optional_real()?,
                    course_id: column(row, "course_id")?.optional_id()?,
                    start_m: column(row, "start_m")?.optional_real()?,
                    end_m: column(row, "end_m")?.optional_real()?,
                    total_m: column(row, "total_m")?.optional_real()?,
                    product: column(row, "product")?.optional_text()?,
                    channel: column(row, "channel")?.optional_text()?,
                }
                .into_role(&self.geometry)
            })
            .collect()
    }
    fn relations(
        &self,
        map_id: Value,
        revision: Value,
        feature: Id,
    ) -> io::Result<Vec<MapRelation>> {
        self.db
            .query(
                "SELECT kind,target_id,target_map_id,target_name FROM map_relations WHERE map_id=? AND revision=? AND feature_id=? ORDER BY ordinal",
                &[map_id, revision, feature.into()],
            )?
            .iter()
            .map(|row| {
                Ok(MapRelation {
                    target_id: column(row, "target_id")?.id()?,
                    target_map_id: column(row, "target_map_id")?.optional_id()?,
                    target_name: column(row, "target_name")?.text()?.into(),
                    kind: column(row, "kind")?.text()?.into(),
                })
            })
            .collect()
    }
    fn feature(&self, row: &Row) -> io::Result<MapFeature> {
        let catalog: Catalog = serde_json::from_str(column(row, "catalog")?.text()?)?;
        let footprint = match column(row, "footprint")? {
            Value::Null => None,
            value => {
                Some(as_region(self.geometry.decode(value.bytes()?)?).map_err(io::Error::other)?)
            }
        };
        Ok(MapFeature {
            id: column(row, "id")?.id()?,
            space_id: column(row, "space_id")?.id()?,
            entity_id: column(row, "entity_id")?.optional_id()?,
            place_id: column(row, "place_id")?.optional_id()?,
            layer_id: column(row, "layer_id")?.text()?.into(),
            name: column(row, "name")?.optional_text()?,
            kind: column(row, "kind")?.text()?.into(),
            type_id: column(row, "type_id")?.text()?.into(),
            catalog: MapFeatureCatalog {
                values: catalog.values,
                origin: column(row, "origin")?.text()?.into(),
                map_only: column(row, "map_only")?.flag()?,
            },
            geometry: self.geometry.decode(column(row, "geometry")?.bytes()?)?,
            footprint,
            profile: None,
            roles: Vec::new(),
            attributes: serde_json::from_str(column(row, "attributes")?.text()?)?,
            relations: Vec::new(),
            causes: unpack(column(row, "causes")?)?,
        })
    }
}
