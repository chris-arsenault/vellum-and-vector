use super::*;
use crate::{
    climate::{Moisture, Thermal, Wind},
    ecology::CoverKind,
    geology::LocalScale,
    urban::{UrbanGround, UrbanInputs},
};
use atlas_map::{
    regions::{as_geometry, rectangle},
    spatial::Overlay,
    Geometry,
};

impl Stage<'_> {
    fn selection(&self) -> Geometry {
        self.footprint
            .map(as_geometry)
            .unwrap_or_else(|| rectangle(self.frame))
    }
    pub(super) fn captured_district(&self, k: &dyn SpatialKernel) -> Result<bool, String> {
        if !matches!(self.settings.local, Some(LocalScale::Street { .. })) {
            return Ok(false);
        }
        let Some(layout) = self.parent.and_then(CityLayout::get) else {
            return Ok(false);
        };
        let selection = self.selection();
        for d in &layout.districts {
            if let Some(g) = k.overlay(&selection, &d.geometry, Overlay::Intersection)? {
                if k.area(&g)? > 0. {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
    pub(super) fn local_outcome(
        &self,
        k: &dyn SpatialKernel,
        g: &Geology,
        up: &Upstream<'_>,
        seed: u64,
        lineage: Lineage,
    ) -> Result<Outcome, String> {
        let id = up.owner();
        let terrain = g.terrain_before(k, Some(id))?;
        let eval = terrain.evaluator(k)?;
        let fidelity = terrain.sampling_metres.unwrap_or(1.);
        let height = |p| eval.height(p, fidelity);
        let selection = self.selection();
        up.declares(WaterNetwork::ID)?;
        let magic = crate::crafts::Magic::read(up)?;
        let opportunities = society::opportunities(up, &magic)?;
        let water = g.settled_water(k, &magic)?;
        let wildlife = if id == CityProgram::ID {
            up.optional::<crate::ecology::Wildlife>()?
        } else {
            None
        };
        let soils = up
            .get::<Soils>()?
            .query(k, up.get::<crate::ecology::NaturalRegions>()?)?;
        up.declares(Cover::ID)?;
        let vegetation = g.effective_cover(k, Some(id))?;
        let cover = vegetation.query(k)?;
        let hazards = up.get::<Resources>()?.query(k)?;
        let thermal = up.optional::<Thermal>()?;
        let moisture = up.optional::<Moisture>()?;
        let wind = up.optional::<Wind>()?;
        let urban_ground = |p: crate::spatial::Point| -> Result<UrbanGround, String> {
            let soil = soils.at(p)?;
            let stand = cover.at(p)?;
            let hazard = hazards.at(p)?;
            let temp = thermal.map_or(14.0, |t| t.near(p).mean_c);
            let aridity = moisture
                .and_then(|m| m.sample(p))
                .map_or(0.25, |r| r.aridity);
            let w = wind.map(|w| w.near(p));
            let wet_cover: f64 = if stand.is_some_and(|st| st.kind == CoverKind::WetGround) {
                0.85
            } else {
                0.0
            };
            let soil_flood = soil.map_or(0.0, |s| s.flooding);
            let drainage = soil.map_or(0.65, |s| s.drainage);
            Ok(UrbanGround {
                fertility: soil.map_or(0.55, |s| s.fertility),
                drainage,
                wetness: wet_cover
                    .max(soil_flood)
                    .max((0.35 - drainage).max(0.0) * 2.0)
                    .clamp(0.0, 1.0),
                soil_depth_m: soil.map_or(1.0, |s| s.depth_m),
                woodland: stand.map_or(0.15, |st| st.woodland),
                hazard,
                mean_temp_c: temp,
                aridity,
                wind: w.map_or([1.0, 0.0], |ws| ws.vector),
                wind_shelter: w.map_or(0.5, |ws| ws.shelter),
            })
        };
        let input = UrbanInputs {
            kernel: k,
            selection: &selection,
            settlements: up.get()?,
            economy: up.get()?,
            cultures: up.get()?,
            ways: up.get()?,
            places: up.get()?,
            water: &water,
            wildlife,
            opportunities: &opportunities,
            height: &height,
            ground: &urban_ground,
        };
        match id {
            CityProgram::ID => Ok(Outcome::CityProgram(CityProgram::generate(
                &input,
                seed,
                &self.controls::<CityProgram>()?,
            )?)),
            CityLayout::ID => Ok(Outcome::CityLayout(CityLayout::generate(
                &input,
                up,
                seed,
                &self.controls::<CityLayout>()?,
            )?)),
            _ => {
                let ground = |p| {
                    Ok(crate::street::StreetGround {
                        fertility: soils.at(p)?.map_or(0., |s| s.fertility),
                        woodland: cover.at(p)?.map_or(0., |s| s.woodland),
                        hazard: hazards.at(p)?,
                    })
                };
                let district = self.captured_district(k)?;
                let street = crate::street::StreetInputs {
                    urban: &input,
                    working_land: up.get()?,
                    lineage,
                    ground: &ground,
                    program: up.optional::<CityProgram>()?.filter(|_| district),
                    layout: up.optional::<CityLayout>()?.filter(|_| district),
                };
                Ok(match id {
                    AccessNetwork::ID => Outcome::Streets(AccessNetwork::generate(
                        &street,
                        seed,
                        &self.controls::<AccessNetwork>()?,
                    )?),
                    Holdings::ID => Outcome::Holdings(Holdings::generate(
                        &street,
                        up,
                        seed,
                        &self.controls::<Holdings>()?,
                    )?),
                    Premises::ID => Outcome::Premises(Premises::generate(
                        &street,
                        up,
                        seed,
                        &self.controls::<Premises>()?,
                    )?),
                    LocalWorks::ID => Outcome::Services(LocalWorks::generate(
                        &street,
                        up,
                        seed,
                        &self.controls::<LocalWorks>()?,
                    )?),
                    _ => return Err(format!("Unknown local process {id}")),
                })
            }
        }
    }
}
