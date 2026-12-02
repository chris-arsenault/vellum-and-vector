use super::*;
use crate::geography::Upstream;
use atlas_map::spatial::BoundsIndex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoverKind {
    Woodland,
    Shrub,
    Grass,
    Reeds,
    BareRock,
    BareSoil,
    Clearing,
    WetGround,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandSample {
    pub kind: CoverKind,
    pub abundance: f64,
    pub woodland: f64,
    pub maturity: f64,
    pub disturbance: f64,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObjectKind {
    Tree,
    Shrub,
    Deadwood,
    Boulder,
    ReedClump,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverObject {
    pub id: Id,
    pub stand: Id,
    pub kind: ObjectKind,
    pub point: Point,
    pub crown_m: f64,
    pub height_m: f64,
    pub pinned: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CoverControls {
    pub abundance: f64,
    pub stand_scale: f64,
    pub openness: f64,
    pub age: f64,
    pub disturbance: f64,
    pub zones: Vec<Zone<CoverKind>>,
    pub pins: Vec<CoverObject>,
}
impl Default for CoverControls {
    fn default() -> Self {
        Self {
            abundance: 0.67,
            stand_scale: 0.57,
            openness: 0.28,
            age: 0.6,
            disturbance: 0.27,
            zones: vec![],
            pins: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cover {
    pub stands: Vec<Patch<StandSample>>,
    pub objects: Vec<CoverObject>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CoverChange {
    pub cause: Id,
    pub footprint: Geometry,
    pub kind: CoverKind,
}
impl PatchQuery<'_, StandSample> {
    pub fn at(&self, p: Point) -> Result<Option<StandSample>, String> {
        Ok(self.patch(p)?.map(|s| {
            let factor = (1. + 0.38 * perturb(s.seed, p, s.scale_m)).max(0.);
            StandSample {
                abundance: (s.value.abundance * factor).min(1.),
                woodland: (s.value.woodland * factor).min(1.),
                ..s.value
            }
        }))
    }
}
impl Cover {
    pub fn query<'a>(
        &'a self,
        k: &'a dyn SpatialKernel,
    ) -> Result<PatchQuery<'a, StandSample>, String> {
        PatchQuery::new(k, &self.stands)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .stands
            .iter()
            .map(|p| feature(p, "surface-cover", &class_name(p.value.kind)))
            .collect();
        out.extend(self.objects.iter().map(|o| ProcessFeature{id:o.id,layer:"surface-cover",kind:class_name(o.kind),geometry:Geometry::Point{coordinates:Position::XY(o.point)},attributes:json!({"stand":o.stand,"crownMetres":o.crown_m,"heightMetres":o.height_m,"pinned":o.pinned})}));
        out
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &CoverControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let (soils, biomes) = (up.get::<Soils>()?, up.get::<Biomes>()?);
        finite_controls(&[c.abundance, c.openness, c.age, c.disturbance, c.stand_scale])?;
        let soil = soils.query(d.k)?;
        let mut stands = vec![];
        let parents = inherited(d, parent.map_or(&[][..], |v| v.stands.as_slice()))?;
        let saved = PatchQuery::new(d.k, &parents)?;
        let spacing = d.spacing(3. + 7. * (1. - c.stand_scale));
        let draw = Chance::for_seed(seed, "woodland stand structure");
        let mut groves = vec![];
        for b in &biomes.regions {
            let p = xy(d.k.interior_position(&b.geometry)?);
            let Some(ground) = soil.at(p)? else { continue };
            let mut value = stand(b.value, ground, c, draw.unit(p));
            if let Some(prior) = saved.at(p)? {
                value.maturity = (value.maturity + prior.maturity) * 0.5;
            }
            let id = Id::v5(b.id, b"habitat cover");
            stands.push(Patch {
                id,
                source: Some(b.id),
                value,
                geometry: b.geometry.clone(),
                scale_m: spacing,
                seed: seed ^ id_seed(id),
                pinned: false,
            });
            groves.extend(grove_patches(d, b, value, spacing, seed, c)?);
        }
        drop(saved);
        // An inherited stand remains selectable at a finer scale.
        stands.retain(|b| !parents.iter().any(|p| b.id == p.id));
        groves.retain(|b| !parents.iter().any(|p| b.id == p.id));
        stands.extend(parents);
        stands.extend(groves);
        let mut cover = Self {
            stands,
            objects: vec![],
        };
        for zone in &c.zones {
            let Some(g) = d.dry(&zone.geometry)? else {
                return Err("Cover instruction needs dry ground".into());
            };
            cover.stands.retain(|s| s.id != zone.id);
            let abundance = if zone.kind == CoverKind::Clearing {
                0.
            } else {
                c.abundance
            };
            cover.stands.push(Patch {
                id: zone.id,
                source: None,
                value: StandSample {
                    kind: zone.kind,
                    abundance,
                    woodland: if zone.kind == CoverKind::Woodland {
                        abundance
                    } else {
                        0.
                    },
                    maturity: c.age,
                    disturbance: 0.,
                },
                geometry: g,
                scale_m: spacing,
                seed,
                pinned: true,
            });
        }
        cover.open_corridors(d, seed)?;
        let pins = cover_pins(d, parent, c)?;
        cover.objects = cover.populate(d, seed, pins)?;
        Ok(cover)
    }
    fn open_corridors(&mut self, d: &Domain<'_>, seed: u64) -> Result<(), String> {
        for s in d.supports.iter().filter(|s| {
            matches!(
                s.kind,
                SupportKind::Exclusion | SupportKind::River | SupportKind::Lake
            )
        }) {
            let Some(shape) = d.support_shape(s, 0.)? else {
                continue;
            };
            if let Some(g) = d.dry(&shape)? {
                let id = Id::v5(s.id, b"open corridor");
                self.stands.retain(|patch| patch.id != id);
                self.stands.push(Patch {
                    id,
                    source: Some(s.id),
                    geometry: g,
                    value: StandSample {
                        kind: CoverKind::Clearing,
                        abundance: 0.,
                        woodland: 0.,
                        maturity: 0.,
                        disturbance: 0.,
                    },
                    scale_m: s.width_m.max(1.),
                    seed,
                    pinned: true,
                });
            }
        }
        Ok(())
    }
    fn populate(
        &self,
        d: &Domain<'_>,
        seed: u64,
        pins: Vec<CoverObject>,
    ) -> Result<Vec<CoverObject>, String> {
        if pins.is_empty() && !d.detail.metric() {
            return Ok(vec![]);
        }
        let exclusions = exclusion_index(d, self)?;
        let q = self.query(d.k)?;
        let mut objects = vec![];
        let mut occupied = BoundsIndex::default();
        retain_objects(&q, &*exclusions, pins, &mut objects, &mut occupied)?;
        if !d.detail.metric() {
            return Ok(objects);
        }
        let fidelity = d.terrain.sampling_metres.unwrap_or(1.);
        for stand in &self.stands {
            let (kind, base) = match stand.value.kind {
                CoverKind::Woodland => (ObjectKind::Tree, 5.2),
                CoverKind::Shrub => (ObjectKind::Shrub, 1.8),
                CoverKind::Reeds => (ObjectKind::ReedClump, 1.7),
                CoverKind::BareRock => (ObjectKind::Boulder, 2.4),
                _ => continue,
            };
            if base < fidelity * 0.65 || stand.value.abundance <= 0. {
                continue;
            }
            let bounds = d.k.bounds(&stand.geometry)?;
            let draw = Chance::for_seed(seed, "individual cover").about(&stand.id.to_bytes());
            // A clustered thinning intensity varies inside the same stand; the canopy clearance
            // then prevents overlapping crowns in both this and adjoining stands.
            let base_rate = stand.value.abundance / (base * base) * 1.7;
            let points = draw
                .poisson_points(0, bounds, base_rate, |p| {
                    base_rate * (0.56 + 0.44 * perturb(stand.seed, p, base * 5.)).clamp(0., 1.)
                })
                .map_err(str::to_owned)?;
            for (i, p) in points.into_iter().enumerate() {
                if q.patch(p)?.is_none_or(|s| s.id != stand.id) {
                    continue;
                }
                let crown = base * draw.between(p, [0.6, 1.38]);
                let b = halo(p, crown * 0.5);
                if enroaches(&*exclusions, p, crown)?
                    || occupied.query(b).iter().any(|&i| {
                        let prev = &objects[i];
                        (p[0] - prev.point[0]).hypot(p[1] - prev.point[1])
                            < (crown + prev.crown_m) * 0.5
                    })
                {
                    continue;
                }
                let kind = if matches!(kind, ObjectKind::Tree)
                    && draw.unit([p[1], p[0]]) < stand.value.disturbance * 0.14
                {
                    ObjectKind::Deadwood
                } else {
                    kind
                };
                let height = match kind {
                    ObjectKind::Tree => crown * (1.4 + 2.1 * stand.value.maturity),
                    ObjectKind::Deadwood => crown * 0.24,
                    ObjectKind::Boulder => crown * 0.62,
                    _ => crown * 0.9,
                };
                objects.push(CoverObject {
                    id: Id::v5(stand.id, &(i as u64).to_be_bytes()),
                    stand: stand.id,
                    kind,
                    point: p,
                    crown_m: crown,
                    height_m: height,
                    pinned: false,
                });
                occupied.push(b);
            }
        }
        Ok(objects)
    }
    /// A declared downstream change creates a new effective cover. It cannot erase a kept object.
    pub fn amended(&self, k: &dyn SpatialKernel, change: &CoverChange) -> Result<Self, String> {
        let mask = k.prepare_area(&change.footprint)?;
        let mut result = self.clone();
        for o in &self.objects {
            if o.pinned
                && mask.covers(&Geometry::Point {
                    coordinates: Position::XY(o.point),
                })?
            {
                return Err("Cover change conflicts with a pinned object".into());
            }
        }
        result.objects.clear();
        for o in &self.objects {
            if !mask.covers(&Geometry::Point {
                coordinates: Position::XY(o.point),
            })? {
                result.objects.push(o.clone())
            }
        }
        let mut changed = vec![];
        for s in &self.stands {
            if let Some(g) = mask.intersection(&s.geometry)?.and_then(polygon) {
                if s.pinned && s.value.kind != change.kind {
                    return Err("Cover change intersects protected cover".into());
                }
                changed.push(g);
            }
        }
        if let Some(g) = (!changed.is_empty())
            .then(|| k.union_all(&changed))
            .transpose()?
            .flatten()
            .and_then(polygon)
        {
            result.stands.push(Patch {
                id: Id::v5(change.cause, b"effective cover"),
                source: Some(change.cause),
                geometry: g,
                value: StandSample {
                    kind: change.kind,
                    abundance: if change.kind == CoverKind::Grass {
                        0.55
                    } else {
                        0.
                    },
                    woodland: 0.,
                    maturity: 0.,
                    disturbance: 1.,
                },
                seed: id_seed(change.cause),
                scale_m: 1.,
                pinned: false,
            })
        }
        Ok(result)
    }
}
fn halo([x, y]: Point, r: f64) -> Bounds {
    Bounds(x - r, y - r, x + r, y + r)
}
fn stand(h: HabitatMix, s: SoilSample, c: &CoverControls, n: f64) -> StandSample {
    let kind = if h.primary.wooded() {
        CoverKind::Woodland
    } else if h.primary.wet() {
        CoverKind::Reeds
    } else {
        match h.primary {
            Habitat::SaltPan | Habitat::GlassFlat | Habitat::Desert => CoverKind::BareSoil,
            Habitat::Alpine | Habitat::GlowLichenBarrens => CoverKind::BareRock,
            Habitat::Tundra | Habitat::CoastalHeath | Habitat::FogHeath | Habitat::BarrowHeath => {
                CoverKind::Shrub
            }
            _ => CoverKind::Grass,
        }
    };
    let carrying = match kind {
        CoverKind::Woodland | CoverKind::Reeds => 1.16,
        CoverKind::Grass => 0.87,
        CoverKind::Shrub => 0.51,
        CoverKind::BareRock => 0.24,
        _ => 0.12,
    };
    let abundance =
        (c.abundance * carrying * (0.57 + 0.5 * s.fertility + 0.30 * n) * (1. - 0.52 * c.openness))
            .clamp(0., 1.);
    StandSample {
        kind,
        abundance,
        woodland: if kind == CoverKind::Woodland {
            abundance
        } else {
            0.
        },
        maturity: (c.age * (0.62 + 0.58 * n)).min(1.),
        disturbance: c.disturbance * (1. - n),
    }
}
fn grove_patches(
    d: &Domain<'_>,
    b: &Patch<HabitatMix>,
    value: StandSample,
    spacing: f64,
    seed: u64,
    c: &CoverControls,
) -> Result<Vec<Patch<StandSample>>, String> {
    let draw = Chance::for_seed(seed, "woodland stand structure");
    let id = Id::v5(b.id, b"habitat cover");
    let mut groves = vec![];
    // Retain major habitat boundaries; grow overlapping lens-shaped stands within them.
    let bounds = d.k.bounds(&b.geometry)?;
    let area = d.k.area(&b.geometry)?;
    let proposed = (area / (spacing * spacing)).sqrt().ceil() as usize;
    for j in 0..proposed {
        let fork = draw.about(&id.to_bytes()).nth(j as i32);
        let center = at(bounds, fork.unit([0., 0.]), fork.unit([0., 1.]));
        if !inside(d, &b.geometry, center)? {
            continue;
        }
        let radius = spacing * fork.between([1., 0.], [0.23, 0.66]);
        let shape = lobe(
            center,
            [radius, radius * fork.between(center, [0.4, 0.88])],
            fork.between(center, [0., std::f64::consts::PI]),
            seed + j as u64,
            0.52,
        );
        let Some(geometry) =
            d.k.overlay(&shape, &b.geometry, Overlay::Intersection)?
                .and_then(polygon)
        else {
            continue;
        };
        let opened = fork.unit([2., 1.]) < c.openness * 0.75 + c.disturbance * 0.28;
        let kind = if opened {
            CoverKind::Clearing
        } else {
            value.kind
        };
        let mut patch = value;
        patch.kind = kind;
        patch.maturity = fork.between([2., 2.], [0.2, 1.]) * c.age;
        patch.abundance = if opened {
            value.abundance * 0.13
        } else {
            (value.abundance * 1.25).min(1.)
        };
        patch.woodland = if kind == CoverKind::Woodland {
            patch.abundance
        } else {
            0.
        };
        let id = Id::v5(
            Id::v5(d.lineage.area, &id.to_bytes()),
            &(j as u64).to_le_bytes(),
        );
        groves.push(Patch {
            id,
            source: Some(b.id),
            geometry,
            value: patch,
            scale_m: radius,
            seed: seed ^ id_seed(id),
            pinned: false,
        });
    }
    Ok(groves)
}
fn cover_pins(
    d: &Domain<'_>,
    parent: Option<&Cover>,
    c: &CoverControls,
) -> Result<Vec<CoverObject>, String> {
    let mut pins = vec![];
    if let Some(p) = parent {
        for o in &p.objects {
            if inside(d, &d.outline, o.point)? {
                pins.push(o.clone())
            }
        }
    }
    for pin in &c.pins {
        if !(pin.crown_m > 0.
            && pin.height_m >= 0.
            && pin.height_m.is_finite()
            && pin.crown_m.is_finite())
        {
            return Err("A pinned cover object needs valid physical dimensions".into());
        }
        pins.retain(|o| o.id != pin.id);
        pins.push(CoverObject {
            pinned: true,
            ..pin.clone()
        });
    }
    Ok(pins)
}
fn retain_objects(
    q: &PatchQuery<'_, StandSample>,
    exclusions: &dyn SpatialIndex,
    pins: Vec<CoverObject>,
    objects: &mut Vec<CoverObject>,
    occupied: &mut BoundsIndex,
) -> Result<(), String> {
    for object in pins {
        if enroaches(exclusions, object.point, object.crown_m)?
            || q.at(object.point)?
                .is_none_or(|v| v.kind == CoverKind::Clearing || v.kind == CoverKind::WetGround)
        {
            if object.pinned {
                return Err("A kept plant or stone conflicts with open water or a clearing".into());
            }
            continue;
        }
        occupied.push(halo(object.point, object.crown_m * 0.5));
        objects.push(object)
    }
    Ok(())
}
fn exclusion_index<'a>(
    d: &'a Domain<'_>,
    cover: &Cover,
) -> Result<Box<dyn SpatialIndex + 'a>, String> {
    let mut shapes: Vec<_> = cover
        .stands
        .iter()
        .filter(|s| s.pinned && s.value.kind == CoverKind::Clearing)
        .map(|s| s.geometry.clone())
        .collect();
    for s in d.supports.iter().filter(|s| s.kind == SupportKind::Lake) {
        if let Some(shape) = d.support_shape(s, 0.)? {
            shapes.push(shape)
        }
    }
    d.k.index(&shapes)
}
fn enroaches(exclusions: &dyn SpatialIndex, p: Point, diameter: f64) -> Result<bool, String> {
    let radius = diameter * 0.5;
    Ok(exclusions
        .distances(halo(p, radius), Position::XY(p))?
        .iter()
        .any(|(_, dist)| *dist < radius))
}
