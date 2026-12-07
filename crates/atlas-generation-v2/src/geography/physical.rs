use super::*;
use crate::climate::{self, ClimateDomain, ClimateForcing};
use crate::hydrology::{Domain, HydroClimate};
use crate::scale::Scale;
use crate::spatial::Point;

/// The climate stations of one candidate run, shared by the four climate owners. Source
/// influence is sampled once when the sources exist; an owner reaches it only through
/// its declared read of them.
pub(super) fn climate_domain(
    k: &dyn SpatialKernel,
    g: &Geology,
    scale: Scale,
) -> Result<ClimateDomain, String> {
    let domain = ClimateDomain::from_terrain(k, g.terrain()?, scale)?;
    let Some(sources) = MagicSources::get(g) else {
        return Ok(domain);
    };
    let forcing = sources.forcing();
    domain.force(&|p, height| {
        let source = forcing.at(p, height)?;
        Ok(ClimateForcing {
            fire_warming_c: source.fire_warming_c,
            aurora: source.aurora_supply,
            pressure_upwelling: source.pressure_upwelling,
            pressure_wake: source.pressure_wake,
            pressure_storm: source.pressure_storm,
            pressure_direction: source.pressure_direction,
            pressure_source: source.pressure_source,
        })
    })
}
impl Stage<'_> {
    pub(super) fn climate(
        &self,
        k: &dyn SpatialKernel,
        d: &ClimateDomain,
        up: &Upstream<'_>,
        seed: u64,
    ) -> Result<Outcome, String> {
        let p = self.parent;
        let id = up.owner();
        Ok(match id {
            Wind::ID => Outcome::Wind(climate::wind(
                d,
                up,
                seed,
                &self.controls::<Wind>()?,
                p.and_then(Wind::get),
            )?),
            Ocean::ID => Outcome::Currents(climate::ocean_circulation(
                k,
                d,
                up,
                seed,
                &self.controls::<Ocean>()?,
                p.and_then(Ocean::get),
            )?),
            Thermal::ID => Outcome::Temperature(climate::temperature(
                d,
                up,
                seed,
                &self.controls::<Thermal>()?,
                p.and_then(Thermal::get),
            )?),
            Moisture::ID => Outcome::Moisture(climate::moisture(
                d,
                up,
                seed,
                &self.controls::<Moisture>()?,
                p.and_then(Moisture::get),
            )?),
            _ => return Err(format!("Unknown climate owner {id}")),
        })
    }
}

/// The climate a drainage station sees: temperature, rain, marine exposure and the
/// Aurora supply from the sky, from the climate products and the sources' forcing.
pub(super) fn station_climate<'a>(
    up: &Upstream<'a>,
) -> Result<impl Fn(Point, f64) -> Result<HydroClimate, String> + 'a, String> {
    let thermal = up.get::<Thermal>()?;
    let moisture = up.get::<Moisture>()?;
    let ocean = up.get::<Ocean>()?;
    let magic = up.get::<MagicSources>()?.forcing();
    Ok(move |p: Point, height: f64| {
        let t = thermal.sample(p).ok_or_else(|| {
            format!(
                "Missing thermal support for drainage stations at {p:?}; climate covers {:?}",
                thermal.extent()
            )
        })?;
        let rain = moisture
            .sample(p)
            .ok_or("Missing precipitation for drainage stations")?;
        let supply = magic.at(p, height)?;
        Ok(HydroClimate {
            temperature_c: t.mean_c,
            seasonal_range_c: t.seasonal_range_c,
            rainfall_mm_year: rain.annual_mm,
            marine_exposure: ocean.sample(p).map_or(0., |m| m.exposure),
            aurora_source: supply.aurora_source,
            aurora_potential: supply.aurora_supply,
        })
    })
}

impl Stage<'_> {
    pub(super) fn water(
        &self,
        k: &dyn SpatialKernel,
        g: &Geology,
        up: &Upstream<'_>,
        seed: u64,
        lineage: Lineage,
    ) -> Result<Outcome, String> {
        let id = up.owner();
        let forcing = station_climate(up)?;
        // Ice runs on the pre-ice terrain; drainage sees the post-ice land mask (with
        // glacial drowned-ground already removed from continents) while `Drainage::over`
        // applies ice's elevation carving once.
        let terrain = if id == WaterNetwork::ID {
            let mut t = (**g.terrain()?).clone();
            t.continents = g.land_before(k, Some(WaterNetwork::ID))?;
            std::borrow::Cow::Owned(t)
        } else {
            std::borrow::Cow::Borrowed(g.terrain()?.as_ref())
        };
        let domain = Domain::new(k, &terrain, self.settings, lineage, &forcing)?;
        Ok(match id {
            IceGeography::ID => Outcome::Ice(IceGeography::generate(
                &domain,
                seed,
                &self.controls::<IceGeography>()?,
                up.get::<crate::past::WorldPast>()?,
                self.parent.and_then(IceGeography::get),
            )?),
            WaterNetwork::ID => {
                let rivers: Vec<_> = self
                    .settings
                    .instructions
                    .declarations
                    .iter()
                    .filter(|d| d.outcome.owner() == WaterNetwork::ID)
                    .cloned()
                    .collect();
                let reference = |id| {
                    [
                        crate::geology::LAND,
                        crate::geology::ROCK,
                        crate::geology::FORMS,
                        crate::geology::HEIGHT,
                    ]
                    .into_iter()
                    .find_map(|owner| g.products.get(owner)?.value.feature_geometry(id))
                };
                let mut network = WaterNetwork::generate_with_intents(
                    &domain,
                    up,
                    seed,
                    &self.controls::<WaterNetwork>()?,
                    self.parent.and_then(WaterNetwork::get),
                    (&rivers, &reference),
                )?;
                record_emergence(k, g, &mut network)?;
                Outcome::Drainage(network)
            }
            _ => return Err(format!("Unknown hydrology owner {id}")),
        })
    }
}

fn record_emergence(
    k: &dyn SpatialKernel,
    g: &Geology,
    network: &mut WaterNetwork,
) -> Result<(), String> {
    use crate::hydrology::{Earthwork, HydroFeature};
    if !network
        .amendments
        .iter()
        .any(|a| a.kind == Earthwork::ShoreAccretion)
    {
        return Ok(());
    }
    let terrain = g.terrain_before(k, Some(WaterNetwork::ID))?;
    let shapes: Vec<_> = terrain
        .continents
        .land
        .iter()
        .map(|l| l.geometry.clone())
        .collect();
    if shapes.is_empty() {
        return Ok(());
    }
    let Some(land) = k.union_all(&shapes)? else {
        return Ok(());
    };
    let bed = terrain.evaluator(k)?;
    let fidelity = terrain.sampling_metres.unwrap_or(1.);
    let mut shore = std::collections::BTreeMap::<_, Vec<_>>::new();
    for (cause, piece) in network.emerged_shore(k, &land, &|p| bed.height(p, fidelity))? {
        shore.entry(cause).or_default().push(piece);
    }
    for (cause, pieces) in shore {
        let Some(geometry) = k.union_all(&pieces)? else {
            continue;
        };
        let id = atlas_map::Id::v5(cause, b"emergent shore");
        network.landforms.retain(|f| f.id != id);
        network.landforms.push(HydroFeature {
            id,
            cause,
            geometry,
            kind: "emergent-shore".into(),
            layer: "geology".into(),
            attributes: Default::default(),
        });
    }
    Ok(())
}
