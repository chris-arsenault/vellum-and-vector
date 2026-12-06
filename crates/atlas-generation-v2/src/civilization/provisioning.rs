//! Working land and how places are fed. Each language family's folk tamed the wild
//! kinds of their homeland: a grain, a pulse or root, a fruit tree, a cap where fungi
//! grow, and herd beasts and fowl, and their peoples carry them. The land is worked by
//! the ways of the people on it and by how far it lies from market: gardens, orchards
//! and the best fields close in, wide fields and managed woods beyond, pasture and
//! upland grazing further, and the range of moving herders and foragers past that,
//! with wild land where few live (von Thünen). Water-led fields need a people that
//! leads water, terraces a people that terraces. Each place's country grows more than
//! its folk eat or less; a town eats from its country, and a great city from far off.
use super::country::{smooth, Country, Living, Mode};
use super::peoples::{Cultures, FolkRank, Ways};
use super::*;
use crate::{
    chance::Noise,
    ecology::{Biota, CoverChange, CoverKind, Form, Kingdom, Role},
    hydrology::StationGrid,
};

/// How a tract of land is worked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LandUse {
    /// Rain-fed fields.
    Arable,
    /// Fields watered by channels led from rivers.
    Irrigated,
    /// Fields on terraces cut into hillsides.
    Terraced,
    /// Fields sown on ground a river's flood leaves wet.
    FloodRecession,
    /// Fields kept flooded in warm wet lowland.
    WetFields,
    /// Orchards and tended groves.
    Orchard,
    /// Fungal beds in fungal country.
    FungalBeds,
    /// Woods cut and tended for timber and fuel.
    ManagedWood,
    /// Pasture kept near home.
    Pasture,
    /// Upland grazing herds climb to in summer.
    Transhumance,
    /// The range of a moving herding people.
    Range,
    /// Hunting and gathering grounds.
    Foraging,
}
impl LandUse {
    pub fn cultivated(self) -> bool {
        matches!(
            self,
            Self::Arable
                | Self::Irrigated
                | Self::Terraced
                | Self::FloodRecession
                | Self::WetFields
                | Self::Orchard
                | Self::FungalBeds
        )
    }
    /// The kind it publishes as.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Arable => "fields",
            Self::Irrigated => "irrigated-fields",
            Self::Terraced => "terraced-fields",
            Self::FloodRecession => "flood-fields",
            Self::WetFields => "wet-fields",
            Self::Orchard => "orchards",
            Self::FungalBeds => "fungal-beds",
            Self::ManagedWood => "managed-woods",
            Self::Pasture => "grazing",
            Self::Transhumance => "summer-grazing",
            Self::Range => "herding-range",
            Self::Foraging => "foraging-grounds",
        }
    }
    fn label(self) -> u8 {
        self as u8 + 1
    }
    fn of(label: u8) -> Option<Self> {
        ALL_USES.get((label as usize).checked_sub(1)?).copied()
    }
    /// The kinds of domesticate grown or kept on this use.
    fn keeps(self) -> &'static [Domestic] {
        use Domestic::*;
        match self {
            Self::Arable
            | Self::Irrigated
            | Self::Terraced
            | Self::FloodRecession
            | Self::WetFields => &[Grain, Pulse, Draught, Fowl],
            Self::Orchard => &[Fruit],
            Self::FungalBeds => &[Cap],
            Self::Pasture | Self::Transhumance | Self::Range => &[Herd, Draught],
            Self::ManagedWood | Self::Foraging => &[],
        }
    }
}
const ALL_USES: [LandUse; 12] = [
    LandUse::Arable,
    LandUse::Irrigated,
    LandUse::Terraced,
    LandUse::FloodRecession,
    LandUse::WetFields,
    LandUse::Orchard,
    LandUse::FungalBeds,
    LandUse::ManagedWood,
    LandUse::Pasture,
    LandUse::Transhumance,
    LandUse::Range,
    LandUse::Foraging,
];
/// What a domesticate is to the people who keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Domestic {
    Grain,
    /// A pulse or root crop.
    Pulse,
    /// A fruit or nut tree.
    Fruit,
    /// A cultivated fungus.
    Cap,
    /// Herd beasts for milk, meat, wool or hides.
    Herd,
    /// A beast of burden or the plough.
    Draught,
    Fowl,
}
/// A tamed kind: the wild species it was bred from, and the language family whose folk
/// tamed it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Domesticate {
    pub id: Id,
    pub wild: Id,
    pub kind: Domestic,
    pub family: Id,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tract {
    pub id: Id,
    pub settlement: Id,
    pub geometry: Geometry,
    pub use_kind: LandUse,
    pub intensity: f64,
    pub access: Point,
    /// The domesticates grown or kept on it.
    #[serde(default)]
    pub crops: Vec<Id>,
}
/// How a place is fed: what its country grows over what its folk eat, and what its
/// own people eat.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Provision {
    pub settlement: Id,
    /// People's worth of food its country grows beyond what its country folk eat.
    pub surplus: f64,
    /// Its own people.
    pub eaters: f64,
    /// Surplus less eaters: below nought, the place lives on food brought in.
    pub balance: f64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkingLand {
    pub tracts: Vec<Tract>,
    #[serde(default)]
    pub clearings: Vec<CoverChange>,
    #[serde(default)]
    pub domesticates: Vec<Domesticate>,
    #[serde(default)]
    pub provisions: Vec<Provision>,
    #[serde(default)]
    grid: Option<StationGrid>,
    #[serde(default)]
    uses: Vec<u8>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LandUseControls {
    /// How far from market land is worked, toward one.
    pub extent: f64,
    /// How hard worked land is farmed, toward one.
    pub intensity: f64,
    /// How much herding is favoured over fields, toward one.
    pub pastoral: f64,
    /// How much of the woodland under fields and pasture has been cleared, toward one.
    pub clearing: f64,
    pub protected: Vec<Geometry>,
    pub pins: Vec<Tract>,
}
impl Default for LandUseControls {
    fn default() -> Self {
        Self {
            extent: 0.5,
            intensity: 0.6,
            pastoral: 0.5,
            clearing: 0.5,
            protected: vec![],
            pins: vec![],
        }
    }
}
/// Metres of travel from market over which the work put into land falls away by half.
const MARKET_FALLOFF_M: f64 = 30_000.;
impl WorkingLand {
    /// How the land at `p` is worked, if it is.
    pub fn use_at(&self, p: Point) -> Option<LandUse> {
        let c = self.grid.as_ref()?.around(p)?;
        let (i, _) = c.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
        LandUse::of(*self.uses.get(i)?)
    }
    pub fn provision(&self, settlement: Id) -> Option<&Provision> {
        self.provisions.iter().find(|p| p.settlement == settlement)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.tracts
            .iter()
            .map(|t| {
                feature(t.id, "plots", t.use_kind.kind(), t.geometry.clone(), json!({
                    "use": t.use_kind, "settlement": t.settlement, "intensity": (t.intensity * 100.).round() / 100.,
                    "access": t.access, "crops": t.crops,
                    "provision": self.provision(t.settlement),
                }))
            })
            .collect()
    }
    pub fn generate(
        c: &Country<'_>,
        up: &Upstream<'_>,
        seed: u64,
        controls: &LandUseControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        shares(&[
            controls.extent,
            controls.intensity,
            controls.pastoral,
            controls.clearing,
        ])?;
        let cultures = up.get::<Cultures>()?;
        let settlements = up.get::<Settlements>()?;
        let biota = up.optional::<Biota>()?;
        let draw = Chance::for_seed(seed, "working countryside");
        let mut out = Self {
            grid: Some(c.s.land.grid),
            uses: vec![0; c.len()],
            domesticates: match parent {
                Some(p) => p.domesticates.clone(),
                None => domesticate(c, cultures, biota, draw),
            },
            ..Default::default()
        };
        let sources: Vec<(usize, f64)> = settlements
            .centers
            .iter()
            .filter_map(|s| c.station(s.center).map(|i| (i, 0.)))
            .collect();
        let held: Vec<Id> = settlements
            .centers
            .iter()
            .filter(|s| c.station(s.center).is_some())
            .map(|s| s.id)
            .collect();
        let mut markets = Markets {
            reach: c.reach(&sources, f64::INFINITY, &|l| l.mode != Mode::Door),
            held,
            work: vec![0f64; c.len()],
        };
        let cultures_ix = cultures.lookup(c.s.d.kernel)?;
        let noise = Noise::new(draw.nth(3), 6. * c.spacing().max(2_000.), 3);
        for i in (0..c.len()).filter(|&i| c.land(i)) {
            let p = c.point(i);
            let Some(here) = cultures_ix.at(p)? else {
                continue;
            };
            let plot = Plot {
                near: (-markets.reach.cost[i] / (MARKET_FALLOFF_M * (0.4 + 1.6 * controls.extent)))
                    .exp(),
                rural: settlements.rural_at(p),
                swell: noise.signed(p),
            };
            if plot.rural <= 0.05 {
                continue;
            }
            let (use_kind, intensity) = choose(c, i, &here.people.ways, &plot, controls);
            out.uses[i] = use_kind.label();
            markets.work[i] = intensity;
        }
        out.tracts(c, cultures, &cultures_ix, &markets)?;
        out.provide(c, settlements, &markets, controls);
        out.clear(c, controls, &markets.work)?;
        for pin in &controls.pins {
            if !out.tracts.iter().any(|t| t.id == pin.id) {
                out.tracts.push(pin.clone());
            }
        }
        Ok(out)
    }
    /// Tracts: the stations each place's folk work the same way, outlined together.
    fn tracts(
        &mut self,
        c: &Country<'_>,
        cultures: &Cultures,
        cultures_ix: &super::peoples::CultureLookup<'_>,
        markets: &Markets,
    ) -> Result<(), String> {
        let (held, work) = (&markets.held, &markets.work);
        let mut groups: BTreeMap<(usize, u8), Vec<usize>> = BTreeMap::new();
        for (i, &label) in self.uses.iter().enumerate().filter(|(_, l)| **l != 0) {
            let Some(m) = markets.reach.holder(i) else {
                continue;
            };
            groups.entry((m, label)).or_default().push(i);
        }
        for ((m, label), cells) in groups {
            let Some(use_kind) = LandUse::of(label) else {
                continue;
            };
            let Some(geometry) = c.outline(&cells)? else {
                continue;
            };
            let intensity = cells.iter().map(|&i| work[i]).sum::<f64>() / cells.len() as f64;
            let middle = cells[cells.len() / 2];
            let family = cultures_ix
                .at(c.point(middle))?
                .map(|h| cultures.people_of(h.people).family);
            let crops = self
                .domesticates
                .iter()
                .filter(|d| Some(d.family) == family && use_kind.keeps().contains(&d.kind))
                .map(|d| d.id)
                .collect();
            self.tracts.push(Tract {
                id: child(held[m], &format!("{use_kind:?} land")),
                settlement: held[m],
                geometry,
                use_kind,
                intensity,
                access: c.point(middle),
                crops,
            });
        }
        Ok(())
    }
    /// What each place's country grows beyond its folk's needs, against its own people.
    fn provide(
        &mut self,
        c: &Country<'_>,
        settlements: &Settlements,
        markets: &Markets,
        controls: &LandUseControls,
    ) {
        let (held, work) = (&markets.held, &markets.work);
        let mut surplus = vec![0f64; held.len()];
        let area = c.area_km2();
        for (i, &label) in self.uses.iter().enumerate() {
            let Some(m) = markets.reach.holder(i) else {
                continue;
            };
            let Some(u) = LandUse::of(label) else {
                continue;
            };
            let rural = settlements.rural_at(c.point(i)) * area;
            // Worked land feeds more than those who work it: the more so the harder it
            // is farmed, and fields more than herds.
            let yield_over =
                if u.cultivated() { 0.6 } else { 0.25 } * work[i] * (0.5 + controls.intensity);
            surplus[m] += rural * yield_over;
        }
        for (m, id) in held.iter().enumerate() {
            let eaters = settlements
                .centers
                .iter()
                .find(|s| s.id == *id)
                .and_then(|s| s.census)
                .unwrap_or(0) as f64;
            self.provisions.push(Provision {
                settlement: *id,
                surplus: surplus[m].round(),
                eaters,
                balance: (surplus[m] - eaters).round(),
            });
        }
    }
    /// Woods cleared under fields, and opened under pasture, where land is worked hard
    /// enough: the more of it the more the clearing control asks.
    fn clear(
        &mut self,
        c: &Country<'_>,
        controls: &LandUseControls,
        work: &[f64],
    ) -> Result<(), String> {
        let mut fields = vec![];
        let mut grazing = vec![];
        for i in 0..c.len() {
            let Some(u) = LandUse::of(self.uses[i]) else {
                continue;
            };
            if f64::from(c.woodland[i]) < 0.3 || work[i] < 1. - controls.clearing {
                continue;
            }
            if u.cultivated() {
                fields.push(i);
            } else if matches!(u, LandUse::Pasture) {
                grazing.push(i);
            }
        }
        for (cells, kind, key) in [
            (fields, CoverKind::Clearing, "cleared fields"),
            (grazing, CoverKind::Grass, "opened pasture"),
        ] {
            if cells.is_empty() {
                continue;
            }
            let Some(mut footprint) = c.outline(&cells)? else {
                continue;
            };
            for shape in &controls.protected {
                match c
                    .s
                    .d
                    .kernel
                    .overlay(&footprint, shape, Overlay::Difference)?
                    .and_then(polygon)
                {
                    Some(g) => footprint = g,
                    None => continue,
                }
            }
            self.clearings.push(CoverChange {
                cause: c.s.d.lineage.own("working land", key),
                footprint,
                kind,
            });
        }
        Ok(())
    }
}
/// The land each place's folk work: the travel from every station to its market, the
/// places that are markets, and how hard each station is worked.
struct Markets {
    reach: super::country::Reach,
    held: Vec<Id>,
    work: Vec<f64>,
}
/// A station as its market sees it: how near, nought to one, how many folk a square
/// kilometre work it, and the local swell of chance that breaks up even ground.
struct Plot {
    near: f64,
    rural: f64,
    swell: f64,
}
/// How station `i` is worked by a people of `ways` on `plot`: the use whose living the
/// people lean on and the ground supports, worked harder toward market.
fn choose(
    c: &Country<'_>,
    i: usize,
    ways: &Ways,
    plot: &Plot,
    controls: &LandUseControls,
) -> (LandUse, f64) {
    let kind = broad_use(c, i, ways, plot, controls);
    let kind = match kind {
        LandUse::Arable => fields(c, i, ways, plot),
        LandUse::Pasture
            if ways.pattern != super::peoples::Pattern::Mobile
                && c.height(i) > 1200.
                && plot.near < 0.5 =>
        {
            LandUse::Transhumance
        }
        k => k,
    };
    let crowd = smooth(1., 60., plot.rural);
    let intensity =
        (controls.intensity * (0.3 + 0.7 * plot.near) * (0.4 + 0.6 * crowd)).clamp(0., 1.);
    (kind, intensity)
}
/// Whether a station is fields, beds, grazing, range, wood or foraging ground: what the
/// people lean on and the ground supports, the case for fields falling away from market.
fn broad_use(
    c: &Country<'_>,
    i: usize,
    ways: &Ways,
    plot: &Plot,
    controls: &LandUseControls,
) -> LandUse {
    let (near, swell) = (plot.near, plot.swell);
    let lean = |l: Living| ways.living(l).max(0.02) * c.supports_living(i, l);
    let fields = lean(Living::Cultivation) * (1.3 - controls.pastoral * 0.6);
    let herds = lean(Living::Herding) * (0.7 + controls.pastoral * 0.6);
    let fungal = lean(Living::Fungal);
    let forage = lean(Living::Foraging) * 0.6;
    let wood = f64::from(c.woodland[i]);
    let mobile = ways.pattern == super::peoples::Pattern::Mobile;
    let options = [
        (LandUse::FungalBeds, fungal * (0.4 + 0.6 * near)),
        (
            LandUse::Pasture,
            herds * (0.5 + 0.5 * near) * if mobile { 0.2 } else { 1. },
        ),
        (
            LandUse::Range,
            herds * if mobile { 1.2 } else { 0.15 * (1. - near) },
        ),
        (LandUse::ManagedWood, wood * 0.5 * near * (1. - 0.3 * swell)),
        (LandUse::Foraging, forage * (1. - near)),
        (
            LandUse::Arable,
            fields * (0.35 + 0.65 * near) * (1. + 0.25 * swell),
        ),
    ];
    match options.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        Some((kind, best)) if best > 0.005 => kind,
        _ => LandUse::Foraging,
    }
}
/// How fields are made: flooded in warm wet floodplains, sown after the flood where it
/// comes in one season, watered by peoples that lead water in dry land, terraced by
/// those that terrace on slopes, and set with orchards near market where the people
/// tend living groves or the country is warm.
fn fields(c: &Country<'_>, i: usize, ways: &Ways, plot: &Plot) -> LandUse {
    let land = &c.s.land;
    let moist = c.air[i].moisture();
    let winter = c.air[i].winter_c();
    let watered = f64::from(c.discharge[i]) > 0. || land.floodplain[i];
    let tended = ways.practises(crate::crafts::Craft::Greenwood) > 0.3
        && c.strength(i, crate::crafts::Craft::Greenwood) > 0.2;
    if land.floodplain[i] && winter > 8. && moist > 1.2 {
        LandUse::WetFields
    } else if land.floodplain[i] && c.air[i].seasonal_contrast > 0.5 {
        LandUse::FloodRecession
    } else if ways.irrigation && moist < 0.7 && watered {
        LandUse::Irrigated
    } else if ways.terraces && f64::from(land.slope[i]) > 0.08 {
        LandUse::Terraced
    } else if plot.near > 0.7 && winter > -2. && (tended || (plot.swell > 0.6 && winter > 4.)) {
        LandUse::Orchard
    } else {
        LandUse::Arable
    }
}
/// The kinds a world's families tamed: for each family, from the everyday wild species
/// whose tolerance its homeland's air suits, nearer its homeland the likelier.
fn domesticate(
    c: &Country<'_>,
    cultures: &Cultures,
    biota: Option<&Biota>,
    draw: Chance,
) -> Vec<Domesticate> {
    let Some(biota) = biota else { return vec![] };
    let mut out = vec![];
    for f in cultures.folk.iter().filter(|f| f.rank == FolkRank::Family) {
        let Some(home) = c.station(f.origin) else {
            continue;
        };
        let air = &c.air[home];
        let peoples: Vec<&super::peoples::Folk> = cultures
            .folk
            .iter()
            .filter(|p| p.rank == FolkRank::People && p.parent == Some(f.id))
            .collect();
        let leans = |l: Living| peoples.iter().map(|p| p.ways.living(l)).fold(0., f64::max);
        let wanted: Vec<(Domestic, f64)> = vec![
            (Domestic::Grain, leans(Living::Cultivation)),
            (Domestic::Pulse, leans(Living::Cultivation)),
            (Domestic::Fruit, leans(Living::Cultivation) * 0.8),
            (Domestic::Cap, leans(Living::Fungal)),
            (Domestic::Herd, leans(Living::Herding).max(0.1)),
            (
                Domestic::Draught,
                leans(Living::Cultivation).max(leans(Living::Herding)),
            ),
            (Domestic::Fowl, 0.3),
        ];
        for (n, (kind, need)) in wanted.into_iter().enumerate() {
            if need < 0.05 {
                continue;
            }
            let candidates: Vec<(Id, f64)> = biota
                .species
                .iter()
                .filter(|s| s.counted.is_none() && s.abundance >= 0.3 && fits(s, kind))
                .filter(|s| {
                    let t = &s.tolerance;
                    air.winter_c() >= t.winter_min_c - 6. && air.summer_c() <= t.summer_max_c + 4.
                })
                .map(|s| {
                    (
                        s.id,
                        s.abundance * (-dist(s.origin, f.origin) / 2.5e6).exp(),
                    )
                })
                .collect();
            let weights: Vec<f64> = candidates.iter().map(|v| v.1).collect();
            let Some(k) =
                crate::chance::ticket(draw.about(&f.id.to_bytes()).unit([n as f64, 0.]), &weights)
            else {
                continue;
            };
            out.push(Domesticate {
                id: child(f.id, &format!("{kind:?} domesticate")),
                wild: candidates[k].0,
                kind,
                family: f.family,
            });
        }
    }
    out
}
fn fits(s: &crate::ecology::Species, kind: Domestic) -> bool {
    match kind {
        Domestic::Grain => s.kingdom == Kingdom::Plant && s.form == Form::Grass,
        Domestic::Pulse => s.kingdom == Kingdom::Plant && s.form == Form::Herb,
        Domestic::Fruit => {
            s.kingdom == Kingdom::Plant && matches!(s.form, Form::Canopy | Form::Shrub)
        }
        Domestic::Cap => s.kingdom == Kingdom::Fungus && s.form == Form::Stalk,
        Domestic::Herd => {
            s.kingdom == Kingdom::Animal
                && s.form == Form::Walker
                && matches!(s.role, Role::Grazer | Role::Browser)
                && (0.6..3.5).contains(&s.size_m)
        }
        Domestic::Draught => {
            s.kingdom == Kingdom::Animal
                && s.form == Form::Walker
                && matches!(s.role, Role::Grazer | Role::Browser)
                && s.size_m >= 1.5
        }
        Domestic::Fowl => {
            s.kingdom == Kingdom::Animal
                && matches!(s.form, Form::Flyer | Form::Wader | Form::Walker)
                && s.size_m < 0.7
                && s.role != Role::Predator
        }
    }
}
