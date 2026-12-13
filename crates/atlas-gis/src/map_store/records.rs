use super::{codec, description::key, description::pack, space, MapStore};
use crate::{
    geographic_rows::{ProfileRow, RoleRow},
    rows::SampleRow,
    sql::Value,
};
use atlas_map::{
    regions::as_geometry, Bounds, LayerSource, MapDescriptor, MapFeature, MapSample,
    PublicationBatch,
};
use serde::Serialize;
use std::{collections::BTreeSet, io};

/// The registry's derived values. Their column labels are the map's registry column rows.
#[derive(Serialize)]
pub(super) struct Catalog<'a> {
    pub values: &'a std::collections::BTreeMap<String, serde_json::Value>,
}
impl MapStore {
    pub(super) fn append_records(
        &self,
        map: &MapDescriptor,
        batch: PublicationBatch,
    ) -> io::Result<()> {
        for column in batch.columns {
            let mut values = key(&map.reference);
            values.extend([
                column.key.into(),
                column.label.into(),
                column.numeric.into(),
            ]);
            values.extend(key(&map.reference));
            self.db.execute(
                "INSERT INTO map_registry_columns VALUES(?,?,?,?,?,
                 (SELECT count(*) FROM map_registry_columns WHERE map_id=? AND revision=?))
                 ON CONFLICT(map_id,revision,key) DO UPDATE SET numeric=max(numeric,excluded.numeric)",
                &values,
            )?;
        }
        for feature in batch.features {
            self.write_feature(map, feature)?;
        }
        for sample in batch.samples {
            self.write_sample(map, sample)?;
        }
        for entity in batch.entities {
            let mut values = key(&map.reference);
            values.extend([entity.id.into(), Value::Blob(codec::encode(&entity)?)]);
            self.db
                .execute("INSERT INTO map_entities VALUES(?,?,?,?)", &values)?;
        }
        for entry in batch.history {
            let mut values = key(&map.reference);
            values.push(entry.id.into());
            let mut record = values.clone();
            record.push(Value::Blob(codec::encode(&entry)?));
            record.extend(key(&map.reference));
            self.db.execute(
                "INSERT INTO map_history VALUES(?,?,?,?,
                 (SELECT count(*) FROM map_history WHERE map_id=? AND revision=?))",
                &record,
            )?;
            for id in entry.feature_ids.into_iter().collect::<BTreeSet<_>>() {
                let mut binding = values.clone();
                binding.push(id.into());
                self.db
                    .execute("INSERT INTO map_history_features VALUES(?,?,?,?)", &binding)?;
            }
        }
        for asset in batch.assets {
            self.write_asset(&map.reference, asset)?;
        }
        Ok(())
    }
    pub(super) fn write_feature(&self, map: &MapDescriptor, feature: MapFeature) -> io::Result<()> {
        feature.validate_people().map_err(io::Error::other)?;
        let layer = map
            .layers
            .iter()
            .find(|layer| layer.id == feature.layer_id)
            .ok_or_else(|| io::Error::other("Feature must belong to a map layer"))?;
        if !matches!(layer.source, LayerSource::Vector(_))
            || layer.space_id != feature.space_id
            || !layer
                .catalog
                .feature_types
                .iter()
                .any(|kind| kind.id == feature.type_id)
        {
            return Err(io::Error::other(
                "Feature must belong to a published vector type in its map space",
            ));
        }
        let precision = space(map, feature.space_id)?.precision;
        let encoded = self.geometry.encode(&feature.geometry, precision)?;
        let footprint = feature
            .footprint
            .as_ref()
            .map(|shape| self.geometry.encode(&as_geometry(shape), precision))
            .transpose()?;
        let mut values = key(&map.reference);
        values.extend([
            feature.id.into(),
            feature.space_id.into(),
            feature.layer_id.clone().into(),
            feature.type_id.clone().into(),
            feature.kind.clone().into(),
            feature.name.clone().into(),
            feature.entity_id.into(),
            feature.place_id.into(),
            feature.catalog.origin.clone().into(),
            feature.catalog.map_only.into(),
            encoded.bytes.into(),
            footprint.as_ref().map(|f| f.bytes.clone()).into(),
            serde_json::to_string(&feature.attributes)?.into(),
            serde_json::to_string(&Catalog {
                values: &feature.catalog.values,
            })?
            .into(),
            pack(&feature.causes)?,
        ]);
        self.db.execute(
            "INSERT INTO map_features(map_id,revision,id,space_id,layer_id,type_id,kind,name,entity_id,place_id,origin,map_only,geometry,footprint,attributes,catalog,causes) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            &values,
        )?;
        let row = self.last_row()?;
        self.write_bounds("feature", row, encoded.bounds)?;
        if let Some(footprint) = footprint {
            self.write_bounds("footprint", row, footprint.bounds)?;
        }
        for (ordinal, relation) in feature.relations.iter().enumerate() {
            let mut values = key(&map.reference);
            values.extend([
                feature.id.into(),
                (ordinal as i64).into(),
                relation.kind.clone().into(),
                relation.target_id.into(),
                relation.target_map_id.into(),
                relation.target_name.clone().into(),
            ]);
            self.db
                .execute("INSERT INTO map_relations VALUES(?,?,?,?,?,?,?,?)", &values)?;
        }
        if let Some(profile) = &feature.profile {
            let row = ProfileRow::from_profile(profile)?;
            let mut values = key(&map.reference);
            values.extend([
                feature.id.into(),
                i64::from(row.commitment).into(),
                row.accounting.map(i64::from).into(),
                row.resolved_complete.into(),
                i64::from(row.res_existence).into(),
                i64::from(row.res_location).into(),
                i64::from(row.res_extent).into(),
                i64::from(row.res_structure).into(),
                i64::from(row.res_composition).into(),
                i64::from(row.res_relationships).into(),
                i64::from(row.authority_default).into(),
                row.authority_dimensions.map(|v| v.to_string()).into(),
            ]);
            self.db.execute(
                "INSERT INTO map_feature_profiles VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                &values,
            )?;
        }
        for (ordinal, role) in feature.roles.iter().enumerate() {
            let r = RoleRow::from_role(&self.geometry, precision, ordinal, role)?;
            let (bw, bs, be, bn) = r.capture_bounds.map_or((None, None, None, None), |b| {
                (Some(b.0), Some(b.1), Some(b.2), Some(b.3))
            });
            let mut values = key(&map.reference);
            values.extend([
                feature.id.into(),
                i64::from(r.ordinal).into(),
                r.role_name.into(),
                i64::from(r.role_kind).into(),
                r.geometry_wkb.into(),
                r.uncertainty_m.into(),
                r.characteristic_m.into(),
                r.reach_m.into(),
                r.strength.into(),
                r.clustering.into(),
                r.course_id.into(),
                r.start_m.into(),
                r.end_m.into(),
                r.total_m.into(),
                r.product.into(),
                r.channel.into(),
                bw.into(),
                bs.into(),
                be.into(),
                bn.into(),
            ]);
            self.db.execute(
                "INSERT INTO map_feature_roles(map_id,revision,feature_id,ordinal,role_name,role_kind,geometry,uncertainty_m,characteristic_m,reach_m,strength,clustering,course_id,start_m,end_m,total_m,product,channel,bound_west,bound_south,bound_east,bound_north) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                &values,
            )?;
            if let Some(bounds) = r.capture_bounds {
                self.write_bounds("role", self.last_row()?, bounds)?;
            }
        }
        Ok(())
    }
    fn write_sample(&self, map: &MapDescriptor, sample: MapSample) -> io::Result<()> {
        let (row, footprint) = SampleRow::of(sample)?;
        let precision = space(map, row.space_id)?.precision;
        let encoded = self.geometry.encode(&as_geometry(&footprint), precision)?;
        let Bounds(w, s, e, n) = row.window;
        let mut values = key(&map.reference);
        values.extend([
            row.id.into(),
            row.space_id.into(),
            Value::Blob(encoded.bytes),
            w.into(),
            s.into(),
            e.into(),
            n.into(),
            row.closed_east.into(),
            row.closed_north.into(),
            row.cell_span.into(),
            row.center[0].into(),
            row.center[1].into(),
            row.center_z.into(),
            row.measure.into(),
            row.active.into(),
            row.sections.map(|s| s.to_string()).into(),
        ]);
        self.db.execute(
            "INSERT INTO map_samples(map_id,revision,id,space_id,geometry,window_west,window_south,
             window_east,window_north,closed_east,closed_north,cell_span,center_x,center_y,center_z,
             measure,active,sections) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            &values,
        )?;
        self.write_bounds("sample", self.last_row()?, encoded.bounds)
    }
    fn last_row(&self) -> io::Result<i64> {
        self.db
            .value("SELECT last_insert_rowid()", &[])?
            .ok_or_else(|| io::Error::other("Missing inserted map record"))?
            .integer()
    }
    fn write_bounds(&self, kind: &str, id: i64, Bounds(w, s, e, n): Bounds) -> io::Result<()> {
        self.db.execute(
            &format!("INSERT INTO map_{kind}_bounds VALUES(?,?,?,?,?)"),
            &[id.into(), w.into(), e.into(), s.into(), n.into()],
        )?;
        Ok(())
    }
}
