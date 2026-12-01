use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceKind {
    MineralVein,
    Placer,
    Evaporite,
    Geothermal,
    Peat,
    Timber,
    Game,
    Fish,
    Spring,
    Flood,
    Landslide,
    Avalanche,
    Volcanic,
    Storm,
    MagicalHazard,
    MagicalDeposit,
}
impl ResourceKind {
    pub fn hazard(self) -> bool {
        matches!(
            self,
            Self::Flood
                | Self::Landslide
                | Self::Avalanche
                | Self::Volcanic
                | Self::Storm
                | Self::MagicalHazard
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSite {
    pub id: Id,
    pub source: Id,
    pub kind: ResourceKind,
    pub geometry: Geometry,
    pub grade: f64,
    pub access: f64,
    pub burial_m: f64,
    pub severity: f64,
    pub pinned: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ResourceControls {
    pub abundance: f64,
    pub diversity: f64,
    pub clustering: f64,
    pub exposure: f64,
    pub game: f64,
    pub fish: f64,
    pub hazards: f64,
    pub zones: Vec<Zone<ResourceKind>>,
}
impl Default for ResourceControls {
    fn default() -> Self {
        Self {
            abundance: 0.48,
            diversity: 0.62,
            clustering: 0.64,
            exposure: 0.48,
            game: 0.5,
            fish: 0.6,
            hazards: 0.52,
            zones: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resources {
    pub sites: Vec<ResourceSite>,
}
pub struct HazardQuery<'a> {
    sites: &'a [ResourceSite],
    index: Box<dyn SpatialIndex + 'a>,
}
impl HazardQuery<'_> {
    pub fn at(&self, [x, y]: Point) -> Result<f64, String> {
        Ok(self
            .index
            .distances(Bounds(x, y, x, y), Position::xy(x, y))?
            .into_iter()
            .filter(|(i, d)| *d == 0. && self.sites[*i].kind.hazard())
            .map(|(i, _)| self.sites[i].severity)
            .fold(0., f64::max))
    }
}
impl Resources {
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<HazardQuery<'a>, String> {
        Ok(HazardQuery {
            sites: &self.sites,
            index: k.index(
                &self
                    .sites
                    .iter()
                    .map(|s| s.geometry.clone())
                    .collect::<Vec<_>>(),
            )?,
        })
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.sites.iter().map(|s|ProcessFeature{id:s.id,layer:if s.kind.hazard(){"hazards"}else{"resources"},kind:class_name(s.kind),geometry:s.geometry.clone(),attributes:json!({"source":s.source,"grade":s.grade,"accessibility":s.access,"burialMetres":s.burial_m,"severity":s.severity,"pinned":s.pinned})}).collect()
    }
    // The four process products remain independent inputs to resource formation.
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        d: &Domain<'_>,
        soils: &Soils,
        biomes: &Biomes,
        cover: &Cover,
        seed: u64,
        c: &ResourceControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        finite_controls(&[
            c.abundance,
            c.diversity,
            c.clustering,
            c.exposure,
            c.game,
            c.fish,
            c.hazards,
        ])?;
        let mut sites = vec![];
        let mut known = BTreeSet::new();
        if let Some(prior) = parent {
            for site in &prior.sites {
                if let Some(geometry) = d.capture(&site.geometry)?.and_then(polygon) {
                    sites.push(ResourceSite {
                        geometry,
                        ..site.clone()
                    });
                    known.insert((site.source, site.kind));
                }
            }
        }
        let mut make = Formation {
            d,
            seed,
            c,
            sites: &mut sites,
            known,
        };
        make.bedrock()?;
        make.supports()?;
        make.habitats(soils, biomes, cover)?;
        pin_sites(d, &c.zones, &mut sites)?;
        Ok(Self { sites })
    }
}
struct Formation<'a, 'b> {
    d: &'a Domain<'b>,
    seed: u64,
    c: &'a ResourceControls,
    sites: &'a mut Vec<ResourceSite>,
    known: BTreeSet<(Id, ResourceKind)>,
}
impl Formation<'_, '_> {
    fn bedrock(&mut self) -> Result<(), String> {
        let d = self.d;
        let c = self.c;
        for province in &d.terrain.structure.provinces {
            for edge in &province.corridors.edges {
                if province.material.marine() {
                    continue;
                }
                let g = Geometry::LineString {
                    coordinates: vec![
                        Position::XY(province.corridors.nodes[&edge.from]),
                        Position::XY(province.corridors.nodes[&edge.to]),
                    ],
                };
                self.offer(
                    ResourceKind::MineralVein,
                    edge.id,
                    &g,
                    (province.length * 0.012).max(2.),
                    0.70 + c.diversity * 0.28,
                )?;
            }
            if province.material == Material::ShelfSediment {
                self.offer(
                    ResourceKind::Fish,
                    province.id,
                    &province.geometry,
                    0.,
                    c.fish,
                )?;
            }
        }
        for f in &d.terrain.forms.forms {
            use crate::landforms::Shape;
            let (kind, odds) = match f.kind {
                Shape::Volcano | Shape::Caldera | Shape::ShieldVolcano | Shape::CinderCone => {
                    (ResourceKind::Geothermal, 0.75)
                }
                kind if kind.crested() => (ResourceKind::Landslide, 0.48),
                Shape::Crater => (ResourceKind::MineralVein, 0.59),
                _ => continue,
            };
            self.offer(kind, f.id, &f.geometry(), f.width * 0.23, odds)?;
            if f.kind == Shape::Volcano {
                self.offer(
                    ResourceKind::Volcanic,
                    f.id,
                    &f.geometry(),
                    f.width * 0.55,
                    0.76,
                )?;
            }
        }
        Ok(())
    }
    fn supports(&mut self) -> Result<(), String> {
        let d = self.d;
        let c = self.c;
        for s in d.supports {
            let width = s.width_m.max(1.);
            let offers: &[(ResourceKind, f64)] = match s.kind {
                SupportKind::River => &[
                    (ResourceKind::Fish, c.fish),
                    (ResourceKind::Placer, 0.15 + 0.34 * c.diversity),
                ],
                SupportKind::Lake => &[(ResourceKind::Fish, c.fish)],
                SupportKind::Floodplain | SupportKind::Alluvium => {
                    &[(ResourceKind::Flood, 0.85), (ResourceKind::Placer, 0.41)]
                }
                SupportKind::Salt => &[(ResourceKind::Evaporite, 0.87)],
                SupportKind::Ice => &[(ResourceKind::Avalanche, 0.46)],
                SupportKind::Pressure => {
                    &[(ResourceKind::Fish, c.fish), (ResourceKind::Storm, 0.82)]
                }
                SupportKind::Fire => &[
                    (ResourceKind::Geothermal, 0.66),
                    (ResourceKind::MagicalDeposit, 0.63),
                ],
                SupportKind::Veil | SupportKind::Confluence => {
                    &[(ResourceKind::MagicalHazard, 0.79)]
                }
                SupportKind::Spring => &[(ResourceKind::Spring, 0.98)],
                SupportKind::Aurora => &[(ResourceKind::MagicalDeposit, 0.36)],
                _ => &[],
            };
            for &(kind, odds) in offers {
                self.offer(
                    kind,
                    s.id,
                    &s.geometry,
                    width * 0.5,
                    odds * s.strength.clamp(0., 1.),
                )?;
            }
        }
        Ok(())
    }
    fn habitats(&mut self, soils: &Soils, biomes: &Biomes, cover: &Cover) -> Result<(), String> {
        let c = self.c;
        for s in &soils.patches {
            if s.value.kind == SoilKind::Peat {
                self.offer(ResourceKind::Peat, s.id, &s.geometry, 0., 0.82)?;
            }
        }
        for stand in &cover.stands {
            if stand.value.woodland > 0.2 {
                self.offer(
                    ResourceKind::Timber,
                    stand.id,
                    &stand.geometry,
                    0.,
                    stand.value.woodland,
                )?;
            }
        }
        for b in &biomes.regions {
            if b.value.primary.wooded()
                || matches!(
                    b.value.primary,
                    Habitat::Grassland | Habitat::Marsh | Habitat::CoastalHeath
                )
            {
                self.offer(
                    ResourceKind::Game,
                    b.id,
                    &b.geometry,
                    0.,
                    c.game * (1.4 - b.value.primary_share * 0.5),
                )?;
            }
        }
        Ok(())
    }
    fn requested_support(&self, kind: ResourceKind, geometry: &Geometry) -> Result<bool, String> {
        for z in self.c.zones.iter().filter(|z| z.kind == kind) {
            if self
                .d
                .k
                .relation(geometry, &z.geometry, Predicate::Intersects)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn offer(
        &mut self,
        kind: ResourceKind,
        source: Id,
        support: &Geometry,
        radius: f64,
        chance: f64,
    ) -> Result<(), String> {
        if !self.known.insert((source, kind)) {
            return Ok(());
        }
        let draw = Chance::for_seed(self.seed, "resource formation")
            .about(&source.to_bytes())
            .about(class_name(kind).as_bytes());
        let occurrence = if kind.hazard() {
            self.c.hazards
        } else {
            self.c.abundance
        };
        let occurs = draw.unit([0., 0.]) <= occurrence * chance * 1.4;
        if !occurs && !self.c.zones.iter().any(|z| z.kind == kind) {
            return Ok(());
        }
        let Some(local) = self.d.capture(support)? else {
            return Ok(());
        };
        let Some(shape) = (match local {
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => Some(local),
            _ => self.d.k.buffer(&local, radius.max(0.6))?,
        })
        .and_then(polygon) else {
            return Ok(());
        };
        let Some(mut geometry) = self
            .d
            .k
            .overlay(&shape, &self.d.outline, Overlay::Intersection)?
            .and_then(polygon)
        else {
            return Ok(());
        };
        // Anchor an explicitly placed site to the compatible substrate even when the
        // regional occurrence draw would leave this formation unworked.
        let requested = self.requested_support(kind, &geometry)?;
        if !occurs && !requested {
            return Ok(());
        }
        if !requested
            && !kind.hazard()
            && !matches!(kind, ResourceKind::Fish | ResourceKind::Spring)
        {
            let p = xy(self.d.k.interior_position(&geometry)?);
            let b = self.d.k.bounds(&geometry)?;
            let long = (b.2 - b.0).max(b.3 - b.1);
            let radius = long * (0.12 + 0.36 * (1. - self.c.clustering));
            if radius < 0.05 {
                return Ok(());
            }
            let patch = lobe(
                p,
                [radius, radius * 0.68],
                draw.between(p, [0., std::f64::consts::PI]),
                self.seed,
                0.43,
            );
            let Some(cluster) = self
                .d
                .k
                .overlay(&patch, &geometry, Overlay::Intersection)?
                .and_then(polygon)
            else {
                return Ok(());
            };
            geometry = cluster;
        }
        self.sites
            .push(resource_site(kind, source, geometry, &draw, self.c));
        Ok(())
    }
}
fn pin_sites(
    d: &Domain<'_>,
    zones: &[Zone<ResourceKind>],
    sites: &mut Vec<ResourceSite>,
) -> Result<(), String> {
    for pin in zones {
        let mut source = None;
        for site in sites.iter().filter(|s| s.kind == pin.kind) {
            if d.k
                .relation(&site.geometry, &pin.geometry, Predicate::Intersects)?
            {
                source = Some(site.clone());
                break;
            }
        }
        let site =
            source.ok_or("Resource instruction needs a compatible formation, habitat or hazard")?;
        let geometry =
            d.k.overlay(&pin.geometry, &site.geometry, Overlay::Intersection)?
                .and_then(polygon)
                .ok_or("Resource instruction needs an area within its source")?;
        sites.retain(|s| s.id != pin.id);
        sites.push(ResourceSite {
            id: pin.id,
            geometry,
            pinned: true,
            ..site
        });
    }
    Ok(())
}
fn resource_site(
    kind: ResourceKind,
    source: Id,
    geometry: Geometry,
    draw: &Chance,
    c: &ResourceControls,
) -> ResourceSite {
    let geology = matches!(
        kind,
        ResourceKind::MineralVein
            | ResourceKind::Placer
            | ResourceKind::Evaporite
            | ResourceKind::MagicalDeposit
    );
    let burial_m = if geology {
        (draw.unit([2., 0.]) - c.exposure).max(0.)
            * if kind == ResourceKind::MineralVein {
                125.
            } else {
                8.
            }
    } else {
        0.
    };
    ResourceSite {
        id: Id::v5(source, format!("natural {}", class_name(kind)).as_bytes()),
        source,
        kind,
        geometry,
        grade: if kind.hazard() {
            0.
        } else {
            draw.between([3., 0.], [0.18, 1.])
        },
        access: draw.between([4., 0.], [0.43, 1.]) / (1. + burial_m * 0.08),
        burial_m,
        severity: if kind.hazard() {
            (0.25 + 0.75 * c.hazards) * draw.between([5., 0.], [0.32, 1.])
        } else {
            0.
        },
        pinned: false,
    }
}
