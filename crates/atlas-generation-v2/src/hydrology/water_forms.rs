use super::*;

impl WaterNetwork {
    pub(super) fn pin_courses(&mut self, d: &Domain<'_>, c: &WaterControls) -> Result<(), String> {
        let mut pending: Vec<_> = c.courses.iter().collect();
        let mut ids = std::collections::BTreeSet::new();
        if pending.iter().any(|p| p.id == Id::NIL || !ids.insert(p.id)) {
            return Err("River pins need distinct identities".into());
        }
        while !pending.is_empty() {
            let next = pending
                .iter()
                .position(|pin| !pending.iter().any(|p| Some(p.id) == pin.joins))
                .ok_or("The requested river connections form a cycle")?;
            let pin = pending.remove(next);
            self.adopt_course(d, pin)?;
        }
        Ok(())
    }
    pub(super) fn adopt_course(&mut self, d: &Domain<'_>, pin: &RiverPin) -> Result<(), String> {
        if pin.course.len() < 2
            || !pin.course.iter().flatten().all(|x| x.is_finite())
            || pin.course.windows(2).any(|s| s[0] == s[1])
            || !pin.tolerance_m.is_finite()
            || pin.tolerance_m < 0.
        {
            return Err(
                "A river course needs distinct finite stations and a nonnegative tolerance".into(),
            );
        }
        let mut path = pin.course.clone();
        let first = (d.sample)(path[0])?;
        if first.coast < 0. {
            return Err(format!("River {} begins in marine water", pin.id));
        }
        let mut previous = first.height;
        for i in 1..path.len() {
            let p = path[i];
            if !pin.exact && i + 1 < path.len() {
                let mut best = p;
                let mut low = (d.sample)(p)?.height;
                let a = path[i - 1];
                let b = path[i + 1];
                let length = (b[0] - a[0]).hypot(b[1] - a[1]).max(0.01);
                for t in [-1., -0.5, 0.5, 1.] {
                    let q = [
                        p[0] - (b[1] - a[1]) * t * pin.tolerance_m / length,
                        p[1] + (b[0] - a[0]) * t * pin.tolerance_m / length,
                    ];
                    let z = (d.sample)(q)?;
                    if z.height < low
                        && z.coast >= 0.
                        && d.kernel
                            .relation(&d.outline, &point(q), Predicate::Covers)?
                    {
                        best = q;
                        low = z.height;
                    }
                }
                path[i] = best;
            }
            let s = (d.sample)(path[i])?;
            if i + 1 < path.len() && s.coast < 0. {
                return Err(format!("River {} crosses the sea", pin.id));
            }
            if s.height > previous + 0.5 {
                return Err(format!("River {} climbs above its upstream stage", pin.id));
            }
            previous = s.height;
        }
        let tolerance = if pin.exact { 0.001 } else { pin.tolerance_m };
        let last = *path.last().unwrap();
        let (downstream, outlet) = if let Some(target) = pin.joins {
            let r = self
                .reaches
                .iter()
                .find(|r| r.id == target)
                .ok_or("The requested confluence reach has not been realized")?;
            if target == pin.id || self.downstream(target).iter().any(|v| v.id == pin.id) {
                return Err("The requested river connection forms a cycle".into());
            }
            let q = xy(d.kernel.nearest_points(&r.geometry, &point(last))?[0]);
            if d.kernel.distance(&point(last), &point(q))? > tolerance {
                return Err("The requested confluence falls outside the permitted course".into());
            }
            *path.last_mut().unwrap() = q;
            (Some(target), r.outlet.clone())
        } else {
            let s = (d.sample)(last)?;
            let lake = self
                .lakes
                .iter()
                .find_map(|l| {
                    match d
                        .kernel
                        .relation(&l.geometry, &point(last), Predicate::Covers)
                    {
                        Ok(true) => Some(Ok(l)),
                        Ok(false) => None,
                        Err(e) => Some(Err(e)),
                    }
                })
                .transpose()?;
            let kind = if s.coast.abs() <= tolerance.max(0.05) {
                if s.inland_sea {
                    OutletKind::InlandSea
                } else {
                    OutletKind::Ocean
                }
            } else if let Some(l) = lake {
                l.outlet.kind
            } else if d.detail == Detail::World
                && crate::spatial::edge_distance(d.bounds, last) <= tolerance
                && !(d.wrap.is_some()
                    && last[1] > d.bounds.1 + tolerance
                    && last[1] < d.bounds.3 - tolerance)
            {
                OutletKind::External
            } else {
                return Err(format!("River {} has no connected outlet", pin.id));
            };
            (
                None,
                lake.map(|l| l.outlet.clone()).unwrap_or(Outlet {
                    id: Id::v5(pin.id, b"outlet"),
                    position: last,
                    kind,
                }),
            )
        };
        let geometry = trace(&path);
        if !d
            .kernel
            .relation(&d.outline, &geometry, Predicate::Covers)?
        {
            return Err("A pinned river leaves its map".into());
        }
        let length = d.kernel.length(&geometry)?;
        let area = (length * 0.4).powf(1.8);
        let q = (first.climate.rainfall_mm_year * area / 1000. / 31_557_600. * 0.4).max(0.01);
        self.reaches.retain(|r| r.id != pin.id);
        self.reaches.push(Reach {
            id: pin.id,
            pinned: pin.exact,
            geometry,
            downstream,
            outlet,
            contributing_area_m2: area,
            runoff_m3_s: q,
            perennial: q > 0.02,
            width_m: 3.2 * q.powf(0.46),
            depth_m: 0.32 * q.powf(0.31),
            stages_m: [first.height, previous],
            slope: ((first.height - previous) / length).max(0.),
            metric: d.detail == Detail::Metric,
        });
        Ok(())
    }
    pub(super) fn apply_cascade_ground(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        grounds: Vec<super::waterfalls::CascadeGround>,
    ) -> Result<(), String> {
        for ground in grounds {
            let gorge_id = Id::v5(ground.place_id, b"gorge");
            self.amendments.retain(|a| a.cause != ground.place_id);
            self.landforms.retain(|f| f.id != gorge_id);
            for piece in &ground.earthworks {
                if let Some(work) = c.shaping.amendment(
                    d,
                    ground.place_id,
                    Earthwork::ChannelBed,
                    &piece.axis,
                    piece.radius_m,
                    piece.displacement_m,
                )? {
                    self.amendments.push(work);
                }
            }
            if let Some(gorge) = ground.gorge {
                self.landforms.push(gorge);
            }
        }
        Ok(())
    }

    fn modulated_channel_surface(
        &self,
        d: &Domain<'_>,
        c: &WaterControls,
        r: &Reach,
    ) -> Result<Option<Geometry>, String> {
        let scale = d.scale_context();
        let reach_len_m = d.kernel.length(&r.geometry)?.max(1.);
        let seed = u64::from_le_bytes(d.lineage.world.to_bytes()[..8].try_into().unwrap_or([0; 8]));
        let (mut mods, excluded_along_m) =
            self.cascade_channel_modulations(d, c, r, reach_len_m)?;

        mods.extend(crate::resolution::scan_corridor_regimes(
            &crate::resolution::CorridorRegimeSpec {
                seed,
                course_id: r.id,
                course: &r.geometry,
                course_len_m: reach_len_m,
                base_width_m: r.width_m,
                detail_m: scale.detail_m,
                excluded_along_m: &excluded_along_m,
            },
            &|pt, _| sample_course_station(d, scale.detail_m, r.width_m, pt),
        )?);

        if mods.is_empty() {
            return r.banks(d);
        }
        let edge = crate::forming::Edge::of_map(
            seed ^ 0xca5c_c077,
            "modulated channel surface",
            scale.detail_m.min(0.5 * r.width_m.max(2.)),
        );
        match crate::resolution::shape_modulated_corridor(
            d.kernel,
            &r.geometry,
            &|pt, _| r.section(pt).map_or(r.width_m, |s| s.0),
            &mods,
            &edge,
        )? {
            Some(poly) => d.clip(&poly),
            None => r.banks(d),
        }
    }

    pub(crate) fn reach_forms(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        index: usize,
        dry_land: Option<&Geometry>,
    ) -> Result<(), String> {
        let r = &self.reaches[index];
        let reach_id = r.id;
        let Some(path) = crate::spatial::trace_paths(&r.geometry).into_iter().next() else {
            return Ok(());
        };
        let a = xy(path[0]);
        let upstream = (d.sample)(a)?;
        let mut forms = Vec::new();
        let mut works = Vec::new();
        let mut channel_surface: Option<Geometry> = None;
        let mut feature = |kind: &str, layer: &str, geometry: Geometry| {
            forms.push(HydroFeature::new(
                Id::v5(reach_id, kind.as_bytes()),
                layer,
                kind,
                geometry,
                reach_id,
            ));
        };
        if r.metric {
            if let Some(surface) = self.modulated_channel_surface(d, c, r)? {
                channel_surface = Some(surface.clone());
                feature("channel-surface", "rivers", surface);
            }
        }
        if let Some(plain) = floodplain_polygon(d, c, r, dry_land)? {
            feature("floodplain", "geology", plain);
        }
        let thermal_source = d
            .presences
            .strongest(d.kernel, crate::resolution::EffectMedium::Heat, a)?
            .filter(|&(_, heat)| heat >= 0.25);
        let perm_floor = if thermal_source.is_some() { 0.42 } else { 0.65 };
        let spring = (upstream.permeability > perm_floor
            && upstream.climate.rainfall_mm_year > 300.
            && !self.reaches.iter().any(|t| t.downstream == Some(reach_id)))
        .then(|| {
            let mut feat = HydroFeature::new(
                Id::v5(reach_id, b"spring"),
                "geology",
                "spring",
                point(a),
                reach_id,
            );
            if let Some((cause, heat)) = thermal_source {
                feat.attributes
                    .insert("thermal".into(), serde_json::json!(true));
                feat.attributes
                    .insert("thermalStrength".into(), serde_json::json!(heat));
                feat.subject = crate::resolution::SubjectMeta::default()
                    .with_place_id(feat.id)
                    .with_relation(crate::resolution::SemanticRelation::ManifestationOf { cause });
            }
            feat
        });
        // On a metric map, carve a multi-width physical valley or bedrock gorge corridor along
        // metric courses; line 399 replaces any inherited parent `(reach_id, ChannelBed)` works.
        if r.metric {
            for piece in metric_valley_pieces(d, c, r)? {
                if let Some(work) = c.shaping.amendment(
                    d,
                    reach_id,
                    Earthwork::ChannelBed,
                    &piece.axis,
                    piece.radius_m,
                    piece.displacement_m,
                )? {
                    works.push(work);
                }
            }
        }
        if let Some(spring) = spring {
            forms.push(spring);
        }
        if let Some(surface) = &channel_surface {
            for f in &mut self.landforms {
                if f.cause == reach_id
                    && f.kind == "waterfall"
                    && matches!(
                        f.geometry,
                        Geometry::LineString { .. } | Geometry::MultiLineString { .. }
                    )
                {
                    if let Some(clipped) = d
                        .kernel
                        .overlay(&f.geometry, surface, Overlay::Intersection)?
                        .filter(|g| {
                            matches!(
                                g,
                                Geometry::LineString { .. } | Geometry::MultiLineString { .. }
                            )
                        })
                    {
                        f.geometry = clipped;
                    }
                }
            }
        }
        self.landforms.retain(|f| {
            !(f.cause == reach_id && matches!(f.kind.as_str(), "channel-surface" | "floodplain"))
                && !forms.iter().any(|new| new.id == f.id)
        });
        self.amendments.retain(|a| {
            !works
                .iter()
                .any(|new| new.cause == a.cause && new.kind == a.kind)
        });
        self.landforms.extend(forms);
        self.amendments.extend(works);
        Ok(())
    }
}

pub(super) fn sample_course_station(
    d: &Domain<'_>,
    finest_m: f64,
    width_m: f64,
    pt: Point,
) -> Result<crate::resolution::CourseStationSample, String> {
    let site = (d.sample)(pt)?;
    let h = match &d.fine_height {
        Some(fh) => fh(pt, finest_m)?,
        None => site.height,
    };
    let competence = (0.7 * site.hardness + 0.3 * (1. - site.permeability)).clamp(0., 1.);
    Ok(crate::resolution::CourseStationSample {
        value: h,
        modifier: competence,
        width_m,
    })
}

pub(super) fn metric_valley_profile(
    d: &Domain<'_>,
    c: &WaterControls,
    r: &Reach,
) -> Result<crate::resolution::ValleyProfile, String> {
    let mut comp_sum = 0.;
    let mut samples = 0usize;
    for frac in [0.1, 0.3, 0.5, 0.7, 0.9] {
        if let Some((pt, _)) = crate::resolution::sample_line_fraction(&r.geometry, frac) {
            let s = (d.sample)(pt)?;
            comp_sum += (0.7 * s.hardness + 0.3 * (1. - s.permeability)).clamp(0., 1.);
            samples += 1;
        }
    }
    let competence = if samples > 0 {
        comp_sum / samples as f64
    } else {
        0.5
    };
    let incision_factor = 0.45 + 1.15 * c.incision;
    let channel_depth = r.depth_m * (0.95 + 1.05 * c.incision);
    let steep_share = (1. - (-r.slope.max(0.) * 35.).exp()).clamp(0., 1.);
    let valley_relief =
        r.depth_m * (0.75 + 1.15 * competence + 1.35 * steep_share) * incision_factor;
    let incision_depth_m = (channel_depth + valley_relief).max(r.depth_m * 1.15);

    let wall_steepness = (0.22 + 0.48 * competence + 0.25 * steep_share).clamp(0.18, 0.94);
    let floor_flat_share = (0.62 - 0.26 * competence - 0.14 * steep_share).clamp(0.20, 0.72);
    let half_w_mult = (5.4 - 2.1 * competence - 0.9 * steep_share).clamp(2.1, 5.6);
    let valley_half_width_m = (r.width_m * half_w_mult + 1.8 * incision_depth_m)
        .max(r.width_m * (1.1 + 1.4 * c.incision))
        .max(6.);

    Ok(crate::resolution::ValleyProfile {
        channel_width_m: r.width_m.max(1.5),
        valley_half_width_m,
        incision_depth_m,
        floor_flat_share,
        wall_steepness,
    })
}

fn metric_valley_pieces(
    d: &Domain<'_>,
    c: &WaterControls,
    r: &Reach,
) -> Result<Vec<crate::resolution::EarthworkPiece>, String> {
    let profile = metric_valley_profile(d, c, r)?;
    let mesh_m = (d.spacing / f64::from(d.adaptive.max(1))).clamp(4., 32.);
    let seed = u64::from_le_bytes(r.id.to_bytes()[..8].try_into().unwrap_or([0; 8]));
    let edge = crate::forming::Edge::of_map(seed ^ 0x7a11_e9c0, "metric river valley", mesh_m);
    let corridor = crate::resolution::carve_valley_corridor(r.geometry.clone(), profile);
    corridor.earthwork_pieces(d.kernel, &edge)
}
fn floodplain_polygon(
    d: &Domain<'_>,
    c: &WaterControls,
    r: &Reach,
    dry_land: Option<&Geometry>,
) -> Result<Option<Geometry>, String> {
    let min_flood_q = (d.spacing * d.spacing * 0.01 / 31_557_600.).max(0.05);
    if r.slope >= 0.015 || r.runoff_m3_s < min_flood_q || c.floodplains <= 0. {
        return Ok(None);
    }
    let flood_width = r.width_m * (1.3 + 4. * c.floodplains) / (1. + 80. * r.slope);
    let Some(plain) = d
        .kernel
        .buffer(&r.geometry, flood_width)?
        .map(|g| d.clip(&g))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    let Some(land) = dry_land else {
        return Ok(Some(plain));
    };
    Ok(d.kernel
        .overlay(&plain, land, Overlay::Intersection)?
        .and_then(atlas_map::regions::polygon))
}

impl WaterNetwork {
    pub(super) fn resolve_mouths_lakes_and_karst(
        &mut self,
        d: &Domain<'_>,
        ice: &IceGeography,
        c: &WaterControls,
        seed: u64,
        parent: Option<&Self>,
    ) -> Result<(), String> {
        let scale = d.scale_context();
        self.resolve_river_mouth_family(d, scale, c, seed, parent)?;
        self.resolve_karst_family(d, scale, c, seed, parent)?;
        self.resolve_lake_family(d, ice, c, seed, parent)
    }

    fn resolve_river_mouth_family(
        &mut self,
        d: &Domain<'_>,
        scale: crate::scale::ScaleContext,
        c: &WaterControls,
        seed: u64,
        parent: Option<&Self>,
    ) -> Result<(), String> {
        let mouths = super::mouths::resolve_river_mouths(super::mouths::RiverMouthContext {
            domain: d,
            scale,
            seed,
            deltas_control: c.deltas,
            reaches: &self.reaches,
            parent: parent.map(|p| &*p.mouths),
        })?;
        let mut mouth_records: Vec<HydroFeature> = self
            .landforms
            .iter()
            .filter(|f| matches!(f.kind.as_str(), "delta" | "estuary"))
            .cloned()
            .collect();
        for g in mouths.ground {
            self.apply_typed_earthworks(d, c, g.place_id, &g.earthworks)?;
            mouth_records.retain(|f| f.id != g.feature.id);
            mouth_records.push(g.feature);
        }
        let pub_mouths = super::mouths::published_mouth_features(d, &mouths.set, &mouth_records)?;
        self.landforms
            .retain(|f| !matches!(f.kind.as_str(), "delta" | "estuary"));
        self.landforms.extend(pub_mouths);
        *self.mouths = mouths.set;
        Ok(())
    }

    fn resolve_karst_family(
        &mut self,
        d: &Domain<'_>,
        scale: crate::scale::ScaleContext,
        c: &WaterControls,
        seed: u64,
        parent: Option<&Self>,
    ) -> Result<(), String> {
        let known_karst: Vec<HydroFeature> = self
            .landforms
            .iter()
            .filter(|f| f.kind == "karst")
            .cloned()
            .collect();
        let mut karst_zones: Vec<_> = known_karst
            .iter()
            .map(|f| super::karst::KarstZoneSpec {
                id: f.id,
                support: f.geometry.clone(),
                intensity: 1.0,
            })
            .collect();
        if karst_zones.is_empty() {
            let center = [
                0.5 * (d.bounds.0 + d.bounds.2),
                0.5 * (d.bounds.1 + d.bounds.3),
            ];
            if let Ok(s) = (d.sample)(center) {
                if s.coast > 0.
                    && (s.rock.item().solubility >= 0.45 || s.permeability > 0.75)
                    && s.climate.rainfall_mm_year >= 450.
                {
                    karst_zones.push(super::karst::KarstZoneSpec {
                        id: d.id("karst-frame", 0),
                        support: d.outline.clone(),
                        intensity: 0.9,
                    });
                }
            }
        }
        let karst = super::karst::resolve_karst(super::karst::KarstContext {
            domain: d,
            scale,
            seed,
            zones: karst_zones,
            known_tracts: known_karst,
            parent: parent.map(|p| &*p.karst),
        })?;
        let mut karst_records: Vec<HydroFeature> = self
            .landforms
            .iter()
            .filter(|f| matches!(f.kind.as_str(), "karst" | "sinkhole" | "caveMouth"))
            .cloned()
            .collect();
        let mut resurgent_springs = Vec::new();
        for g in karst.ground {
            self.apply_typed_earthworks(d, c, g.place_id, &g.earthworks)?;
            for feat in g.features {
                if feat.kind == "spring" {
                    resurgent_springs.push(feat);
                } else {
                    karst_records.retain(|f| f.id != feat.id);
                    karst_records.push(feat);
                }
            }
        }
        let pub_karst = super::karst::published_karst_features(d, &karst.set, &karst_records)?;
        self.landforms
            .retain(|f| !matches!(f.kind.as_str(), "karst" | "sinkhole" | "caveMouth"));
        self.landforms.extend(pub_karst);
        for sp in resurgent_springs {
            self.landforms.retain(|f| f.id != sp.id);
            self.landforms.push(sp);
        }
        *self.karst = karst.set;
        Ok(())
    }

    fn resolve_lake_family(
        &mut self,
        d: &Domain<'_>,
        ice: &IceGeography,
        c: &WaterControls,
        seed: u64,
        parent: Option<&Self>,
    ) -> Result<(), String> {
        let scale = d.scale_context();
        let mut lake_zones = Vec::new();
        if d.detail != Detail::World {
            for rec in &ice.records {
                if matches!(rec.kind.as_str(), "snowfield" | "relict-icefield") {
                    lake_zones.push(super::lakes::LakeZoneSpec {
                        id: rec.id,
                        support: rec.geometry.clone(),
                        glaciated: 1.0,
                        intensity: 1.0,
                    });
                } else if rec.kind == "ice-cap" {
                    let area_km2 = d.kernel.area(&rec.geometry).unwrap_or(0.) / 1e6;
                    lake_zones.push(super::lakes::LakeZoneSpec {
                        id: rec.id,
                        support: rec.geometry.clone(),
                        glaciated: 1.0,
                        intensity: 0.85 / (1. + area_km2 / 30_000.),
                    });
                }
            }
            for f in &self.landforms {
                if f.kind == "floodplain" {
                    lake_zones.push(super::lakes::LakeZoneSpec {
                        id: f.id,
                        support: f.geometry.clone(),
                        glaciated: 0.0,
                        intensity: 0.75,
                    });
                }
            }
            let center = [
                0.5 * (d.bounds.0 + d.bounds.2),
                0.5 * (d.bounds.1 + d.bounds.3),
            ];
            if d.presences
                .strongest(d.kernel, crate::resolution::EffectMedium::Heat, center)?
                .is_some_and(|(_, h)| h >= 0.15)
            {
                lake_zones.push(super::lakes::LakeZoneSpec {
                    id: d.id("thermal-spring-zone", 0),
                    support: d.outline.clone(),
                    glaciated: 0.0,
                    intensity: 0.85,
                });
            }
        }
        let known_pans: Vec<HydroFeature> = self
            .landforms
            .iter()
            .filter(|f| f.kind == "salt-pan")
            .cloned()
            .collect();
        let known_springs: Vec<HydroFeature> = self
            .landforms
            .iter()
            .filter(|f| f.kind == "spring")
            .cloned()
            .collect();
        let lakes = super::lakes::resolve_lakes(super::lakes::LakeContext {
            domain: d,
            scale,
            seed,
            lakes_control: c.lakes,
            zones: lake_zones,
            reaches: &self.reaches,
            known_lakes: &self.lakes,
            known_pans,
            known_springs,
            parent: parent.map(|p| &*p.lake_subjects),
        })?;
        for g in lakes.ground {
            self.apply_typed_earthworks(d, c, g.place_id, &g.earthworks)?;
            if let Some(lake) = g.lake {
                self.lakes.retain(|l| l.id != lake.id);
                self.lakes.push(lake);
            }
            if let Some(feat) = g.feature {
                self.landforms.retain(|f| f.id != feat.id);
                self.landforms.push(feat);
            }
        }
        for f in &mut self.landforms {
            if matches!(f.kind.as_str(), "salt-pan" | "spring") {
                if let Ok(Some(subj)) = lakes.set.get(f.id) {
                    f.subject = subj.to_meta();
                }
            }
        }
        *self.lake_subjects = lakes.set;
        Ok(())
    }

    fn apply_typed_earthworks(
        &mut self,
        d: &Domain<'_>,
        c: &WaterControls,
        place_id: Id,
        pieces: &[(Earthwork, crate::resolution::EarthworkPiece)],
    ) -> Result<(), String> {
        self.amendments.retain(|a| a.cause != place_id);
        for (kind, piece) in pieces {
            if let Some(work) = c.shaping.amendment(
                d,
                place_id,
                *kind,
                &piece.axis,
                piece.radius_m,
                piece.displacement_m,
            )? {
                self.amendments.push(work);
            }
        }
        Ok(())
    }
}
