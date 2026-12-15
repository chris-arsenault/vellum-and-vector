//! Work on complete features in a continuous metre chart. A periodic image retains
//! the feature's identity, including the node and edge identities of a mountain range.
use crate::{
    continents::{Continents, LandOrigin, Landmass},
    landforms::{Form, Framework, Landforms},
    resolution::{Subject, SubjectSet},
    structure::{Province, Structure, TectonicBelt},
};
use atlas_map::{regions::translate, spatial::SpatialKernel, Bounds};
use serde::{de::DeserializeOwned, Serialize};
use std::sync::Arc;

fn shift(bounds: Bounds, target: Bounds, width: f64) -> f64 {
    ((target.0 + target.2 - bounds.0 - bounds.2) / (2. * width)).round() * width
}
fn bounds_shift(b: Bounds, x: f64) -> Bounds {
    Bounds(b.0 + x, b.1, b.2 + x, b.3)
}
fn images<T: Clone>(
    value: &Arc<T>,
    b: Bounds,
    target: Bounds,
    width: f64,
    surrounding: bool,
    translate: impl Fn(&mut T, f64),
) -> Vec<Arc<T>> {
    let nearest = shift(b, target, width);
    let offsets = if surrounding {
        vec![nearest - width, nearest, nearest + width]
    } else {
        vec![nearest]
    };
    offsets
        .into_iter()
        .filter(|&x| x == nearest || crate::spatial::intersects(bounds_shift(b, x), target))
        .map(|x| {
            if x == 0. {
                return value.clone();
            }
            let mut v = (**value).clone();
            translate(&mut v, x);
            Arc::new(v)
        })
        .collect()
}
fn land_shift(m: &mut Landmass, x: f64) {
    m.geometry = translate(&m.geometry, x);
    for r in &mut m.reaches {
        r.course.iter_mut().for_each(|p| p[0] += x);
    }
    match &mut m.origin {
        LandOrigin::Rifted { axis, .. } => *axis = translate(axis, x),
        LandOrigin::OceanicIsland { track, .. } => track.iter_mut().for_each(|p| p[0] += x),
        _ => {}
    }
}

fn subject_shift<D>(subj: &mut Subject<D>, dx: f64, mut shift_domain: impl FnMut(&mut D, f64)) {
    if dx == 0. {
        return;
    }
    subj.geometry = translate(&subj.geometry, dx);
    if let Some(locus) = &mut subj.roles.locus {
        locus.point[0] += dx;
    }
    if let Some(body) = &mut subj.roles.body {
        body.geometry = translate(&body.geometry, dx);
    }
    if let Some(stretch) = &mut subj.roles.stretch {
        stretch.geometry = translate(&stretch.geometry, dx);
    }
    for effect in &mut subj.roles.effects {
        effect.origin[0] += dx;
        if let Some(outline) = &mut effect.footprint {
            *outline = translate(outline, dx);
        }
    }
    if let Some(distribution) = &mut subj.roles.distribution {
        distribution.support = translate(&distribution.support, dx);
    }
    shift_domain(&mut subj.domain, dx);
}

fn shift_set<D>(
    set: &SubjectSet<D>,
    target: Bounds,
    width: f64,
    surrounding: bool,
    shift_domain: impl Fn(&mut D, f64) + Copy,
) -> SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    let shifted: Vec<_> = set
        .all()
        .unwrap_or_default()
        .into_iter()
        .flat_map(|s| {
            let b = crate::store::SpatialItem::item_bounds(&s);
            images(&Arc::new(s), b, target, width, surrounding, |subj, dx| {
                subject_shift(subj, dx, shift_domain);
            })
            .into_iter()
            .map(Arc::unwrap_or_clone)
        })
        .collect();
    SubjectSet::from_subjects(shifted).with_known_ids(set.known_ids_arc())
}

impl Continents {
    pub fn in_chart(
        &self,
        k: &dyn SpatialKernel,
        target: Bounds,
        width: f64,
        surrounding: bool,
    ) -> Result<Self, String> {
        let mut land = vec![];
        for m in &self.land {
            land.extend(images(
                m,
                k.bounds(&m.geometry)?,
                target,
                width,
                surrounding,
                land_shift,
            ));
        }
        Ok(Self {
            land,
            islands: shift_set(&self.islands, target, width, surrounding, |_, _| {}),
        })
    }
}
fn province_shift(p: &mut Province, x: f64) {
    p.center[0] += x;
    p.geometry = translate(&p.geometry, x);
    p.corridors.nodes.values_mut().for_each(|v| v[0] += x);
}
fn form_shift(f: &mut Form, x: f64) {
    f.center[0] += x;
    f.ridges.nodes.values_mut().for_each(|v| v[0] += x);
    match &mut f.framework {
        Some(
            Framework::Platform {
                outline, bounds, ..
            }
            | Framework::Orogen {
                outline, bounds, ..
            },
        ) => {
            *outline = translate(outline, x);
            *bounds = bounds_shift(*bounds, x);
        }
        Some(
            Framework::Edifice {
                outline, bounds, ..
            }
            | Framework::Impact {
                outline, bounds, ..
            },
        ) => {
            if let Some(o) = outline {
                *o = translate(o, x);
            }
            if let Some(b) = bounds {
                *b = bounds_shift(*b, x);
            }
        }
        _ => {}
    }
}
impl Structure {
    pub fn in_chart(
        &self,
        k: &dyn SpatialKernel,
        target: Bounds,
        width: f64,
        surrounding: bool,
    ) -> Result<Self, String> {
        let mut provinces = vec![];
        for p in &self.provinces {
            provinces.extend(images(
                p,
                k.bounds(&p.geometry)?,
                target,
                width,
                surrounding,
                province_shift,
            ));
        }
        let belts = self
            .belts
            .iter()
            .flat_map(|b| {
                images(
                    b,
                    b.support(),
                    target,
                    width,
                    surrounding,
                    |b: &mut TectonicBelt, x| b.axis.iter_mut().for_each(|p| p[0] += x),
                )
            })
            .collect();
        Ok(Self { provinces, belts })
    }
}

impl Landforms {
    pub fn in_chart(&self, target: Bounds, width: f64, surrounding: bool) -> Self {
        Self {
            forms: self
                .forms
                .iter()
                .flat_map(|f| images(f, f.support(), target, width, surrounding, form_shift))
                .collect(),
            volcanics: shift_set(&self.volcanics, target, width, surrounding, |_, _| {}),
            orogens: shift_set(&self.orogens, target, width, surrounding, |d, dx| {
                for pt in &mut d.spine {
                    pt[0] += dx;
                }
            }),
            escarpments: shift_set(&self.escarpments, target, width, surrounding, |d, dx| {
                for pt in &mut d.rim_points {
                    pt[0] += dx;
                }
            }),
            impacts: shift_set(&self.impacts, target, width, surrounding, |_, _| {}),
        }
    }
}
