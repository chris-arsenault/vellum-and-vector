//! A place's catena: the soil of each of its levels, floor to crest, formed by the
//! hillslope rules on that level's ground and air.
use super::*;

/// How a level's ground bends: a catena's crest is convex and sheds its soil, its foot
/// concave and gathers what creeps down; the levels between are even slopes. Half the
/// hollowness that counts fully either way: a broad level holds both bends and evens.
const BENDS: [f64; 5] = [0., 0.5, 0., 0., -0.5];
/// Metres of hollow that hold water through the wet season: a closed place's floor.
const HOLLOW_FLOOR_M: f64 = 2.;
/// The share of a place a loess sheet must cover for loess to be the place's parent.
const SHEET_HOLDS: f64 = 0.5;

/// A place's soils, one for each level that holds ground, and each level's share.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catena {
    pub levels: [Option<Soil>; 5],
    pub shares: [f64; 5],
}
impl Catena {
    /// The soil of `level`, or of the nearest level that holds ground.
    pub fn at(&self, level: usize) -> Option<Soil> {
        (0..5)
            .filter(|&l| self.levels[l].is_some())
            .min_by_key(|&l| l.abs_diff(level))
            .and_then(|l| self.levels[l])
    }
    /// The soil of the level holding most of the place's ground.
    pub fn dominant(&self) -> Option<Soil> {
        self.dominant_level().and_then(|l| self.levels[l])
    }
    /// The level holding most of the place's ground, the lower of equals.
    pub fn dominant_level(&self) -> Option<usize> {
        (0..5)
            .filter(|&l| self.levels[l].is_some())
            .max_by(|&a, &b| self.shares[a].total_cmp(&self.shares[b]).then(b.cmp(&a)))
    }
    /// The share of the place's ground whose soil passes `test`.
    pub fn share(&self, test: impl Fn(&Soil) -> bool) -> f64 {
        (0..5)
            .filter(|&l| self.levels[l].as_ref().is_some_and(&test))
            .map(|l| self.shares[l])
            .sum()
    }
}
/// What catenas form from.
pub(super) struct Forming<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub sheets: &'a [LoessSheet],
    pub c: &'a SoilControls,
}
impl Forming<'_> {
    pub fn catena(&self, place: Place) -> Result<Catena, String> {
        let (geometry, _, _) = self.natural.shape(place);
        let body = match place {
            Place::Body(b) => Some(self.natural.bodies[b].kind),
            Place::Region(_) => None,
        };
        let setting = Setting {
            body,
            river: body == Some(BodyKind::RiverPlain),
            loess_m: self.loess(geometry)?,
        };
        Ok(catena_of(self.natural.conditions(place), &setting, self.c))
    }
    /// Metres of loess over a place most of which a sheet covers.
    fn loess(&self, g: &Geometry) -> Result<Option<f64>, String> {
        let k = self.d.k;
        let area = k.area(g)?;
        if area <= 0. {
            return Ok(None);
        }
        let mut best: Option<f64> = None;
        for sheet in self.sheets {
            let covered = k.intersection_areas(g, std::slice::from_ref(&sheet.geometry))?[0];
            if covered / area >= SHEET_HOLDS {
                let depth = sheet.depth_at(k, k.interior_position(g)?)?;
                if depth >= wind::LOESS_M {
                    best = Some(best.map_or(depth, |b: f64| b.max(depth)));
                }
            }
        }
        Ok(best)
    }
}
/// What a place is beyond its conditions: the body it is, whether a river floods its
/// floor, and the loess over it.
pub(super) struct Setting {
    pub body: Option<BodyKind>,
    pub river: bool,
    pub loess_m: Option<f64>,
}
/// What lies on a place's rock, and how deep: its own deposit, a river's alluvium on its
/// plain, a lake's clay in its bed, or a loess sheet over most of it.
fn laid(cond: &Conditions, setting: &Setting) -> (Option<Deposit>, f64) {
    let (mut laid, mut laid_m) = (cond.laid, cond.laid_m);
    match setting.body {
        Some(BodyKind::RiverPlain) => {
            laid = Some(Deposit::Alluvium);
            laid_m = laid_m.max(wind::LOESS_M);
        }
        Some(BodyKind::SaltPan | BodyKind::LakeBed) => {
            laid = Some(Deposit::LakeBed);
            laid_m = laid_m.max(wind::LOESS_M);
        }
        _ => {}
    }
    match setting.loess_m {
        Some(depth) if depth > laid_m || laid.is_none() => (Some(Deposit::Loess), depth),
        _ => (laid, laid_m),
    }
}
/// The rock under a place: a volcano's own, else the lithology's.
fn bedrock(cond: &Conditions, body: Option<BodyKind>) -> Rock {
    match (body, cond.rock) {
        (Some(BodyKind::Volcano), Some(r @ (Rock::Basalt | Rock::Tuff))) => r,
        (Some(BodyKind::Volcano), _) => Rock::Basalt,
        (_, Some(r)) => r,
        (_, None) => Rock::Strata,
    }
}
/// The water a place drains to: salt where it is closed, else a lake it holds, the sea
/// it meets, or a river.
fn outlet(cond: &Conditions, closed: bool) -> Outlet {
    if closed {
        Outlet::SaltLake
    } else if cond.lake > 0. {
        Outlet::Lake
    } else if cond.coast_km > 0. {
        Outlet::Sea
    } else {
        Outlet::River
    }
}
/// The catena of a place with conditions `cond`.
pub(super) fn catena_of(cond: &Conditions, setting: &Setting, c: &SoilControls) -> Catena {
    let body = setting.body;
    if body.is_some_and(BodyKind::water) {
        return Catena::default();
    }
    let river = setting.river;
    let (laid, laid_m) = laid(cond, setting);
    {
        let rock = bedrock(cond, body);
        let closed = cond.closed || matches!(body, Some(BodyKind::SaltPan | BodyKind::LakeBed));
        let ground = Ground {
            air: cond.air,
            fire: cond.craft(SupportKind::Fire),
            aurora: cond.craft(SupportKind::Aurora),
            pressure: cond.craft(SupportKind::Pressure),
            salt: cond.craft(SupportKind::Salt),
            variety: 0.,
        };
        let outlet = outlet(cond, closed);
        let mut catena = Catena::default();
        for (n, level) in cond.catena.iter().enumerate() {
            catena.shares[n] = level.share;
            if level.share <= 0. {
                continue;
            }
            let relief = (level.height_m - cond.low_m).max(0.);
            // Water-laid ground floors a place; till and loess blanket every level.
            let deposit = laid.filter(|dep| n <= 1 || dep.facts().blanket);
            let parent = match deposit {
                Some(dep) => Parent::Deposit(dep),
                None => Parent::Rock(rock),
            };
            let by_river = river && n == 0 || deposit.is_some_and(|dep| dep.facts().by_river);
            let g = Ground {
                air: level.air,
                ..ground
            };
            catena.levels[n] = Some(
                Hillslope {
                    g: &g,
                    c,
                    slope: level.slope,
                    relief,
                    closed: if closed && n == 0 { HOLLOW_FLOOR_M } else { 0. },
                    coast: cond.coast_m(),
                    bend: BENDS[n],
                    parent,
                    laid_m: if deposit.is_some() { laid_m } else { 0. },
                    rock,
                    outlet,
                    by_river,
                    gathering: 0.,
                    // A slope runs from the level down to the place's lowest ground, never
                    // beyond the place.
                    catchment_m: (relief / level.slope.max(1e-3)).min(cond.half_width_m),
                }
                .sample(),
            );
        }
        catena
    }
}
