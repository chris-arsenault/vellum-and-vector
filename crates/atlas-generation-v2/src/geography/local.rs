use super::*;
use crate::{geology::LocalScale, urban::UrbanInputs};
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
        id: &str,
        seed: u64,
        lineage: Lineage,
    ) -> Result<Outcome, String> {
        let terrain = g.terrain_before(k, Some(id))?;
        let eval = terrain.evaluator(k)?;
        let fidelity = terrain.sampling_metres.unwrap_or(1.);
        let height = |p| eval.height(p, fidelity);
        let selection = self.selection();
        let magic = self.settled_magic(k, g)?;
        let opportunities = society::opportunities(g, &magic)?;
        let water = g.settled_water(k, &magic)?;
        let input = UrbanInputs {
            kernel: k,
            selection: &selection,
            settlements: Settlements::require(g)?,
            economy: Economy::require(g)?,
            cultures: Cultures::require(g)?,
            ways: RegionalWays::require(g)?,
            places: RegionalPlaces::require(g)?,
            water: &water,
            opportunities: &opportunities,
            height: &height,
        };
        match id {
            CityProgram::ID => Ok(Outcome::CityProgram(CityProgram::generate(
                &input,
                seed,
                &self.controls::<CityProgram>()?,
            )?)),
            CityLayout::ID => Ok(Outcome::CityLayout(CityLayout::generate(
                &input,
                CityProgram::require(g)?,
                seed,
                &self.controls::<CityLayout>()?,
            )?)),
            _ => {
                let soils = Soils::require(g)?.query(k)?;
                let vegetation = g.effective_cover(k, Some(id))?;
                let cover = vegetation.query(k)?;
                let hazards = Resources::require(g)?.query(k)?;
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
                    working_land: WorkingLand::require(g)?,
                    lineage,
                    ground: &ground,
                    program: CityProgram::get(g).filter(|_| district),
                    layout: CityLayout::get(g).filter(|_| district),
                };
                Ok(match id {
                    AccessNetwork::ID => Outcome::Streets(AccessNetwork::generate(
                        &street,
                        seed,
                        &self.controls::<AccessNetwork>()?,
                    )?),
                    Holdings::ID => Outcome::Holdings(Holdings::generate(
                        &street,
                        AccessNetwork::require(g)?,
                        seed,
                        &self.controls::<Holdings>()?,
                    )?),
                    Premises::ID => Outcome::Premises(Premises::generate(
                        &street,
                        AccessNetwork::require(g)?,
                        Holdings::require(g)?,
                        seed,
                        &self.controls::<Premises>()?,
                    )?),
                    LocalWorks::ID => Outcome::Services(LocalWorks::generate(
                        &street,
                        AccessNetwork::require(g)?,
                        Holdings::require(g)?,
                        Premises::require(g)?,
                        seed,
                        &self.controls::<LocalWorks>()?,
                    )?),
                    _ => return Err(format!("Unknown local process {id}")),
                })
            }
        }
    }
}
