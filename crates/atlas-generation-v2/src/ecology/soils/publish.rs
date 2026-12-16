//! The soil lands a map draws: the few soils a body of ground made, each on that body —
//! black earth on its loess sheet, bottomlands on a river's plain, salt flats on a dry
//! basin's floor or an old lake bed, ashlands on a volcano. Soils that climate makes of
//! the rock everywhere — heath, moor, red earth — are each place's catena and are not
//! drawn: they follow the climate across whole lands and have no edge of their own.
//!
//! A land is drawn where it is at least the map's least natural region and its soil
//! holds at least half of that ground. A refined map keeps its parent's lands, cut to its
//! frame, and adds lesser ones only on ground its parent left undrawn.
use super::*;
use atlas_catalogue::Closed;

/// The share of a land's ground its soil must hold for the map to draw it.
const HOLDS: f64 = 0.5;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoilRegion {
    pub id: Id,
    pub kind: SoilKind,
    pub geometry: Geometry,
    pub area_km2: f64,
    /// The rock most of its ground stands on, and the deposit it formed on.
    pub rock: Rock,
    pub deposit: Option<Deposit>,
    /// What its ground yields as a whole, nought to one.
    pub productivity: f64,
    /// The share of its ground its soil holds.
    #[serde(default)]
    pub share: f64,
    /// The body or sheet that made it.
    #[serde(default)]
    pub cause: Option<Id>,
}
impl SoilRegion {
    fn feature(&self) -> ProcessFeature {
        let notable = self.kind.item().notable;
        ProcessFeature {
            id: self.id,
            layer: "soils",
            kind: notable.map_or("soil-land", |n| n.land).into(),
            geometry: self.geometry.clone(),
            attributes: json!({
                "soil": self.kind.item().entry.name,
                "rock": self.rock.properties().name,
                "deposit": self.deposit.map(|d| d.item().entry.name),
                "areaKm2": self.area_km2.round(),
                "productivity": (self.productivity * 100.).round() / 100.,
                "share": (self.share * 100.).round() / 100.,
                "cause": self.cause,
                "why": notable.map(|n| n.why),
            }),
            subject: Default::default(),
        }
    }
}
impl Soils {
    /// Soil catenas and regions remain internal substrate products for biomes, cover,
    /// resources, and agriculture; the retired `soils` vector layer publishes no features.
    pub fn features(&self) -> Vec<ProcessFeature> {
        let _ = SoilRegion::feature;
        Vec::new()
    }
}
/// The ground a map's soils form on.
#[derive(Clone, Copy, Default)]
pub struct Bodies<'a> {
    pub natural: Option<&'a NaturalRegions>,
}
/// What soil lands are placed from.
pub(super) struct Placing<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub soils: &'a Soils,
}
impl Placing<'_> {
    /// The soil lands of the map, its parent's first.
    pub fn lands(&self, parent: Option<&Soils>) -> Result<Vec<SoilRegion>, String> {
        let k = self.d.k;
        let mut out: Vec<SoilRegion> = vec![];
        let mut drawn: Vec<Geometry> = vec![];
        for r in parent.map_or(&[][..], |p| &p.regions) {
            if let Some(g) = k
                .overlay(&r.geometry, &self.d.outline, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon)
            {
                drawn.push(g.clone());
                out.push(SoilRegion {
                    geometry: g,
                    ..r.clone()
                });
            }
        }
        // A land is at least the map's least natural region: smaller ground of a soil is
        // the next map's to draw.
        let least_m2 = self.natural.least_km2 * 1e6;
        for (kind, bodies) in self.bodies() {
            let shapes: Vec<Geometry> = bodies.iter().map(|b| b.1.clone()).collect();
            let Some(all) = union(k, &shapes)?.and_then(atlas_map::regions::polygon) else {
                continue;
            };
            for g in polygons(all) {
                if k.area(&g)? < least_m2 {
                    continue;
                }
                let Some(g) = self.undrawn(g, &drawn)? else {
                    continue;
                };
                let mut cause = None;
                for (id, b) in &bodies {
                    if k.relation(&g, b, atlas_map::spatial::Predicate::Intersects)? {
                        cause = Some(*id);
                        break;
                    }
                }
                out.extend(self.land(kind, g, cause)?);
            }
        }
        Ok(out)
    }
    /// The bodies that make soils, by the soil they make: loess sheets, and the bodies
    /// whose own soil is one the catalogue names. Bodies of one soil that overlap or meet
    /// are one land.
    fn bodies(&self) -> std::collections::BTreeMap<SoilKind, Vec<(Id, Geometry)>> {
        let mut by_kind = std::collections::BTreeMap::<SoilKind, Vec<(Id, Geometry)>>::new();
        for s in &self.soils.sheets {
            by_kind
                .entry(SoilKind::Loess)
                .or_default()
                .push((s.id, s.geometry.clone()));
        }
        for (b, body) in self.natural.bodies.iter().enumerate() {
            if body.kind.water() || matches!(body.kind, BodyKind::Craft(_)) {
                continue;
            }
            let soil = self.soils.catena(self.natural, Place::Body(b)).dominant();
            if let Some(soil) = soil.filter(|s| s.kind.item().notable.is_some()) {
                by_kind
                    .entry(soil.kind)
                    .or_default()
                    .push((body.cause, body.geometry.clone()));
            }
        }
        by_kind
    }
    /// `g` less the ground the parent drew, which stays as the parent drew it.
    fn undrawn(&self, g: Geometry, drawn: &[Geometry]) -> Result<Option<Geometry>, String> {
        let mut g = Some(g);
        for d in drawn {
            g = match g {
                Some(g) => self
                    .d
                    .k
                    .overlay(&g, d, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon),
                None => None,
            };
        }
        Ok(g)
    }
    /// A soil land of `kind` on `geometry`, if its soil holds enough of the ground: the
    /// places under it, each by the ground it shares with the land.
    fn land(
        &self,
        kind: SoilKind,
        geometry: Geometry,
        cause: Option<Id>,
    ) -> Result<Option<SoilRegion>, String> {
        let k = self.d.k;
        let area = k.area(&geometry)?;
        if area <= 0. {
            return Ok(None);
        }
        let places: Vec<Place> = self.natural.every_place().collect();
        let shapes: Vec<Geometry> = places
            .iter()
            .map(|&p| self.natural.shape(p).0.clone())
            .collect();
        let shared = k.intersection_areas(&geometry, &shapes)?;
        // Bodies lie over regions: a body's ground is its own, the region's the rest.
        let mut weights = shared.clone();
        for (n, &p) in places.iter().enumerate() {
            if let Place::Body(b) = p {
                if let Some(r) = self.natural.bodies[b].region {
                    weights[r as usize] = (weights[r as usize] - shared[n]).max(0.);
                }
            }
        }
        let total: f64 = weights.iter().sum();
        if total <= 0. {
            return Ok(None);
        }
        let mut share = 0.;
        let mut productivity = 0.;
        let mut rock = (Rock::Strata, 0.);
        for (n, &p) in places.iter().enumerate() {
            let w = weights[n] / total;
            if w <= 0. {
                continue;
            }
            let catena = self.soils.catena(self.natural, p);
            share += w * catena.share(|s| s.kind == kind);
            productivity += w * catena.dominant().map_or(0., |s| s.productivity());
            if w > rock.1 {
                rock = (self.natural.conditions(p).rock.unwrap_or(Rock::Strata), w);
            }
        }
        if share < HOLDS {
            return Ok(None);
        }
        let [x, y] = crate::spatial::xy(k.interior_position(&geometry)?);
        let id = self.d.lineage.own(
            &format!("{} land", kind.item().entry.name),
            &format!("{:.0}:{:.0}", x / 1e3, y / 1e3),
        );
        Ok(Some(SoilRegion {
            id,
            kind,
            area_km2: area / 1e6,
            geometry,
            rock: rock.0,
            deposit: match kind {
                SoilKind::Loess => Some(Deposit::Loess),
                _ => None,
            },
            productivity,
            share,
            cause,
        }))
    }
}
/// The polygons of an area.
fn polygons(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        Geometry::Polygon { .. } => vec![g],
        _ => vec![],
    }
}
