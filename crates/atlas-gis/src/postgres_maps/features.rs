//! Features as rows: typed columns, WKB geometry, geographic profiles, named roles, and relations.
use super::{description::get, id, records::Open, uuid, uuids, PostgresMaps, Wkb};
use crate::{
    geographic_rows::{ProfileRow, RoleRow},
    map_store::space,
};
use atlas_map::{
    regions::{as_geometry, as_region},
    Bounds, GeographicProfile, Id, LayerSource, MapFeature, MapFeatureCatalog, MapRef, MapRelation,
    NamedRole,
};
use postgres::{
    binary_copy::BinaryCopyInWriter,
    types::{ToSql, Type},
    Row,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

/// The registry's derived values. Their column labels are the map's registry column rows.
#[derive(Serialize, Deserialize)]
struct Catalog {
    values: BTreeMap<String, serde_json::Value>,
}
pub(super) const FEATURE_COLUMNS: &str = "f.map_id,f.revision,f.id,f.space_id,f.layer_id,f.type_id,f.kind,f.name,f.entity_id,f.place_id,f.origin,f.map_only,ST_AsBinary(f.geometry) AS geometry_wkb,ST_AsBinary(f.footprint) AS footprint_wkb,f.attributes,f.catalog,f.causes";

impl PostgresMaps {
    /// Writes features that belong to a published vector type in their layer's space.
    pub(super) fn write_features(&self, open: &Open, features: Vec<MapFeature>) -> io::Result<()> {
        if features.is_empty() {
            return Ok(());
        }
        let map = &open.map;
        let (map_id, revision) = (uuid(map.reference.map_id), uuid(map.reference.revision));
        let geometry = self.geometry_type()?;
        let mut db = self.db.borrow_mut();
        let sink = db.copy_in("COPY map.features(map_id,revision,id,space_id,layer_id,type_id,kind,name,entity_id,place_id,origin,map_only,geometry,footprint,attributes,catalog,causes) FROM STDIN BINARY").map_err(super::database_error)?;
        let types = [
            Type::UUID,
            Type::UUID,
            Type::UUID,
            Type::UUID,
            Type::TEXT,
            Type::TEXT,
            Type::TEXT,
            Type::TEXT,
            Type::UUID,
            Type::UUID,
            Type::TEXT,
            Type::BOOL,
            geometry.clone(),
            geometry,
            Type::JSONB,
            Type::JSONB,
            Type::TEXT_ARRAY,
        ];
        let mut writer = BinaryCopyInWriter::new(sink, &types);
        let mut relations = Vec::new();
        let mut profiles = Vec::new();
        let mut roles = Vec::new();
        for feature in features {
            feature.validate_people().map_err(io::Error::other)?;
            open.check(&feature)?;
            let precision = space(map, feature.space_id)?.precision;
            let shape = Wkb(self.geometry.encode(&feature.geometry, precision)?.bytes);
            let footprint = feature
                .footprint
                .as_ref()
                .map(|f| self.geometry.encode(&as_geometry(f), precision))
                .transpose()?
                .map(|e| Wkb(e.bytes));
            let attributes = serde_json::to_value(&feature.attributes)?;
            let catalog = serde_json::to_value(Catalog {
                values: feature.catalog.values,
            })?;
            let (id, space_id) = (uuid(feature.id), uuid(feature.space_id));
            let entity = feature.entity_id.map(uuid);
            let place = feature.place_id.map(uuid);
            let row: Vec<&(dyn ToSql + Sync)> = vec![
                &map_id,
                &revision,
                &id,
                &space_id,
                &feature.layer_id,
                &feature.type_id,
                &feature.kind,
                &feature.name,
                &entity,
                &place,
                &feature.catalog.origin,
                &feature.catalog.map_only,
                &shape,
                &footprint,
                &attributes,
                &catalog,
                &feature.causes,
            ];
            writer.write(&row).map_err(super::database_error)?;
            if let Some(profile) = feature.profile {
                profiles.push((feature.id, ProfileRow::from_profile(&profile)?));
            }
            if !feature.roles.is_empty() {
                let mut encoded_roles = Vec::with_capacity(feature.roles.len());
                for (ordinal, role) in feature.roles.iter().enumerate() {
                    encoded_roles.push(RoleRow::from_role(
                        &self.geometry,
                        precision,
                        ordinal,
                        role,
                    )?);
                }
                roles.push((feature.id, encoded_roles));
            }
            relations.push((feature.id, feature.relations));
        }
        writer.finish().map_err(super::database_error)?;
        drop(db);
        self.write_relations(&map.reference, relations)?;
        self.write_profiles(&map.reference, profiles)?;
        self.write_roles(&map.reference, roles)
    }
    fn write_profiles(&self, r: &MapRef, profiles: Vec<(Id, ProfileRow)>) -> io::Result<()> {
        if profiles.is_empty() {
            return Ok(());
        }
        let (map_id, revision) = (uuid(r.map_id), uuid(r.revision));
        let mut db = self.db.borrow_mut();
        let sink = db.copy_in("COPY map.feature_profiles(map_id,revision,feature_id,commitment,accounting,resolved_complete,res_existence,res_location,res_extent,res_structure,res_composition,res_relationships,authority_default,authority_dimensions) FROM STDIN BINARY").map_err(super::database_error)?;
        let types = [
            Type::UUID,
            Type::UUID,
            Type::UUID,
            Type::INT2,
            Type::INT2,
            Type::BOOL,
            Type::INT2,
            Type::INT2,
            Type::INT2,
            Type::INT2,
            Type::INT2,
            Type::INT2,
            Type::INT2,
            Type::JSONB,
        ];
        let mut writer = BinaryCopyInWriter::new(sink, &types);
        for (feature, p) in profiles {
            let feature = uuid(feature);
            let row: Vec<&(dyn ToSql + Sync)> = vec![
                &map_id,
                &revision,
                &feature,
                &p.commitment,
                &p.accounting,
                &p.resolved_complete,
                &p.res_existence,
                &p.res_location,
                &p.res_extent,
                &p.res_structure,
                &p.res_composition,
                &p.res_relationships,
                &p.authority_default,
                &p.authority_dimensions,
            ];
            writer.write(&row).map_err(super::database_error)?;
        }
        writer.finish().map_err(super::database_error)?;
        Ok(())
    }
    fn write_roles(&self, r: &MapRef, roles: Vec<(Id, Vec<RoleRow>)>) -> io::Result<()> {
        if roles.is_empty() {
            return Ok(());
        }
        let (map_id, revision) = (uuid(r.map_id), uuid(r.revision));
        let geometry = self.geometry_type()?;
        let mut db = self.db.borrow_mut();
        let sink = db.copy_in("COPY map.feature_roles(map_id,revision,feature_id,ordinal,role_name,role_kind,geometry,capture_envelope,uncertainty_m,characteristic_m,reach_m,strength,clustering,course_id,start_m,end_m,total_m,product,channel,bound_west,bound_south,bound_east,bound_north) FROM STDIN BINARY").map_err(super::database_error)?;
        let types = [
            Type::UUID,
            Type::UUID,
            Type::UUID,
            Type::INT4,
            Type::TEXT,
            Type::INT2,
            geometry.clone(),
            geometry,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::UUID,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::TEXT,
            Type::TEXT,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::FLOAT8,
            Type::FLOAT8,
        ];
        let mut writer = BinaryCopyInWriter::new(sink, &types);
        for (feature, list) in roles {
            let feature = uuid(feature);
            for item in list {
                let geom = item.geometry_wkb.map(Wkb);
                let env = item.capture_envelope_wkb.map(Wkb);
                let course = item.course_id.map(uuid);
                let (bw, bs, be, bn) = item.capture_bounds.map_or((None, None, None, None), |b| {
                    (Some(b.0), Some(b.1), Some(b.2), Some(b.3))
                });
                let row: Vec<&(dyn ToSql + Sync)> = vec![
                    &map_id,
                    &revision,
                    &feature,
                    &item.ordinal,
                    &item.role_name,
                    &item.role_kind,
                    &geom,
                    &env,
                    &item.uncertainty_m,
                    &item.characteristic_m,
                    &item.reach_m,
                    &item.strength,
                    &item.clustering,
                    &course,
                    &item.start_m,
                    &item.end_m,
                    &item.total_m,
                    &item.product,
                    &item.channel,
                    &bw,
                    &bs,
                    &be,
                    &bn,
                ];
                writer.write(&row).map_err(super::database_error)?;
            }
        }
        writer.finish().map_err(super::database_error)?;
        Ok(())
    }
    fn write_relations(
        &self,
        r: &MapRef,
        relations: Vec<(Id, Vec<MapRelation>)>,
    ) -> io::Result<()> {
        let (map_id, revision) = (uuid(r.map_id), uuid(r.revision));
        let mut db = self.db.borrow_mut();
        let sink = db.copy_in("COPY map.relations(map_id,revision,feature_id,ordinal,kind,target_id,target_map_id,target_name) FROM STDIN BINARY").map_err(super::database_error)?;
        let types = [
            Type::UUID,
            Type::UUID,
            Type::UUID,
            Type::INT4,
            Type::TEXT,
            Type::UUID,
            Type::UUID,
            Type::TEXT,
        ];
        let mut writer = BinaryCopyInWriter::new(sink, &types);
        for (feature, list) in relations {
            let feature = uuid(feature);
            for (ordinal, relation) in list.iter().enumerate() {
                let ordinal = i32::try_from(ordinal).map_err(io::Error::other)?;
                let target = uuid(relation.target_id);
                let target_map = relation.target_map_id.map(uuid);
                let row: Vec<&(dyn ToSql + Sync)> = vec![
                    &map_id,
                    &revision,
                    &feature,
                    &ordinal,
                    &relation.kind,
                    &target,
                    &target_map,
                    &relation.target_name,
                ];
                writer.write(&row).map_err(super::database_error)?;
            }
        }
        writer.finish().map_err(super::database_error)?;
        Ok(())
    }
    pub(super) fn remove_features(&self, r: &MapRef, ids: &[Id]) -> io::Result<()> {
        self.execute(
            "DELETE FROM map.features WHERE map_id=$1 AND revision=$2 AND id=ANY($3)",
            &[&uuid(r.map_id), &uuid(r.revision), &uuids(ids)],
        )?;
        Ok(())
    }
    /// PostGIS's `geometry` type, whose identity differs between databases.
    pub(super) fn geometry_type(&self) -> io::Result<Type> {
        if let Some(found) = self.geometry_type.borrow().as_ref() {
            return Ok(found.clone());
        }
        let statement = self
            .db
            .borrow_mut()
            .prepare("SELECT $1::geometry")
            .map_err(super::database_error)?;
        let found = statement.params()[0].clone();
        self.geometry_type.replace(Some(found.clone()));
        Ok(found)
    }
    /// Features from rows selected with `FEATURE_COLUMNS`, with profiles, roles, and relations.
    pub(super) fn features_from(&self, rows: &[Row]) -> io::Result<Vec<MapFeature>> {
        let mut features = rows
            .iter()
            .map(|row| self.feature(row))
            .collect::<io::Result<Vec<_>>>()?;
        let mut by_map: BTreeMap<(uuid::Uuid, uuid::Uuid), Vec<uuid::Uuid>> = BTreeMap::new();
        for row in rows {
            by_map
                .entry((get(row, "map_id")?, get(row, "revision")?))
                .or_default()
                .push(get(row, "id")?);
        }
        let mut relations: BTreeMap<Id, Vec<MapRelation>> = BTreeMap::new();
        let mut profiles: BTreeMap<Id, GeographicProfile> = BTreeMap::new();
        let mut roles: BTreeMap<Id, Vec<NamedRole>> = BTreeMap::new();
        for ((map_id, revision), ids) in by_map {
            for row in self.query(
                "SELECT feature_id,kind,target_id,target_map_id,target_name FROM map.relations
                 WHERE map_id=$1 AND revision=$2 AND feature_id=ANY($3) ORDER BY feature_id,ordinal",
                &[&map_id, &revision, &ids],
            )? {
                relations
                    .entry(id(get(&row, "feature_id")?))
                    .or_default()
                    .push(MapRelation {
                        target_id: id(get(&row, "target_id")?),
                        target_map_id: get::<Option<uuid::Uuid>>(&row, "target_map_id")?.map(id),
                        target_name: get(&row, "target_name")?,
                        kind: get(&row, "kind")?,
                    });
            }
            for row in self.query(
                "SELECT feature_id,commitment,accounting,resolved_complete,res_existence,res_location,res_extent,res_structure,res_composition,res_relationships,authority_default,authority_dimensions FROM map.feature_profiles
                 WHERE map_id=$1 AND revision=$2 AND feature_id=ANY($3)",
                &[&map_id, &revision, &ids],
            )? {
                let fid = id(get(&row, "feature_id")?);
                let p = ProfileRow {
                    commitment: get(&row, "commitment")?,
                    accounting: get(&row, "accounting")?,
                    resolved_complete: get(&row, "resolved_complete")?,
                    res_existence: get(&row, "res_existence")?,
                    res_location: get(&row, "res_location")?,
                    res_extent: get(&row, "res_extent")?,
                    res_structure: get(&row, "res_structure")?,
                    res_composition: get(&row, "res_composition")?,
                    res_relationships: get(&row, "res_relationships")?,
                    authority_default: get(&row, "authority_default")?,
                    authority_dimensions: get(&row, "authority_dimensions")?,
                }
                .into_profile()?;
                profiles.insert(fid, p);
            }
            for row in self.query(
                "SELECT feature_id,ordinal,role_name,role_kind,ST_AsBinary(geometry) AS geometry_wkb,uncertainty_m,characteristic_m,reach_m,strength,clustering,course_id,start_m,end_m,total_m,product,channel,bound_west,bound_south,bound_east,bound_north FROM map.feature_roles
                 WHERE map_id=$1 AND revision=$2 AND feature_id=ANY($3) ORDER BY feature_id,ordinal",
                &[&map_id, &revision, &ids],
            )? {
                let fid = id(get(&row, "feature_id")?);
                let capture_bounds = match (
                    get::<Option<f64>>(&row, "bound_west")?,
                    get::<Option<f64>>(&row, "bound_south")?,
                    get::<Option<f64>>(&row, "bound_east")?,
                    get::<Option<f64>>(&row, "bound_north")?,
                ) {
                    (Some(w), Some(s), Some(e), Some(n)) => Some(Bounds(w, s, e, n)),
                    _ => None,
                };
                let role = RoleRow {
                    ordinal: get(&row, "ordinal")?,
                    role_name: get(&row, "role_name")?,
                    role_kind: get(&row, "role_kind")?,
                    geometry_wkb: get(&row, "geometry_wkb")?,
                    capture_bounds,
                    capture_envelope_wkb: None,
                    uncertainty_m: get(&row, "uncertainty_m")?,
                    characteristic_m: get(&row, "characteristic_m")?,
                    reach_m: get(&row, "reach_m")?,
                    strength: get(&row, "strength")?,
                    clustering: get(&row, "clustering")?,
                    course_id: get::<Option<uuid::Uuid>>(&row, "course_id")?.map(id),
                    start_m: get(&row, "start_m")?,
                    end_m: get(&row, "end_m")?,
                    total_m: get(&row, "total_m")?,
                    product: get(&row, "product")?,
                    channel: get(&row, "channel")?,
                }
                .into_role(&self.geometry)?;
                roles.entry(fid).or_default().push(role);
            }
        }
        for feature in &mut features {
            feature.profile = profiles.remove(&feature.id);
            feature.roles = roles.remove(&feature.id).unwrap_or_default();
            feature.relations = relations.remove(&feature.id).unwrap_or_default();
        }
        Ok(features)
    }
    fn feature(&self, row: &Row) -> io::Result<MapFeature> {
        let geometry: Vec<u8> = get(row, "geometry_wkb")?;
        let footprint: Option<Vec<u8>> = get(row, "footprint_wkb")?;
        let catalog: Catalog = serde_json::from_value(get(row, "catalog")?)?;
        Ok(MapFeature {
            id: id(get(row, "id")?),
            space_id: id(get(row, "space_id")?),
            entity_id: get::<Option<uuid::Uuid>>(row, "entity_id")?.map(id),
            place_id: get::<Option<uuid::Uuid>>(row, "place_id")?.map(id),
            layer_id: get(row, "layer_id")?,
            name: get(row, "name")?,
            kind: get(row, "kind")?,
            type_id: get(row, "type_id")?,
            catalog: MapFeatureCatalog {
                values: catalog.values,
                origin: get(row, "origin")?,
                map_only: get(row, "map_only")?,
            },
            geometry: self.geometry.decode(&geometry)?,
            footprint: footprint
                .map(|bytes| self.geometry.decode(&bytes))
                .transpose()?
                .map(as_region)
                .transpose()
                .map_err(io::Error::other)?,
            profile: None,
            roles: Vec::new(),
            attributes: serde_json::from_value(get(row, "attributes")?)?,
            relations: Vec::new(),
            causes: get(row, "causes")?,
        })
    }
}
impl Open {
    /// A feature belongs to a published vector type of its layer, in that layer's space.
    pub(super) fn check(&self, feature: &MapFeature) -> io::Result<()> {
        let layer = self
            .layer(&feature.layer_id)
            .ok_or_else(|| io::Error::other("Feature must belong to a map layer"))?;
        if layer.space_id != feature.space_id
            || !matches!(layer.source, LayerSource::Vector(_))
            || !layer
                .catalog
                .feature_types
                .iter()
                .any(|t| t.id == feature.type_id)
        {
            return Err(io::Error::other(
                "Feature must belong to a published vector type in its map space",
            ));
        }
        Ok(())
    }
}
