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
use crate::structure::Crust;
use std::collections::BTreeSet;

mod formation;
mod hazards;
mod minerals;

/// Slope at which ground begins to slide.
const SLIDING: f64 = 0.35;
/// Metres of ground a spring wets about it.
const SPRING_M: f64 = 500.;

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
pub use crate::materials::Commodity;
use crate::materials::Setting;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSite {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_id")]
    pub source: Id,
    pub kind: ResourceKind,
    #[serde(with = "crate::store::compact_geometry")]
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
    /// Whether a map draws it: a body of its own — a vein, a placer, a volcano's ground,
    /// a craft's landscape — rather than a whole place it is recorded on.
    #[serde(default)]
    pub drawn: bool,
    /// The geological setting that made it, where one did.
    #[serde(default)]
    pub setting: Option<Setting>,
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
    #[serde(skip)]
    pub deposits: Box<crate::resolution::SubjectSet<super::DepositDomain>>,
}
pub struct HazardQuery<'a> {
    sites: &'a [ResourceSite],
    index: Box<dyn SpatialIndex + 'a>,
}
impl HazardQuery<'_> {
    pub fn at(&self, [x, y]: Point) -> Result<f64, String> {
        Ok(self
            .index
            .covering(Position::xy(x, y))?
            .into_iter()
            .filter(|&i| self.sites[i].kind.hazard())
            .map(|i| self.sites[i].severity)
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
        let mut out = super::deposits::deposit_features(&self.deposits);
        for s in &self.sites {
            if !s.pinned || s.kind.hazard() {
                continue;
            }
            if !matches!(
                s.kind,
                ResourceKind::MineralVein
                    | ResourceKind::Placer
                    | ResourceKind::Evaporite
                    | ResourceKind::Peat
                    | ResourceKind::Fish
            ) {
                continue;
            }
            if out.iter().any(|f| f.id == s.id) {
                continue;
            }
            out.push(ProcessFeature {
                id: s.id,
                layer: "resources",
                kind: class_name(s.kind),
                geometry: s.geometry.clone(),
                attributes: json!({
                    "source": s.source,
                    "grade": s.grade,
                    "accessibility": s.access,
                    "burialMetres": s.burial_m,
                    "pinned": s.pinned,
                    "commodity": s.commodity,
                    "species": s.species,
                    "setting": s.setting,
                }),
                subject: Default::default(),
            });
        }
        out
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
        let natural = up.get::<NaturalRegions>()?;
        let regions: Vec<Geometry> = natural.regions.iter().map(|r| r.geometry.clone()).collect();
        let mut out = Formations {
            d,
            natural,
            soils,
            seed,
            c,
            land: union(d.k, &regions)?,
            found: vec![],
            known: BTreeSet::new(),
        };
        if let Some(prior) = parent {
            for site in &prior.sites {
                if let Some(geometry) = out.clip(&site.geometry)? {
                    out.known.insert((site.source, site.kind));
                    out.found.push(ResourceSite {
                        geometry,
                        ..site.clone()
                    });
                }
            }
        }
        for setting in minerals::SETTINGS {
            out.run(&minerals::Systems(setting))?;
        }
        out.run(&minerals::Placers)?;
        out.run(&minerals::Lenses)?;
        // Drawn ground and hazards first, so a place's record of the same cause is the
        // drawn one.
        let ocean = up.optional::<crate::climate::Ocean>()?;
        out.run(&hazards::Banks(ocean))?;
        out.run(&hazards::VolcanicFields)?;
        out.run(&hazards::FloodCountry)?;
        out.run(&hazards::AvalancheCountry)?;
        out.run(&hazards::StormCoasts(ocean))?;
        out.run(&hazards::Blights)?;
        out.run(&hazards::SlideGround)?;
        for (kind, _, _) in GROUND {
            out.run(&hazards::Beds(kind))?;
        }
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
        let deposits = Box::new(super::deposits::resolve_deposits(
            super::deposits::DepositContext {
                d,
                scale: d.scale(),
                seed,
                controls: c,
                natural,
                soils,
                sites: &found,
                parent: parent.map(|p| p.deposits.as_ref()),
            },
        )?);
        Ok(Self {
            sites: found,
            deposits,
        })
    }
}
/// The map's resources as they form: what earlier processes made, the controls, and what
/// has formed so far.
struct Formations<'a> {
    d: &'a Domain<'a>,
    natural: &'a NaturalRegions,
    soils: &'a Soils,
    seed: u64,
    c: &'a ResourceControls,
    /// The map's land: its natural regions together.
    land: Option<Geometry>,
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
    /// Whether a map draws it: a body of its own, not a whole place it is recorded on.
    drawn: bool,
}
impl Formations<'_> {
    /// `g` cut to the map.
    fn clip(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let k = self.d.k;
        match g {
            Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => Ok(k
                .overlay(
                    g,
                    &self.d.outline,
                    atlas_map::spatial::Overlay::Intersection,
                )?
                .and_then(atlas_map::regions::polygon)),
            _ => k.clip_trace(g, &self.d.outline),
        }
    }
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
            drawn: o.drawn,
            setting: None,
        });
    }
    /// Stone, clay, sand and gravel, salt and peat where the soils hold them: each place
    /// whose catena holds levels of that ground, graded by the share of its ground they
    /// hold, recorded for later processes and not drawn.
    fn ground(&mut self) -> Result<(), String> {
        let places: Vec<Place> = self.natural.every_place().collect();
        for place in places {
            let (g, _, id) = self.natural.shape(place);
            let geometry = g.clone();
            for (kind, commodity, _) in GROUND {
                let share = self.ground_share(place, kind);
                if share <= 0. {
                    continue;
                }
                self.keep(Offer {
                    kind,
                    source: Id::v5(id, class_name(kind).as_bytes()),
                    geometry: geometry.clone(),
                    grade: share,
                    commodity: Some(commodity),
                    species: None,
                    drawn: false,
                });
            }
        }
        Ok(())
    }
    /// The catena levels of `place` whose soil holds everyday ground of `kind`.
    fn ground_levels(&self, place: Place, kind: ResourceKind) -> Vec<usize> {
        let Some(&(_, _, test)) = GROUND.iter().find(|g| g.0 == kind) else {
            return vec![];
        };
        let catena = self.soils.catena(self.natural, place);
        let c = self.natural.conditions(place);
        (0..5)
            .filter(|&l| catena.levels[l].is_some_and(|s| test(&s, c.catena[l].slope)))
            .collect()
    }
    /// The share of `place`'s ground whose soil holds everyday ground of `kind`.
    fn ground_share(&self, place: Place, kind: ResourceKind) -> f64 {
        let catena = self.soils.catena(self.natural, place);
        self.ground_levels(place, kind)
            .into_iter()
            .map(|l| catena.shares[l])
            .sum()
    }
    /// The place known by `id`.
    fn place_of(&self, id: Id) -> Option<Place> {
        self.natural
            .every_place()
            .find(|&p| self.natural.shape(p).2 == id)
    }
    /// Resources and hazards of the crafts' landscapes and the springs.
    fn supports(&mut self) -> Result<(), String> {
        let d = self.d;
        for s in d.supports(&[SupportKind::Spring, SupportKind::Salt]) {
            let shape = match &s.geometry {
                g @ (Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }) => Some(g.clone()),
                g => d.k.buffer(g, SPRING_M)?,
            };
            let Some(geometry) = shape.map(|g| self.clip(&g)).transpose()?.flatten() else {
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
                    drawn: true,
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
        let natural = self.natural;
        // Timber, forage and fungal harvests from each place's stand, recorded and not
        // drawn: the place, its stand's dominant kind.
        for (i, place) in natural.every_place().enumerate() {
            let Some(v) = cover.places.get(i).copied().flatten() else {
                continue;
            };
            let (g, _, id) = natural.shape(place);
            for (kind, species, grade) in harvests(&v, biota) {
                self.keep(Offer {
                    kind,
                    source: Id::v5(id, class_name(kind).as_bytes()),
                    geometry: g.clone(),
                    grade,
                    commodity: None,
                    species,
                    drawn: false,
                });
            }
        }
        // Game, fish and venom wherever a kind holds a natural region, drawn or not.
        let Some(w) = wildlife else {
            return Ok(());
        };
        for h in &w.held {
            let (Some(sp), Some(region)) = (
                biota.species_of(h.species),
                natural.regions.iter().find(|r| r.id == h.region),
            ) else {
                continue;
            };
            let kind = match h.kind {
                RangeKind::Waters => Some(ResourceKind::Fish),
                _ if sp.game() => Some(ResourceKind::Game),
                _ => None,
            };
            let weight = match kind {
                Some(ResourceKind::Fish) => self.c.fish,
                _ => self.c.game,
            };
            let source = Id::v5(h.region, &h.species.to_bytes());
            if let Some(kind) = kind {
                self.keep(Offer {
                    kind,
                    source,
                    geometry: region.geometry.clone(),
                    grade: h.standing * (0.4 + weight),
                    commodity: None,
                    species: Some(sp.id),
                    drawn: false,
                });
            }
            if sp.has(Trait::Venomous) {
                self.keep(Offer {
                    kind: ResourceKind::Venom,
                    source,
                    geometry: region.geometry.clone(),
                    grade: h.standing.max(0.3),
                    commodity: None,
                    species: Some(sp.id),
                    drawn: false,
                });
            }
        }
        Ok(())
    }
    /// Floods on the ground that floods, slides and avalanches on the steep ground they
    /// start from, each on the places that hold it, graded by the share of their ground
    /// in that state; recorded for later processes and not drawn.
    fn hazards(&mut self) -> Result<(), String> {
        let places: Vec<Place> = self.natural.every_place().collect();
        for place in places {
            let (g, _, id) = self.natural.shape(place);
            let geometry = g.clone();
            for (kind, grade) in self.threatened(place) {
                if grade > 0. {
                    self.keep(Offer {
                        kind,
                        source: Id::v5(id, class_name(kind).as_bytes()),
                        geometry: geometry.clone(),
                        grade,
                        commodity: None,
                        species: None,
                        drawn: false,
                    });
                }
            }
        }
        Ok(())
    }
    /// The share of a place's ground each hazard threatens: floods where its soil
    /// floods, slides where steep levels hold soil to slide, avalanches where steep
    /// levels hold hard winters.
    fn threatened(&self, place: Place) -> [(ResourceKind, f64); 3] {
        let catena = self.soils.catena(self.natural, place);
        let c = self.natural.conditions(place);
        let share = |test: &dyn Fn(usize, &Soil) -> bool| -> f64 {
            (0..5)
                .filter(|&l| catena.levels[l].is_some_and(|s| test(l, &s)))
                .map(|l| catena.shares[l])
                .sum()
        };
        let steep = |l: usize, at: f64| c.catena[l].slope > at;
        [
            // Under a river's floods, as hydrology laid them, or in hollows that flood.
            (
                ResourceKind::Flood,
                share(&|_, s| s.flooding > 0.4).max(c.floodplain),
            ),
            (
                ResourceKind::Landslide,
                share(&|l, s| steep(l, SLIDING) && s.depth_m > 0.3),
            ),
            (
                ResourceKind::Avalanche,
                share(&|l, _| c.catena[l].air.winter_c() < -3. && steep(l, SLIDING * 0.8)),
            ),
        ]
    }
}
/// What a stand offers to harvest, each with the species it comes from and its grade:
/// timber from mature woods, forage from lush grass, an edible or healing fungus where
/// fungi grow.
fn harvests(v: &StandSample, biota: &Biota) -> Vec<(ResourceKind, Option<Id>, f64)> {
    let fungus = v
        .fungus
        .and_then(|id| biota.species_of(id))
        .is_some_and(|sp| sp.has(Trait::Edible) || sp.has(Trait::Medicinal))
        && (v.fungal > 0.2 || v.kind == CoverKind::Woodland);
    let mut out = vec![];
    if v.kind == CoverKind::Woodland && v.maturity > 0.5 && v.woodland > 0.4 {
        out.push((ResourceKind::Timber, v.canopy, v.woodland * v.maturity));
    }
    if v.kind == CoverKind::Grass && v.abundance > 0.55 {
        out.push((ResourceKind::Forage, None, v.abundance));
    }
    if fungus {
        out.push((ResourceKind::FungalHarvest, v.fungus, v.fungal.max(0.35)));
    }
    out
}
/// What a spring or a craft's landscape offers and threatens.
/// What a spring or a salt craft's landscape offers on its own ground. The other crafts'
/// yields and threats are formations of their own: arcane matter and heat a craft
/// landscape's setting, blights about the Veil's and the confluences' landscapes, storm
/// coasts under the pressure craft's storm tracks.
fn offered(kind: SupportKind) -> &'static [(ResourceKind, Option<Commodity>)] {
    match kind {
        SupportKind::Spring => &[(ResourceKind::Spring, None)],
        SupportKind::Salt => &[(ResourceKind::Evaporite, Some(Commodity::Salt))],
        _ => &[],
    }
}
/// Everyday ground, the commodity it yields and the test of a catena level's soil and
/// slope that holds it.
type Holds = fn(&Soil, f64) -> bool;
const GROUND: [(ResourceKind, Commodity, Holds); 5] = [
    (
        ResourceKind::Quarry,
        Commodity::BuildingStone,
        |s, slope| s.kind == SoilKind::Bare && slope < 0.6,
    ),
    (ResourceKind::Clay, Commodity::Clay, |s, _| {
        s.kind == SoilKind::Clay || s.texture < 0.12 && s.flooding < 0.3
    }),
    (ResourceKind::Gravel, Commodity::SandGravel, |s, _| {
        s.texture > 0.85 && s.kind != SoilKind::Bare
    }),
    (ResourceKind::Evaporite, Commodity::Salt, |s, _| {
        s.salinity > 0.6
    }),
    (ResourceKind::Peat, Commodity::Peat, |s, _| {
        matches!(s.kind, SoilKind::Peat | SoilKind::Fen) && s.organic > 0.7
    }),
];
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
