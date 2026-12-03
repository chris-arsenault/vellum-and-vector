use super::*;
use crate::geography::Upstream;
use crate::past::{EpisodeKind, WorldPast};

/// Share of the great cold's summer cooling the mean air felt on ground its ice left
/// open: the ice reached far past where the air was only a little colder.
const GLACIAL_MEAN_COOLING: f64 = 0.3;
/// The past climates a refuge may be left from, latest first: the pluvial's wetter air and
/// the great cold's colder air, each as a change to today's.
struct Eras {
    eras: Vec<Era>,
}
#[derive(Clone, Copy)]
struct Era {
    cooling_c: f64,
    rain: f64,
}
impl Eras {
    fn of(past: Option<&WorldPast>) -> Self {
        let era = |kind, cooling: f64| {
            past.and_then(|p| p.episode(kind)).map(|e| Era {
                cooling_c: e.summer_cooling_c * cooling,
                rain: e.rain,
            })
        };
        Self {
            eras: [
                era(EpisodeKind::Pluvial, 1.),
                era(EpisodeKind::GlacialMaximum, GLACIAL_MEAN_COOLING),
            ]
            .into_iter()
            .flatten()
            .collect(),
        }
    }
    /// The habitat the latest past climate that favoured another than today's gave this
    /// site, if one did.
    fn habitat(&self, today: &Site, habitat: impl Fn(&Site) -> Habitat) -> Option<Habitat> {
        let now = habitat(today);
        self.eras
            .iter()
            .map(|e| {
                habitat(&Site {
                    air: Atmosphere {
                        mean_c: today.air.mean_c - e.cooling_c,
                        annual_mm: today.air.annual_mm * e.rain,
                        aridity: today.air.aridity / e.rain.max(0.1),
                    },
                    ..*today
                })
            })
            .find(|&h| h != now)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Habitat {
    Forest,
    Grassland,
    Desert,
    Tundra,
    Alpine,
    Marsh,
    CoastalHeath,
    EmberGrove,
    ThawMeadow,
    RimeForest,
    GlowLichenBarrens,
    FogHeath,
    MossForest,
    Deepwood,
    WendingFen,
    WellMeadow,
    BarrowHeath,
    SaltPan,
    GlassFlat,
}
impl Habitat {
    pub fn wooded(self) -> bool {
        matches!(
            self,
            Self::Forest | Self::EmberGrove | Self::RimeForest | Self::MossForest | Self::Deepwood
        )
    }
    pub fn wet(self) -> bool {
        matches!(self, Self::Marsh | Self::WendingFen)
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HabitatMix {
    pub primary: Habitat,
    pub secondary: Habitat,
    pub primary_share: f64,
    pub transition_m: f64,
    pub protected: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BiomeControls {
    pub forest: f64,
    pub grassland: f64,
    pub desert: f64,
    pub diversity: f64,
    pub refugia: f64,
    pub transition: f64,
    pub zones: Vec<Zone<Habitat>>,
}
impl Default for BiomeControls {
    fn default() -> Self {
        Self {
            forest: 0.6,
            grassland: 0.52,
            desert: 0.5,
            diversity: 0.55,
            refugia: 0.24,
            transition: 0.5,
            zones: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Biomes {
    pub regions: Vec<Patch<HabitatMix>>,
}
impl PatchQuery<'_, HabitatMix> {
    pub fn at(&self, p: Point) -> Result<Option<HabitatMix>, String> {
        let Some(patch) = self.patch(p)? else {
            return Ok(None);
        };
        let mut value = patch.value;
        let radius = value.transition_m;
        for (i, distance) in self.index.distances(
            Bounds(p[0] - radius, p[1] - radius, p[0] + radius, p[1] + radius),
            Position::XY(p),
        )? {
            let neighbor = &self.patches[i];
            if distance > 0. && distance < radius && neighbor.value.primary != value.primary {
                let ratio = (0.5 + 0.5 * distance / radius).min(value.primary_share);
                if ratio < value.primary_share {
                    value.primary_share = ratio;
                    value.secondary = neighbor.value.primary
                }
            }
        }
        Ok(Some(value))
    }
}
impl Biomes {
    pub fn query<'a>(
        &'a self,
        k: &'a dyn SpatialKernel,
    ) -> Result<PatchQuery<'a, HabitatMix>, String> {
        PatchQuery::new(k, &self.regions)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.regions
            .iter()
            .map(|p| feature(p, "biomes", &class_name(p.value.primary)))
            .collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &BiomeControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let soil = up.get::<Soils>()?;
        finite_controls(&[
            c.forest,
            c.grassland,
            c.desert,
            c.diversity,
            c.refugia,
            c.transition,
        ])?;
        let query = soil.query(d.k)?;
        let spacing = d.spacing(3.5 + 3.5 * c.diversity);
        let parents = inherited(d, parent.map_or(&[][..], |b| b.regions.as_slice()))?;
        let previous = PatchQuery::new(d.k, &parents)?;
        let mut groups = std::collections::BTreeMap::<(Habitat, Habitat), Vec<Geometry>>::new();
        let mut details = vec![];
        let draw = Chance::for_seed(seed, "ecological refugia");
        let past = Eras::of(up.optional::<WorldPast>()?);
        for (i, g) in cells(d, seed, 3.5 + 3.5 * c.diversity)?
            .into_iter()
            .enumerate()
        {
            let p = xy(d.k.interior_position(&g)?);
            let Some(soil) = query.at(p)? else { continue };
            let site = d.environment(p)?;
            let n = perturb(seed, p, spacing * 2.);
            let mix = suitability(&site, soil, n, c, spacing);
            let prior = previous.patch(p)?;
            // A refuge holds on where a past climate favoured another habitat than
            // today's; the more contested today's habitat, the likelier it survives.
            let refuge = past
                .habitat(&site, |s| suitability(s, soil, n, c, spacing).primary)
                .filter(|_| draw.unit(p) < c.refugia * (1. - mix.primary_share));
            if prior.is_some() || refuge.is_some() {
                let mut v = mix;
                if let Some(old) = prior {
                    v.secondary = old.value.primary
                } else if let Some(h) = refuge {
                    v.secondary = v.primary;
                    v.primary = h;
                }
                let radius = spacing * draw.between([p[1], p[0]], [0.19, 0.47]);
                let shape = lobe(
                    p,
                    [radius, radius * 0.57],
                    draw.between(p, [0., std::f64::consts::PI]),
                    seed,
                    0.65,
                );
                if let Some(geometry) =
                    d.k.overlay(&shape, &g, Overlay::Intersection)?
                        .and_then(polygon)
                {
                    details.push(Patch {
                        id: d.id("habitat refuge", i),
                        source: prior.map(|b| b.id),
                        geometry,
                        value: v,
                        scale_m: spacing,
                        seed,
                        pinned: false,
                    })
                }
            }
            groups
                .entry((mix.primary, mix.secondary))
                .or_default()
                .push(g);
        }
        let mut regions = vec![];
        for ((primary, secondary), gs) in groups {
            if let Some(shape) = d.k.union_all(&gs)? {
                for (index, g) in crate::continents::polygons(&shape)?.iter().enumerate() {
                    let id = d.id(
                        &format!(
                            "{}-{} bioregion",
                            class_name(primary),
                            class_name(secondary)
                        ),
                        index,
                    );
                    regions.push(Patch {
                        id,
                        source: None,
                        geometry: Geometry::Polygon {
                            coordinates: g.clone(),
                        },
                        value: HabitatMix {
                            primary,
                            secondary,
                            primary_share: 0.86,
                            transition_m: spacing * (0.04 + 0.24 * c.transition),
                            protected: false,
                        },
                        scale_m: spacing,
                        seed,
                        pinned: false,
                    })
                }
            }
        }
        drop(previous);
        regions.extend(parents);
        regions.extend(details);
        supported(d, &query, c, seed, spacing, &mut regions)?;
        protect(d, &mut regions)?;
        apply_zones(d, c, spacing, seed, &mut regions)?;
        Ok(Self { regions })
    }
}
fn suitability(s: &Site, soil: SoilSample, n: f64, c: &BiomeControls, scale: f64) -> HabitatMix {
    let rain = (s.air.annual_mm / 1450.).clamp(0., 1.);
    let warmth = ((s.air.mean_c + 9.) / 25.).clamp(0., 1.);
    let high = (s.z / 3600.).clamp(0., 1.);
    let mut scores = [
        (
            Habitat::Forest,
            0.22 + rain * 0.52 + warmth * 0.13 + soil.fertility * 0.28 + c.forest * 0.24
                - s.air.aridity * 0.58
                - high * 0.35,
        ),
        (
            Habitat::Grassland,
            0.49 + warmth * 0.15 + c.grassland * 0.24 - (rain - 0.51).abs() * 0.38,
        ),
        (
            Habitat::Desert,
            s.air.aridity * 0.78 + (1. - rain) * 0.3 + warmth * 0.15 + c.desert * 0.16,
        ),
        (Habitat::Tundra, (1. - warmth) * 1.07 + 0.07),
        (Habitat::Alpine, high * 1.06 + (1. - warmth) * 0.27),
        (
            Habitat::Marsh,
            if matches!(soil.kind, SoilKind::Peat | SoilKind::Alluvial) {
                0.56 + rain * 0.45 - soil.drainage * 0.22
            } else {
                0.05
            },
        ),
        (
            Habitat::CoastalHeath,
            if soil.kind == SoilKind::Sand && s.z < 100. {
                0.52 + (1. - warmth) * 0.14 + rain * 0.17
            } else {
                0.1
            },
        ),
    ];
    scores[0].1 += n * 0.23 * c.diversity;
    scores[1].1 -= n * 0.19 * c.diversity;
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    HabitatMix {
        primary: scores[0].0,
        secondary: scores[1].0,
        primary_share: (0.55 + (scores[0].1 - scores[1].1)).min(0.98),
        transition_m: scale * (0.04 + 0.24 * c.transition),
        protected: false,
    }
}
fn habitat_on(kind: SupportKind, s: &Site, g: SoilSample, base: Habitat) -> Option<Habitat> {
    Some(match kind {
        SupportKind::Fire => {
            if s.air.mean_c < 3. {
                Habitat::ThawMeadow
            } else {
                Habitat::EmberGrove
            }
        }
        SupportKind::Aurora if s.air.mean_c < 6. => {
            if g.depth_m > 0.7 {
                Habitat::RimeForest
            } else {
                Habitat::GlowLichenBarrens
            }
        }
        SupportKind::Pressure => {
            if s.air.annual_mm > 1150. {
                Habitat::MossForest
            } else {
                Habitat::FogHeath
            }
        }
        SupportKind::Greenwood => {
            if g.drainage < 0.28 {
                Habitat::WendingFen
            } else if s.air.aridity > 0.63 {
                Habitat::WellMeadow
            } else {
                Habitat::Deepwood
            }
        }
        SupportKind::Salt => saline_habitat(s, g),
        SupportKind::River | SupportKind::Floodplain | SupportKind::Spring => {
            if s.air.mean_c < 0. {
                Habitat::Tundra
            } else {
                Habitat::Marsh
            }
        }
        SupportKind::Ice => Habitat::Tundra,
        SupportKind::Hallowed => base,
        _ => return None,
    })
}
fn protect(d: &Domain<'_>, regions: &mut Vec<Patch<HabitatMix>>) -> Result<(), String> {
    // A maintained boundary can shelter several existing habitat identities at once.
    // Preserve each patch's character, including habitats supported by earlier influences.
    for s in d
        .supports
        .iter()
        .filter(|s| s.kind == SupportKind::Hallowed && s.strength > 0.)
    {
        let Some(shape) = d.support_shape(s, 0.)? else {
            continue;
        };
        let mask = d.k.prepare_area(&shape)?;
        let mut protected = vec![];
        for patch in regions.iter().filter(|p| !p.value.protected) {
            if let Some(geometry) = mask.intersection(&patch.geometry)?.and_then(polygon) {
                protected.push(Patch {
                    id: Id::v5(s.id, &patch.id.to_bytes()),
                    source: Some(patch.id),
                    geometry,
                    value: HabitatMix {
                        protected: true,
                        ..patch.value
                    },
                    ..patch.clone()
                });
            }
        }
        let ids: std::collections::BTreeSet<_> = protected.iter().map(|p| p.id).collect();
        regions.retain(|p| !ids.contains(&p.id));
        regions.extend(protected);
    }
    Ok(())
}
fn supported(
    d: &Domain<'_>,
    query: &PatchQuery<'_, SoilSample>,
    c: &BiomeControls,
    seed: u64,
    spacing: f64,
    regions: &mut Vec<Patch<HabitatMix>>,
) -> Result<(), String> {
    for s in d.supports {
        let extra = if s.kind == SupportKind::River {
            s.width_m * 0.9
        } else {
            0.
        };
        if !matches!(
            s.kind,
            SupportKind::Fire
                | SupportKind::Aurora
                | SupportKind::Pressure
                | SupportKind::Greenwood
                | SupportKind::Salt
                | SupportKind::River
                | SupportKind::Floodplain
                | SupportKind::Ice
                | SupportKind::Spring
        ) || s.strength <= 0.
        {
            continue;
        }
        let Some(g) = d
            .support_shape(s, extra)?
            .map(|g| d.dry(&g))
            .transpose()?
            .flatten()
        else {
            continue;
        };
        let p = xy(d.k.interior_position(&g)?);
        let Some(ground) = query.at(p)? else { continue };
        let site = d.environment(p)?;
        let mut mix = suitability(&site, ground, 0., c, spacing);
        let Some(primary) = habitat_on(s.kind, &site, ground, mix.primary) else {
            continue;
        };
        mix.secondary = mix.primary;
        mix.primary = primary;
        mix.primary_share = (0.54 + 0.42 * s.strength).clamp(0.5, 1.);
        let id = Id::v5(s.id, b"supported habitat");
        regions.retain(|r| r.id != id);
        regions.push(Patch {
            id,
            source: Some(s.id),
            value: mix,
            geometry: g,
            scale_m: spacing,
            seed,
            pinned: false,
        });
    }
    Ok(())
}
fn apply_zones(
    d: &Domain<'_>,
    c: &BiomeControls,
    spacing: f64,
    seed: u64,
    regions: &mut Vec<Patch<HabitatMix>>,
) -> Result<(), String> {
    for zone in &c.zones {
        let g = d
            .dry(&zone.geometry)?
            .ok_or("Habitat instruction needs terrestrial support")?;
        let pos = xy(d.k.interior_position(&g)?);
        let base = PatchQuery::new(d.k, regions)?
            .at(pos)?
            .ok_or("Habitat instruction has no substrate")?;
        if zone.kind != base.primary && zone.kind != base.secondary {
            return Err(format!(
                "Requested {} habitat is incompatible with the local climate or magical medium",
                class_name(zone.kind)
            ));
        }
        regions.retain(|r| r.id != zone.id);
        regions.push(Patch {
            id: zone.id,
            source: None,
            value: HabitatMix {
                primary: zone.kind,
                ..base
            },
            geometry: g,
            scale_m: spacing,
            seed,
            pinned: true,
        })
    }
    Ok(())
}
fn saline_habitat(s: &Site, g: SoilSample) -> Habitat {
    if s.air.aridity > 0.75 {
        Habitat::GlassFlat
    } else if g.salinity > 0.6 {
        Habitat::SaltPan
    } else {
        Habitat::BarrowHeath
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dry steppe today was grassland in the wetter pluvial, and cold ground was tundra in
    /// the great cold: refuges can hold those habitats. A world without that past, or a
    /// site its climates left alike, leaves none.
    #[test]
    fn refuges_hold_the_habitats_past_climates_gave() {
        let site = |mean_c: f64, annual_mm: f64| Site {
            rock: crate::structure::Material::Shield,
            z: 200.,
            slope: 0.01,
            air: Atmosphere {
                mean_c,
                annual_mm,
                aridity: 400. / annual_mm,
            },
        };
        let classify = |s: &Site| {
            if s.air.mean_c < 0. {
                Habitat::Tundra
            } else if s.air.annual_mm < 300. {
                Habitat::Desert
            } else if s.air.annual_mm < 700. {
                Habitat::Grassland
            } else {
                Habitat::Forest
            }
        };
        let past = WorldPast::draw(
            1,
            &crate::past::PastControls {
                pluvial: 1.,
                glaciation: 0.5,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        let eras = Eras::of(Some(&past));
        assert_eq!(
            eras.habitat(&site(18., 250.), classify),
            Some(Habitat::Grassland)
        );
        assert_eq!(
            eras.habitat(&site(4., 900.), classify),
            Some(Habitat::Tundra)
        );
        assert_eq!(eras.habitat(&site(25., 2000.), classify), None);
        assert_eq!(Eras::of(None).habitat(&site(18., 250.), classify), None);
    }
}
