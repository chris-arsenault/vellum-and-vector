use crate::chance::sampled_band;
use crate::{
    continents::{CoastIndex, Continents},
    landforms::Landforms,
    spatial::{edge_distance, mix, smooth, span, LineIndex, Point},
    structure::{Material, Structure},
    surface::Surface,
};
use atlas_map::{
    spatial::{BoundsIndex, SpatialIndex, SpatialKernel},
    Bounds, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, sync::Arc};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct HeightAnchor {
    pub id: Id,
    pub point: Point,
    pub radius: f64,
    pub height: f64,
}
impl HeightAnchor {
    pub fn support(self) -> Bounds {
        let [x, y] = self.point;
        let r = self.radius;
        Bounds(x - r, y - r, x + r, y + r)
    }
    pub fn validate(self) -> Result<(), String> {
        if self.radius > 0.
            && [self.point[0], self.point[1], self.radius, self.height]
                .iter()
                .all(|v| v.is_finite())
        {
            Ok(())
        } else {
            Err("A height anchor needs finite coordinates, height and positive radius".into())
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Terrain {
    #[serde(default)]
    pub local: bool,
    pub frame: Bounds,
    pub footprint: Option<atlas_map::RegionGeometry>,
    pub wavelength: f64,
    pub seed: u64,
    pub roughness: f64,
    pub continents: Arc<Continents>,
    pub structure: Arc<Structure>,
    pub forms: Arc<Landforms>,
    pub anchors: Vec<HeightAnchor>,
    pub parent: Option<Arc<Terrain>>,
}
/// Spatial indexes exist only while evaluating a particular immutable product version.
pub struct Evaluator<'a> {
    boundary: Option<crate::spatial::Boundary>,
    source: &'a Terrain,
    coasts: CoastIndex,
    provinces: Box<dyn SpatialIndex + 'a>,
    envelopes: BoundsIndex,
    nearby: RefCell<Vec<usize>>,
    ridges: Vec<LineIndex>,
    parent: Option<Box<Evaluator<'a>>>,
    changed_forms: Vec<bool>,
    replaced_forms: Vec<bool>,
}
impl Terrain {
    pub fn world_frame(&self) -> Bounds {
        self.parent.as_ref().map_or(self.frame, |p| p.world_frame())
    }
    pub fn evaluator<'a>(&'a self, kernel: &'a dyn SpatialKernel) -> Result<Evaluator<'a>, String> {
        let coasts = self.continents.index(kernel)?;
        let shapes: Vec<_> = self
            .structure
            .provinces
            .iter()
            .map(|p| p.geometry.clone())
            .collect();
        let provinces = kernel.index(&shapes)?;
        let mut envelopes = BoundsIndex::default();
        let ridges = self
            .forms
            .forms
            .iter()
            .map(|f| {
                envelopes.push(f.support());
                f.ridges.index()
            })
            .collect();
        let parent = self
            .parent
            .as_ref()
            .map(|p| p.evaluator(kernel).map(Box::new))
            .transpose()?;
        let (changed_forms, replaced_forms) = match self.parent.as_deref().filter(|_| self.local) {
            Some(p) => {
                let by_id: std::collections::BTreeMap<_, _> =
                    p.forms.forms.iter().map(|f| (f.id, f)).collect();
                let mut replaced = std::collections::BTreeSet::new();
                let changed = self
                    .forms
                    .forms
                    .iter()
                    .map(|f| match by_id.get(&f.id) {
                        None => true,
                        Some(old) if old.as_ref() == f.as_ref() => false,
                        Some(_) => {
                            replaced.insert(f.id);
                            true
                        }
                    })
                    .collect();
                (
                    changed,
                    p.forms
                        .forms
                        .iter()
                        .map(|f| replaced.contains(&f.id))
                        .collect(),
                )
            }
            None => (vec![], vec![]),
        };
        Ok(Evaluator {
            boundary: self
                .footprint
                .as_ref()
                .map(|b| crate::spatial::Boundary::new(kernel, b))
                .transpose()?,
            source: self,
            coasts,
            provinces,
            envelopes,
            nearby: RefCell::default(),
            ridges,
            parent,
            changed_forms,
            replaced_forms,
        })
    }
}
impl Evaluator<'_> {
    fn selected_relief(&self, p: Point, selected: &[bool]) -> f64 {
        let mut nearby = self.nearby.borrow_mut();
        self.envelopes
            .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
        nearby
            .iter()
            .copied()
            .filter(|&i| selected[i])
            .map(|i| self.source.forms.forms[i].contribution(p, &self.ridges[i]))
            .sum()
    }
    fn local_height(&self, parent: &Self, p: Point, fidelity: f64) -> Result<f64, String> {
        let base = parent.height(p, fidelity)?;
        let terrain = self.source;
        let room = match &self.boundary {
            Some(b) => b.inside_distance(p)?,
            None => edge_distance(terrain.frame, p),
        };
        let edge = smooth(room / (0.1 * span(terrain.frame)));
        if edge == 0. {
            return Ok(base);
        }
        let substrate = self.provinces.nearest_with_distance(Position::XY(p))?;
        let grain = substrate.map_or(0., |(i, _)| {
            let province = &terrain.structure.provinces[i];
            let (s, c) = province.bearing.sin_cos();
            let q = [(c * p[0] + s * p[1]) * 0.48, -s * p[0] + c * p[1]];
            let scale = match province.material {
                Material::Sedimentary => 3.,
                Material::Shield => 8.,
                Material::Metamorphic => 6.,
                Material::Volcanic => 11.,
            };
            terrain.roughness
                * scale
                * (0.22 * sampled_band(terrain.seed, q, scale * 4., fidelity)
                    + 0.06 * sampled_band(terrain.seed ^ 47, q, scale, fidelity))
        });
        let delta = self.selected_relief(p, &self.changed_forms)
            - parent.selected_relief(p, &self.replaced_forms)
            + grain;
        let radius_fraction =
            |a: &HeightAnchor| (p[0] - a.point[0]).hypot(p[1] - a.point[1]) / a.radius;
        let protected = parent
            .source
            .anchors
            .iter()
            .fold(1.0_f64, |w, a| w.min(smooth(radius_fraction(a))));
        // Preserve the shore datum even when the detail exceeds the local water depth.
        let room_to_datum = base.abs();
        let adjusted = if base * delta < 0. {
            delta * room_to_datum / (room_to_datum + delta.abs())
        } else {
            delta
        };
        let mut height = base + edge * protected * smooth(room_to_datum) * adjusted;
        for a in terrain.anchors.iter().skip(parent.source.anchors.len()) {
            height = mix(height, a.height, edge * smooth(1. - radius_fraction(a)));
        }
        Ok(height)
    }
    fn background(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = self.source;
        let Some((i, _)) = self.provinces.nearest_with_distance(Position::XY(p))? else {
            return Ok(90.);
        };
        let province = &terrain.structure.provinces[i];
        let (s, c) = province.bearing.sin_cos();
        let q = [(c * p[0] + s * p[1]) * 0.5, -s * p[0] + c * p[1]];
        let trend = match province.material {
            Material::Shield => 290.,
            Material::Volcanic => 380.,
            Material::Metamorphic => 340.,
            Material::Sedimentary => 130.,
        };
        Ok(trend
            * (1. + 0.55 * sampled_band(terrain.seed, q, province.length.max(fidelity), fidelity)))
    }
    pub fn height(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let terrain = self.source;
        if terrain.local {
            return self.local_height(
                self.parent
                    .as_deref()
                    .ok_or("Missing local terrain parent")?,
                p,
                fidelity,
            );
        }
        let distance = self.coasts.distance(p)?;
        let scale = terrain.wavelength;
        let detail = |n, w| sampled_band(terrain.seed + n, p, scale * w, fidelity);
        let mut height = if distance < 0. {
            -smooth(-distance / (scale * 0.08)) * 200.
                - smooth(-distance / (scale * 0.48)) * (2950. + 750. * detail(17, 0.28))
        } else {
            let mut nearby = self.nearby.borrow_mut();
            self.envelopes
                .query_into(Bounds(p[0], p[1], p[0], p[1]), &mut nearby);
            let relief = nearby
                .iter()
                .map(|&i| terrain.forms.forms[i].contribution(p, &self.ridges[i]))
                .sum::<f64>();
            let grain = terrain.roughness
                * (180. * detail(21, 0.17)
                    + 90. * detail(64, 0.07)
                    + 38. * detail(98, 0.025)
                    + 18. * detail(102, 0.01));
            let base = self.background(p, fidelity)?;
            let delta = relief + grain;
            let inland = if delta < 0. {
                base * base / (base - delta)
            } else {
                base + delta
            };
            smooth(distance / (scale * 0.028)) * inland
        };
        for anchor in &terrain.anchors {
            let r = (p[0] - anchor.point[0]).hypot(p[1] - anchor.point[1]) / anchor.radius;
            if r < 1. && height.signum() == anchor.height.signum() {
                let coast_weight = if r == 0. {
                    1.
                } else {
                    smooth(distance.abs() / (r * anchor.radius * 0.25))
                };
                height = mix(height, anchor.height, coast_weight * smooth(1. - r));
            }
        }
        if let Some(parent) = &self.parent {
            let room = match &self.boundary {
                Some(b) => b.inside_distance(p)?,
                None => edge_distance(terrain.frame, p),
            };
            let weight = smooth(room / (span(terrain.frame) * 0.1));
            if weight < 1. {
                height = mix(parent.height(p, fidelity)?, height, weight);
            }
        }
        Ok(height)
    }
    pub fn fill(&self, surface: &mut Surface, window: Bounds, fidelity: f64) -> Result<(), String> {
        let error = RefCell::new(None);
        surface.materialize(window, &|p| {
            self.height(p, fidelity).unwrap_or_else(|e| {
                *error.borrow_mut() = Some(e);
                0.
            })
        });
        if let Some(e) = error.into_inner() {
            surface.invalidate(window);
            return Err(e);
        }
        Ok(())
    }
}
impl crate::spatial::Sample for Evaluator<'_> {
    type Value = f64;
    fn sample(&self, p: Point, fidelity: f64) -> Result<Option<f64>, String> {
        if !crate::spatial::contains(self.source.frame, p) {
            return Ok(None);
        }
        if !fidelity.is_finite() || fidelity <= 0. {
            return Err("Specify a positive finite sampling distance".into());
        }
        self.height(p, fidelity).map(Some)
    }
}
