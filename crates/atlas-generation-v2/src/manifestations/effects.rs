use super::*;
use crate::{
    hydrology::{Amendment, Earthwork, HydroFeature},
    structure::{Material, Structure},
};
use atlas_map::{spatial::BoundsIndex, Bounds};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GroundAlteration {
    BakedRock,
    SteamFractures,
    RootBinding,
    BrineCrust,
}
#[derive(Clone, Debug)]
pub struct SurfaceRock {
    pub province: Id,
    pub bedrock: Material,
    pub surface: Vec<(Id, GroundAlteration)>,
}
pub struct RockSurface<'a> {
    k: &'a dyn SpatialKernel,
    structure: &'a Structure,
    provinces: BoundsIndex,
    amendments: &'a [LandChange],
    changes: BoundsIndex,
}
impl RockSurface<'_> {
    /// Shallow changes can coexist on the same bedrock.
    pub fn at(&self, p: Point) -> Result<Option<SurfaceRock>, String> {
        let b = Bounds(p[0], p[1], p[0], p[1]);
        let here = point(p);
        for index in self.provinces.query(b) {
            let province = &self.structure.provinces[index];
            if !self
                .k
                .relation(&province.geometry, &here, Predicate::Covers)?
            {
                continue;
            }
            let mut surface = vec![];
            for i in self.changes.query(b) {
                let change = &self.amendments[i];
                if let Some(kind) = change.effect.alteration() {
                    if self
                        .k
                        .relation(&change.geometry, &here, Predicate::Covers)?
                    {
                        surface.push((change.cause, kind));
                    }
                }
            }
            return Ok(Some(SurfaceRock {
                province: province.id,
                bedrock: province.material,
                surface,
            }));
        }
        Ok(None)
    }
}
impl PhysicalEffect {
    fn alteration(&self) -> Option<GroundAlteration> {
        Some(match self {
            Self::Hardening => GroundAlteration::BakedRock,
            Self::SteamFractures => GroundAlteration::SteamFractures,
            Self::RootedBanks => GroundAlteration::RootBinding,
            Self::BrineCrust => GroundAlteration::BrineCrust,
            _ => return None,
        })
    }
}
impl Manifestations {
    pub fn rock_surface<'a>(
        &'a self,
        k: &'a dyn SpatialKernel,
        structure: &'a Structure,
    ) -> Result<RockSurface<'a>, String> {
        let mut provinces = BoundsIndex::default();
        for p in &structure.provinces {
            provinces.push(k.bounds(&p.geometry)?);
        }
        let mut changes = BoundsIndex::default();
        for a in &self.amendments {
            changes.push(k.bounds(&a.geometry)?);
        }
        Ok(RockSurface {
            k,
            structure,
            provinces,
            amendments: &self.amendments,
            changes,
        })
    }

    pub fn surface_features(&self) -> Vec<ProcessFeature> {
        self.amendments
            .iter()
            .filter_map(|a| {
                let kind = a.effect.alteration()?;
                let kind = serde_json::json!(kind).as_str()?.to_owned();
                Some(ProcessFeature {
                    id: key(a.cause, "surface alteration", a.target.unwrap_or(Id::NIL)),
                    layer: "geology",
                    kind,
                    geometry: a.geometry.clone(),
                    attributes: json!({"cause":a.cause,"carrier":a.target}),
                })
            })
            .collect()
    }

    pub(super) fn erosion(&self, k: &dyn SpatialKernel) -> Result<Vec<Amendment>, String> {
        let mut operations = vec![];
        for a in &self.amendments {
            let (kind, depth) = match a.effect {
                PhysicalEffect::ShoreScour { depth_m } => (Earthwork::ShoreScour, depth_m),
                PhysicalEffect::SteamFractures => {
                    let Some(m) = self.meetings.iter().find(|m| m.id == a.cause) else {
                        continue;
                    };
                    (Earthwork::SteamFracture, 1.5 * m.strength)
                }
                _ => continue,
            };
            let reach = self
                .supports
                .iter()
                .find(|s| s.id == a.cause)
                .map(|s| s.reach_m)
                .unwrap_or(k.area(&a.geometry)?.sqrt());
            // An inset core gives the unchanged margin a smooth transition into the cut.
            let feather = (reach * 0.12).max(0.1);
            let axis = k
                .buffer(&a.geometry, -feather)?
                .and_then(atlas_map::regions::polygon)
                .unwrap_or(point(center(k, &a.geometry)?));
            operations.push(Amendment {
                cause: a.cause,
                kind,
                axis,
                support: a.geometry.clone(),
                radius_m: feather,
                displacement_m: -depth,
            });
        }
        Ok(operations)
    }

    pub fn effective_water(
        &self,
        k: &dyn SpatialKernel,
        base: &WaterNetwork,
    ) -> Result<WaterNetwork, String> {
        let mut water = base.clone();
        let reaches: BTreeMap<_, _> = base.reaches.iter().map(|r| (r.id, r)).collect();
        let springs: BTreeMap<_, _> = base
            .landforms
            .iter()
            .filter(|f| f.kind == "spring")
            .map(|f| (f.id, f.cause))
            .collect();
        for a in &self.amendments {
            let Some(target) = a.target else { continue };
            let (kind, attr, geometry, carrier) = match a.effect {
                PhysicalEffect::WarmReach { delta_c } => {
                    let Some(r) = reaches.get(&target) else {
                        continue;
                    };
                    let Some(g) = k.overlay(&r.geometry, &a.geometry, Overlay::Intersection)?
                    else {
                        continue;
                    };
                    if k.length(&g)? <= 0. {
                        continue;
                    }
                    ("warm-water", ("warmingC", json!(delta_c)), g, target)
                }
                PhysicalEffect::RootedBanks => {
                    let Some(reach) = springs.get(&target).and_then(|id| reaches.get(id)) else {
                        continue;
                    };
                    let Some(banks) = area(k, &reach.geometry, reach.width_m.max(1.))? else {
                        continue;
                    };
                    let Some(g) = overlay(k, &banks, &a.geometry, Overlay::Intersection)? else {
                        continue;
                    };
                    ("root-bound-banks", ("spring", json!(target)), g, reach.id)
                }
                _ => continue,
            };
            water
                .landforms
                .push(hydro_effect(a, kind, "rivers", carrier, geometry, attr));
        }
        Ok(water)
    }

    pub fn effective_ice(
        &self,
        k: &dyn SpatialKernel,
        base: &IceGeography,
    ) -> Result<IceGeography, String> {
        let mut ice = base.clone();
        let records: BTreeMap<_, _> = base.records.iter().map(|r| (r.id, r)).collect();
        let mut preserved = vec![];
        let mut retained = BTreeMap::<Id, f64>::new();
        for a in &self.amendments {
            let PhysicalEffect::PreserveIce { fraction } = a.effect else {
                continue;
            };
            let Some(r) = a.target.and_then(|id| records.get(&id)) else {
                continue;
            };
            let Some(inside) = overlay(k, &r.geometry, &a.geometry, Overlay::Intersection)? else {
                continue;
            };
            let f = fraction.clamp(0., 1.);
            for (i, m) in base.meltwater.iter().enumerate() {
                if k.relation(&inside, &point(m.point), Predicate::Covers)? {
                    preserved.push((i, f));
                }
            }
            let fraction_of_field = k.area(&inside)? / k.area(&r.geometry)?.max(1.);
            let amount = retained.entry(r.id).or_default();
            *amount = amount.max(f * fraction_of_field);
            ice.records.push(hydro_effect(
                a,
                "preserved-ice",
                &r.layer,
                r.id,
                inside,
                ("retainedFraction", json!(f)),
            ));
        }
        for r in &mut ice.records {
            if let Some(f) = retained.get(&r.id) {
                r.attributes.insert("retainedFraction".into(), json!(f));
            }
        }
        // Multiple preservation sources at the same outlet retain the strongest local fraction.
        for (i, f) in preserved {
            ice.meltwater[i].volume_m3_year = ice.meltwater[i]
                .volume_m3_year
                .min(base.meltwater[i].volume_m3_year * (1. - f));
        }
        Ok(ice)
    }
}
fn hydro_effect(
    a: &LandChange,
    kind: &str,
    layer: &str,
    target: Id,
    geometry: Geometry,
    (name, value): (&str, serde_json::Value),
) -> HydroFeature {
    HydroFeature {
        id: key(a.cause, kind, target),
        cause: a.cause,
        kind: kind.into(),
        layer: layer.into(),
        geometry,
        attributes: [("carrier".into(), json!(target)), (name.into(), value)].into(),
    }
}
