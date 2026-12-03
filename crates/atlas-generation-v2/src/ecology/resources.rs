//! Natural resources and hazards: what nature offers a later people, and what it
//! threatens. Minerals come from a few mineralised systems, the fault corridors of a
//! province where its rock held what moving fluids left, each with the commodity its
//! rock yields and a few deposits along it; heavy minerals wash from them into placers
//! down the rivers that drain them. Stone, clay, sand and gravel, salt and peat lie
//! where the soils say the ground holds them. Timber stands in mature forest, forage in
//! open grass, game and fish where fauna lives, and fungal harvests where fungi that
//! feed or heal grow. Each hazard keeps its own cause: floods on the floodplain, slides
//! and avalanches from steep ground down the slope they run, volcanoes that still
//! stir, storms on exposed coasts, the tears of magic, and creatures and spores that
//! sting or poison. Grade, access and burial are kept apart from one another.
use super::*;
use crate::geography::Upstream;
use crate::structure::Material;
use std::collections::BTreeSet;

/// Most sites of one kind a map keeps, the best first.
const SITES_PER_KIND: usize = 80;
/// Fewest stations an area resource holds.
const SITE_STATIONS: usize = 2;
/// Slope at which ground begins to slide, and steps a slide runs down.
const SLIDING: f64 = 0.35;
const RUNOUT_STEPS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceKind {
    MineralVein,
    Placer,
    Quarry,
    Clay,
    Gravel,
    Evaporite,
    Geothermal,
    Peat,
    Timber,
    Forage,
    Game,
    Fish,
    FungalHarvest,
    Spring,
    Flood,
    Landslide,
    Avalanche,
    Volcanic,
    Storm,
    MagicalHazard,
    MagicalDeposit,
    Venom,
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
                | Self::Venom
        )
    }
}
/// What a mineral or material resource yields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Commodity {
    PreciousMetal,
    BaseMetal,
    Iron,
    Gems,
    Coal,
    Sulphur,
    BuildingStone,
    Clay,
    SandGravel,
    Salt,
    Peat,
    Heat,
    Arcane,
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
    #[serde(default)]
    pub commodity: Option<Commodity>,
    /// The species a living resource or hazard comes from.
    #[serde(default)]
    pub species: Option<Id>,
    /// A hazard that strikes now and then rather than standing always.
    #[serde(default)]
    pub episodic: bool,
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
        self.sites
            .iter()
            .map(|s| ProcessFeature {
                id: s.id,
                layer: if s.kind.hazard() {
                    "hazards"
                } else {
                    "resources"
                },
                kind: class_name(s.kind),
                geometry: s.geometry.clone(),
                attributes: json!({"source":s.source,"grade":s.grade,"accessibility":s.access,
                    "burialMetres":s.burial_m,"severity":s.severity,"pinned":s.pinned,
                    "commodity":s.commodity,"species":s.species,"episodic":s.episodic}),
            })
            .collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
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
        let soils = up.get::<Soils>()?;
        let land = soils.landscape()?;
        let s = Stations::over(d.k, land, d.lineage, d.outline.clone())?;
        let sites = super::habitats::sites(d, soils, &s)?;
        let mut out = Formation {
            d,
            s: &s,
            sites: &sites,
            seed,
            c,
            found: vec![],
            known: BTreeSet::new(),
        };
        if let Some(prior) = parent {
            for site in &prior.sites {
                if let Some(geometry) = s.d.clip(&site.geometry)? {
                    out.known.insert((site.source, site.kind));
                    out.found.push(ResourceSite {
                        geometry,
                        ..site.clone()
                    });
                }
            }
        }
        out.minerals()?;
        out.ground()?;
        out.supports()?;
        out.living(
            up.get::<Cover>()?,
            up.get::<Biota>()?,
            up.optional::<Wildlife>()?,
        )?;
        out.hazards()?;
        let mut found = out.found;
        pin_sites(d, &c.zones, &mut found)?;
        Ok(Self { sites: found })
    }
}
struct Formation<'a> {
    d: &'a Domain<'a>,
    s: &'a Stations<'a>,
    sites: &'a [Option<super::habitats::Site>],
    seed: u64,
    c: &'a ResourceControls,
    found: Vec<ResourceSite>,
    known: BTreeSet<(Id, ResourceKind)>,
}
/// A resource or hazard about to be kept: what it is, where, and its measures.
struct Offer {
    kind: ResourceKind,
    source: Id,
    geometry: Geometry,
    grade: f64,
    commodity: Option<Commodity>,
    species: Option<Id>,
}
impl Formation<'_> {
    fn draw(&self, source: Id, kind: ResourceKind) -> Chance {
        Chance::for_seed(self.seed, "resource formation")
            .about(&source.to_bytes())
            .about(class_name(kind).as_bytes())
    }
    /// Keep an offer, with access, burial and severity drawn for it.
    fn keep(&mut self, o: Offer) {
        if !self.known.insert((o.source, o.kind)) {
            return;
        }
        let draw = self.draw(o.source, o.kind);
        let buried = matches!(
            o.kind,
            ResourceKind::MineralVein | ResourceKind::Placer | ResourceKind::MagicalDeposit
        );
        let burial_m = if buried {
            (draw.unit([2., 0.]) - self.c.exposure).max(0.)
                * if o.kind == ResourceKind::MineralVein {
                    125.
                } else {
                    8.
                }
        } else {
            0.
        };
        let hazard = o.kind.hazard();
        self.found.push(ResourceSite {
            id: Id::v5(
                o.source,
                format!("natural {}", class_name(o.kind)).as_bytes(),
            ),
            source: o.source,
            kind: o.kind,
            geometry: o.geometry,
            grade: if hazard { 0. } else { o.grade.clamp(0., 1.) },
            access: draw.between([4., 0.], [0.43, 1.]) / (1. + burial_m * 0.08),
            burial_m,
            severity: if hazard {
                ((0.25 + 0.75 * self.c.hazards) * o.grade).clamp(0., 1.)
            } else {
                0.
            },
            pinned: false,
            commodity: o.commodity,
            species: o.species,
            episodic: matches!(
                o.kind,
                ResourceKind::Flood | ResourceKind::Storm | ResourceKind::Avalanche
            ),
        });
    }
    /// A few mineralised systems: fault corridors of the provinces whose rock held what
    /// fluids left, each with a few deposits along it.
    fn minerals(&mut self) -> Result<(), String> {
        for province in &self.d.terrain.structure.provinces {
            if !province.material.marine() && !province.corridors.edges.is_empty() {
                self.system(province)?;
            }
        }
        self.volcanoes()
    }
    /// A province's mineralised system, if it holds one: its commodity from its rock, and
    /// a few deposits along its fault corridors.
    fn system(&mut self, province: &crate::structure::Province) -> Result<(), String> {
        let c = self.c;
        let draw = self.draw(province.id, ResourceKind::MineralVein);
        // A system's richness has a long tail: most provinces barren, a few rich.
        let fertility = draw.long_tail([0., 1.], 2.) * (0.3 + c.abundance);
        if fertility < 1.2 - 0.5 * c.diversity {
            return Ok(());
        }
        let commodity = commodity(province.material, draw.unit([1., 1.]));
        let deposits = 1 + (draw.unit([2., 2.]) * 3. * c.clustering) as usize;
        let edges = &province.corridors.edges;
        for n in 0..deposits.min(edges.len()) {
            let edge =
                &edges[(draw.unit([3., n as f64]) * edges.len() as f64) as usize % edges.len()];
            let a = province.corridors.nodes[&edge.from];
            let b = province.corridors.nodes[&edge.to];
            let t = draw.between([4., n as f64], [0.2, 0.8]);
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let radius = (province.length * 0.01).max(self.s.land.spacing() * 0.6);
            let bearing = (b[1] - a[1]).atan2(b[0] - a[0]);
            let lens = crate::continents::lobe(p, [radius, radius * 0.5], bearing, self.seed, 0.4);
            let Some(geometry) = self.s.d.clip(&lens)? else {
                continue;
            };
            self.keep(Offer {
                kind: ResourceKind::MineralVein,
                source: Id::v5(edge.id, &(n as u64).to_le_bytes()),
                geometry,
                grade: (fertility / 3.).min(1.) * draw.between([5., n as f64], [0.4, 1.]),
                commodity: Some(commodity),
                species: None,
            });
            if matches!(commodity, Commodity::PreciousMetal | Commodity::Gems) {
                self.placers(p, province.id, commodity, fertility)?;
            }
        }
        Ok(())
    }
    /// Heat from volcanoes that still stir, and the ground their eruptions threaten.
    fn volcanoes(&mut self) -> Result<(), String> {
        use crate::landforms::Shape;
        for f in &self.d.terrain.forms.forms {
            let volcano = matches!(
                f.kind,
                Shape::Volcano | Shape::Caldera | Shape::ShieldVolcano | Shape::CinderCone
            );
            if !volcano || f.extinct() {
                continue;
            }
            let Some(geometry) = self.s.d.clip(&f.geometry())? else {
                continue;
            };
            self.keep(Offer {
                kind: ResourceKind::Geothermal,
                source: f.id,
                geometry: geometry.clone(),
                grade: 0.8,
                commodity: Some(Commodity::Heat),
                species: None,
            });
            // Shield volcanoes erupt gently; half threaten the ground around them.
            let explosive = f.kind != Shape::ShieldVolcano
                || self.draw(f.id, ResourceKind::Volcanic).unit([0., 0.]) < 0.5;
            if !explosive {
                continue;
            }
            let reach = self
                .d
                .k
                .buffer(&geometry, f.width * 0.4)?
                .unwrap_or(geometry);
            if let Some(geometry) = self.s.d.clip(&reach)? {
                self.keep(Offer {
                    kind: ResourceKind::Volcanic,
                    source: f.id,
                    geometry,
                    grade: 0.9,
                    commodity: None,
                    species: None,
                });
            }
        }
        Ok(())
    }
    /// Heavy minerals washed from a system down the rivers that drain it, settled where
    /// the water slows on the reaches below.
    fn placers(
        &mut self,
        p: Point,
        system: Id,
        commodity: Commodity,
        fertility: f64,
    ) -> Result<(), String> {
        let land = self.s.land;
        let Some(start) = land.station(p) else {
            return Ok(());
        };
        let rivers: Vec<&Support> = self.d.supports(&[SupportKind::River]).collect();
        // The river the system drains to: the nearest one its ground's water reaches.
        let near = rivers
            .iter()
            .enumerate()
            .filter_map(|(n, r)| {
                let b = self.d.k.bounds(&r.geometry).ok()?;
                let mid = [(b.0 + b.2) * 0.5, (b.1 + b.3) * 0.5];
                Some((n, (mid[0] - p[0]).hypot(mid[1] - p[1])))
            })
            .filter(|&(_, dist)| dist < f64::from(land.to_water[start]) + land.spacing() * 4.)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((first, _)) = near else {
            return Ok(());
        };
        let mut reach = Some(rivers[first]);
        for step in 0..3 {
            let Some(r) = reach else { break };
            if step > 0 {
                let Some(g) = self
                    .d
                    .k
                    .buffer(&r.geometry, (r.width_m * 1.5).max(land.spacing() * 0.4))?
                else {
                    break;
                };
                if let Some(geometry) = self.s.d.clip(&g)? {
                    self.keep(Offer {
                        kind: ResourceKind::Placer,
                        source: Id::v5(system, &r.id.to_bytes()),
                        geometry,
                        grade: (fertility / 4.).min(1.) / step as f64,
                        commodity: Some(commodity),
                        species: None,
                    });
                }
            }
            reach = r
                .downstream
                .and_then(|next| rivers.iter().copied().find(|x| x.id == next));
        }
        Ok(())
    }
    /// Stone, clay, sand and gravel, salt and peat where the soils hold them.
    fn ground(&mut self) -> Result<(), String> {
        let land = self.s.land;
        let n = land.len();
        let sites = self.sites;
        let label = |f: &dyn Fn(&super::habitats::Site) -> bool| -> Vec<u8> {
            (0..n)
                .map(|i| u8::from(sites[i].as_ref().is_some_and(f)))
                .collect()
        };
        let quarry = label(&|s| s.soil.kind == SoilKind::Rock && s.slope < 0.6);
        let clay = label(&|s| {
            s.soil.kind == SoilKind::Clay || s.soil.texture < 0.12 && s.soil.flooding < 0.3
        });
        let gravel = label(&|s| s.soil.texture > 0.85 && s.soil.kind != SoilKind::Rock);
        let salt = label(&|s| s.soil.salinity > 0.6);
        let peat = label(&|s| {
            matches!(s.soil.kind, SoilKind::Peat | SoilKind::Fen) && s.soil.organic > 0.7
        });
        for (labels, kind, commodity) in [
            (quarry, ResourceKind::Quarry, Commodity::BuildingStone),
            (clay, ResourceKind::Clay, Commodity::Clay),
            (gravel, ResourceKind::Gravel, Commodity::SandGravel),
            (salt, ResourceKind::Evaporite, Commodity::Salt),
            (peat, ResourceKind::Peat, Commodity::Peat),
        ] {
            self.areas(&labels, kind, Some(commodity), None)?;
        }
        Ok(())
    }
    /// Each connected group of labelled stations as a site of `kind`, the largest first.
    fn areas(
        &mut self,
        labels: &[u8],
        kind: ResourceKind,
        commodity: Option<Commodity>,
        species: Option<Id>,
    ) -> Result<(), String> {
        let mut groups = self.s.m.groups(labels);
        groups.retain(|(_, cells)| cells.len() >= SITE_STATIONS);
        groups.sort_by_key(|(_, cells)| std::cmp::Reverse(cells.len()));
        let largest = groups.first().map_or(1, |(_, c)| c.len()) as f64;
        for (_, cells) in groups.into_iter().take(SITES_PER_KIND) {
            let Some(geometry) =
                self.s
                    .outline(&cells, &|j| if labels[j] != 0 { 1. } else { -1. })?
            else {
                continue;
            };
            let first = *cells.iter().min().unwrap();
            let source = self
                .d
                .lineage
                .own(&format!("{} ground", class_name(kind)), &first.to_string());
            let grade = 0.35 + 0.65 * (cells.len() as f64 / largest).sqrt();
            self.keep(Offer {
                kind,
                source,
                geometry,
                grade,
                commodity,
                species,
            });
        }
        Ok(())
    }
    /// Resources and hazards of the crafts' landscapes and the springs.
    fn supports(&mut self) -> Result<(), String> {
        let d = self.d;
        for s in d.supports(&[
            SupportKind::Spring,
            SupportKind::Fire,
            SupportKind::Aurora,
            SupportKind::Salt,
            SupportKind::Veil,
            SupportKind::Confluence,
            SupportKind::Pressure,
        ]) {
            let shape = match &s.geometry {
                g @ (Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }) => Some(g.clone()),
                g => d.k.buffer(g, self.s.land.spacing() * 0.5)?,
            };
            let Some(geometry) = shape.map(|g| self.s.d.clip(&g)).transpose()?.flatten() else {
                continue;
            };
            for &(kind, commodity) in offered(s.kind) {
                self.keep(Offer {
                    kind,
                    source: s.id,
                    geometry: geometry.clone(),
                    grade: s.strength.min(1.),
                    commodity,
                    species: None,
                });
            }
        }
        Ok(())
    }
    /// What living things offer and threaten: timber, forage, fungal harvests, game,
    /// fish, and venom.
    fn living(
        &mut self,
        cover: &Cover,
        biota: &Biota,
        wildlife: Option<&Wildlife>,
    ) -> Result<(), String> {
        let land = self.s.land;
        let q = cover.query(self.d.k)?;
        let mut stands = vec![None; land.len()];
        for (i, v) in stands.iter_mut().enumerate() {
            if land.land(i) {
                *v = q.at(self.s.point(i))?;
            }
        }
        let species_of = |f: fn(&StandSample) -> Option<Id>, labels: &[u8]| {
            let mut counts = std::collections::BTreeMap::<Id, usize>::new();
            for (i, v) in stands.iter().enumerate() {
                if labels[i] != 0 {
                    if let Some(id) = v.as_ref().and_then(f) {
                        *counts.entry(id).or_default() += 1;
                    }
                }
            }
            counts
                .into_iter()
                .max_by_key(|&(id, n)| (n, std::cmp::Reverse(id)))
                .map(|(id, _)| id)
        };
        let timber: Vec<u8> = stands
            .iter()
            .map(|v| {
                u8::from(v.is_some_and(|v| {
                    v.kind == CoverKind::Woodland && v.maturity > 0.5 && v.woodland > 0.4
                }))
            })
            .collect();
        let tree = species_of(|v| v.canopy, &timber);
        self.areas(&timber, ResourceKind::Timber, None, tree)?;
        let forage: Vec<u8> = stands
            .iter()
            .map(|v| {
                u8::from(
                    v.is_some_and(|v| matches!(v.kind, CoverKind::Grass) && v.abundance > 0.55),
                )
            })
            .collect();
        self.areas(&forage, ResourceKind::Forage, None, None)?;
        let harvest = |v: &StandSample| {
            v.fungus
                .and_then(|id| biota.species_of(id))
                .is_some_and(|sp| sp.has(Trait::Edible) || sp.has(Trait::Medicinal))
                && (v.fungal > 0.2 || v.kind == CoverKind::Woodland)
        };
        let fungi: Vec<u8> = stands
            .iter()
            .map(|v| u8::from(v.as_ref().is_some_and(harvest)))
            .collect();
        let fungus = species_of(|v| v.fungus, &fungi);
        self.areas(&fungi, ResourceKind::FungalHarvest, None, fungus)?;
        let Some(w) = wildlife else { return Ok(()) };
        for r in &w.ranges {
            let Some(sp) = w.species.iter().find(|s| s.id == r.species) else {
                continue;
            };
            let kind = match (sp.role, r.kind) {
                (_, RangeKind::Waters) => Some(ResourceKind::Fish),
                (
                    Role::Grazer | Role::Browser,
                    RangeKind::HerdRange
                    | RangeKind::Territory
                    | RangeKind::SummerRange
                    | RangeKind::WinterRange,
                ) => Some(ResourceKind::Game),
                _ => None,
            };
            let weight = match kind {
                Some(ResourceKind::Fish) => self.c.fish,
                _ => self.c.game,
            };
            if let Some(kind) = kind {
                self.keep(Offer {
                    kind,
                    source: r.id,
                    geometry: r.geometry.clone(),
                    grade: r.abundance * (0.4 + weight),
                    commodity: None,
                    species: Some(sp.id),
                });
            }
            if sp.has(Trait::Venomous) && r.kind != RangeKind::MigrationRoute {
                self.keep(Offer {
                    kind: ResourceKind::Venom,
                    source: r.id,
                    geometry: r.geometry.clone(),
                    grade: r.abundance.max(0.3),
                    commodity: None,
                    species: Some(sp.id),
                });
            }
        }
        Ok(())
    }
    /// Floods on the floodplains, slides and avalanches from steep ground down the
    /// slopes they run.
    fn hazards(&mut self) -> Result<(), String> {
        let land = self.s.land;
        let n = land.len();
        let sites = self.sites;
        let flood: Vec<u8> = (0..n)
            .map(|i| u8::from(sites[i].as_ref().is_some_and(|s| s.soil.flooding > 0.4)))
            .collect();
        self.areas(&flood, ResourceKind::Flood, None, None)?;
        let mut slide = vec![0u8; n];
        let mut avalanche = vec![0u8; n];
        let downhill = |i: usize| {
            self.s
                .links(i)
                .iter()
                .filter(|&&(j, _)| land.land(j) && land.height[j] < land.height[i])
                .min_by(|a, b| land.height[a.0].total_cmp(&land.height[b.0]))
                .map(|&(j, _)| j)
        };
        for (i, site) in sites.iter().enumerate() {
            let Some(site) = site.as_ref() else {
                continue;
            };
            let steep = site.slope > SLIDING;
            let snow = site.air.winter_c() < -3. && site.slope > SLIDING * 0.8;
            if !steep && !snow {
                continue;
            }
            let mut j = i;
            for _ in 0..RUNOUT_STEPS {
                if steep && site.soil.depth_m > 0.3 {
                    slide[j] = 1;
                }
                if snow {
                    avalanche[j] = 1;
                }
                match downhill(j) {
                    Some(next) => j = next,
                    None => break,
                }
            }
        }
        self.areas(&slide, ResourceKind::Landslide, None, None)?;
        self.areas(&avalanche, ResourceKind::Avalanche, None, None)?;
        Ok(())
    }
}
/// What a spring or a craft's landscape offers and threatens.
fn offered(kind: SupportKind) -> &'static [(ResourceKind, Option<Commodity>)] {
    match kind {
        SupportKind::Spring => &[(ResourceKind::Spring, None)],
        SupportKind::Fire => &[
            (ResourceKind::Geothermal, Some(Commodity::Heat)),
            (ResourceKind::MagicalDeposit, Some(Commodity::Arcane)),
        ],
        SupportKind::Aurora => &[(ResourceKind::MagicalDeposit, Some(Commodity::Arcane))],
        SupportKind::Salt => &[(ResourceKind::Evaporite, Some(Commodity::Salt))],
        SupportKind::Veil | SupportKind::Confluence => &[(ResourceKind::MagicalHazard, None)],
        SupportKind::Pressure => &[(ResourceKind::Storm, None)],
        _ => &[],
    }
}
/// What a mineralised system in this rock yields, by a draw `u`: shields precious metal,
/// iron or base metal, volcanic rock base metal or sulphur, metamorphic rock gems or base
/// metal, sedimentary rock coal or iron.
fn commodity(material: Material, u: f64) -> Commodity {
    match (material, u) {
        (Material::Shield, u) if u < 0.4 => Commodity::PreciousMetal,
        (Material::Shield, u) if u < 0.7 => Commodity::Iron,
        (Material::Shield, _) => Commodity::BaseMetal,
        (Material::Volcanic, u) if u < 0.5 => Commodity::BaseMetal,
        (Material::Volcanic, _) => Commodity::Sulphur,
        (Material::Metamorphic, u) if u < 0.4 => Commodity::Gems,
        (Material::Metamorphic, _) => Commodity::BaseMetal,
        (_, u) if u < 0.5 => Commodity::Coal,
        _ => Commodity::Iron,
    }
}
fn pin_sites(
    d: &Domain<'_>,
    zones: &[Zone<ResourceKind>],
    sites: &mut Vec<ResourceSite>,
) -> Result<(), String> {
    use atlas_map::spatial::{Overlay, Predicate};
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
                .and_then(atlas_map::regions::polygon)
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
