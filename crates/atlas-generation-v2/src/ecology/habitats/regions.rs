//! The biome regions a map holds: neighbouring natural regions of one regime, each body
//! whose regime differs from the region around it, and the ground an author gave a
//! regime, each recording why that regime holds it and the climate it holds it under. A
//! map draws the figures among them at least its least region in size, and every author's
//! ground.
use super::*;
use atlas_map::spatial::Overlay;

/// Why a region holds its regime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RegimeCause {
    /// Trees grow here; the climate sets the forest's kind.
    Trees,
    /// Summers too cold for trees.
    TooCold,
    /// A growing season too short for trees.
    ShortSeason,
    /// Too little water against demand for trees.
    TooDry,
    /// Soil too salt for trees.
    Salt,
    /// Soil too thin to root trees.
    ThinSoil,
    /// Trees could grow, but the open regime holds the ground against them.
    Held,
    /// Ground that stays wet.
    Waterlogged,
    /// A craft's medium made it.
    Craft,
    /// An author favoured or required the regime here.
    Favoured,
}
/// One region's regime, why it holds there, and the mean climate of its ground.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Regime {
    pub habitat: Habitat,
    pub cause: RegimeCause,
    pub summer_c: f64,
    pub winter_c: f64,
    pub rain_mm: f64,
    /// Water against what the air would take: below one dry, above one wet.
    pub water: f64,
    /// Nought where rain falls evenly through the year, toward one where it all falls
    /// in one season.
    pub dry_season: f64,
    /// Whether the map draws it.
    #[serde(default)]
    pub shown: bool,
}
impl Habitat {
    /// Why this regime holds `site`, where an author `favoured` it there or not.
    pub(super) fn cause(self, site: &Site, favoured: bool) -> RegimeCause {
        if self.crafted() {
            RegimeCause::Craft
        } else if favoured {
            RegimeCause::Favoured
        } else if self.wet() {
            RegimeCause::Waterlogged
        } else if self.wooded() || self.fungal() {
            RegimeCause::Trees
        } else {
            site.treeless().unwrap_or(RegimeCause::Held)
        }
    }
}
/// What biome regions are joined from: the map's places, the regime each holds and its
/// site, and the author's areas.
pub(super) struct Joining<'a> {
    pub d: &'a Domain<'a>,
    pub natural: &'a NaturalRegions,
    pub held: &'a [Option<Habitat>],
    pub sites: &'a [Option<Site>],
    pub favoured: &'a [Zone<Habitat>],
    pub zones: &'a [Zone<Habitat>],
    /// The parent map's biomes, on a refined map.
    pub parent: Option<&'a Biomes>,
}
/// The biome regions of a map, and each place's region by its place among them.
pub(super) type Joined = (Vec<Patch<Regime>>, Vec<Option<u32>>);
impl Joining<'_> {
    /// The biome regions, and each place's region by its place among them: neighbouring
    /// regions of one regime joined, then the bodies whose regime differs from the region
    /// around them.
    pub fn regions(&self) -> Result<Joined, String> {
        let n = self.natural.regions.len();
        let mut out = vec![];
        let mut place_region = vec![None; self.held.len()];
        // Neighbouring regions of one regime, found across the links.
        let mut joins = Joins::new(n);
        for l in &self.natural.links {
            let (a, b) = (l.a as usize, l.b as usize);
            if self.held[a].is_some() && self.held[a] == self.held[b] {
                joins.join(a, b);
            }
        }
        // Regions of one biome on the parent map are one biome here, however this map's frame
        // parts them.
        let inherited = (0..n)
            .map(|r| self.inherited(r))
            .collect::<Result<Vec<_>, _>>()?;
        let mut first = std::collections::BTreeMap::new();
        for (r, biome) in inherited.iter().enumerate() {
            if let Some(biome) = biome {
                joins.join(*first.entry(*biome).or_insert(r), r);
            }
        }
        for places in joins.groups(|r| self.held[r].is_some()) {
            let h = self.held[places[0]].expect("joined regions hold a regime");
            let shapes: Vec<Geometry> = places
                .iter()
                .map(|&r| self.natural.regions[r].geometry.clone())
                .collect();
            let Some(geometry) = union(self.d.k, &shapes)?.and_then(atlas_map::regions::polygon)
            else {
                continue;
            };
            let largest = *places
                .iter()
                .max_by(|&&a, &&b| {
                    self.natural.regions[a]
                        .area_km2
                        .total_cmp(&self.natural.regions[b].area_km2)
                })
                .expect("a group has a region");
            let id = inherited[largest].unwrap_or_else(|| {
                Id::v5(self.natural.regions[largest].id, class_name(h).as_bytes())
            });
            for &r in &places {
                place_region[r] = Some(out.len() as u32);
            }
            let whole: Vec<Place> = places.iter().map(|&r| Place::Region(r)).collect();
            out.push(self.patch(id, geometry, h, &whole)?);
        }
        // A body of another regime than the region around it is a piece of its own.
        for (b, body) in self.natural.bodies.iter().enumerate() {
            let at = n + b;
            let Some(h) = self.held[at] else {
                continue;
            };
            let host = body.region.map(|r| r as usize);
            if h.aquatic() || host.is_some_and(|r| self.held[r] == Some(h)) {
                place_region[at] = host.and_then(|r| place_region[r]);
                continue;
            }
            place_region[at] = Some(out.len() as u32);
            // The same body on the parent map is the same biome.
            let id = Id::v5(body.cause, class_name(h).as_bytes());
            out.push(self.patch(id, body.geometry.clone(), h, &[Place::Body(b)])?);
        }
        out.extend(self.authored()?);
        Ok((out, place_region))
    }
    /// The parent map's biome that natural region `r` lies in, where it holds the same regime.
    fn inherited(&self, r: usize) -> Result<Option<Id>, String> {
        let (Some(parent), Some(h)) = (self.parent, self.held[r]) else {
            return Ok(None);
        };
        let at = self
            .d
            .k
            .interior_position(&self.natural.regions[r].geometry)?;
        for biome in parent.regions.iter().filter(|b| b.value.habitat == h) {
            if self.d.k.covers_points(&biome.geometry, &[at])?[0] {
                return Ok(Some(biome.id));
            }
        }
        Ok(None)
    }
    /// An author's ground, drawn as the author drew it.
    fn authored(&self) -> Result<Vec<Patch<Regime>>, String> {
        let mut out = vec![];
        for z in self.zones {
            if let Some(shape) = self
                .d
                .k
                .overlay(&z.geometry, &self.d.outline, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon)
            {
                let mut patch = self.patch(z.id, shape, z.kind, &[])?;
                patch.value.cause = RegimeCause::Favoured;
                patch.value.shown = true;
                patch.source = Some(z.id);
                out.push(patch);
            }
        }
        Ok(out)
    }
    /// The regime record of `habitat` over `places`: the cause most of their ground
    /// holds it by, and their mean climate by area; drawn where the regime is a figure
    /// and the ground at least the map's least region.
    fn patch(
        &self,
        id: Id,
        geometry: Geometry,
        habitat: Habitat,
        places: &[Place],
    ) -> Result<Patch<Regime>, String> {
        let k = self.d.k;
        let mut causes: Vec<(RegimeCause, f64)> = vec![];
        let mut sum = [0f64; 5];
        let mut total = 0.;
        for &place in places {
            let at = match place {
                Place::Region(r) => r,
                Place::Body(b) => self.natural.regions.len() + b,
            };
            let Some(site) = &self.sites[at] else {
                continue;
            };
            let (g, km2, _) = self.natural.shape(place);
            let favoured = covering(k, g, self.favoured)?.is_some_and(|z| z.kind == habitat);
            let cause = habitat.cause(site, favoured);
            match causes.iter_mut().find(|c| c.0 == cause) {
                Some(c) => c.1 += km2,
                None => causes.push((cause, km2)),
            }
            let a = &site.air;
            for (s, v) in sum.iter_mut().zip([
                a.summer_c(),
                a.winter_c(),
                a.annual_mm,
                site.water(),
                a.seasonal_contrast,
            ]) {
                *s += v * km2;
            }
            total += km2;
        }
        let mean = |i: usize| if total > 0. { sum[i] / total } else { 0. };
        let cause = causes
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
            .map_or(RegimeCause::Held, |c| c.0);
        let km2 = k.area(&geometry)? / 1e6;
        let value = Regime {
            habitat,
            cause,
            summer_c: mean(0).round(),
            winter_c: mean(1).round(),
            rain_mm: mean(2).round(),
            water: (mean(3) * 100.).round() / 100.,
            dry_season: (mean(4) * 100.).round() / 100.,
            shown: (habitat.figure() || cause == RegimeCause::Favoured)
                && km2 >= self.natural.least_km2,
        };
        Ok(Patch {
            id,
            source: None,
            geometry,
            pinned: self.zones.iter().any(|z| z.kind == habitat),
            value,
            scale_m: self.d.fidelity(),
            seed: id_seed(id),
        })
    }
}
