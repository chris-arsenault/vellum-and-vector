use crate::chance::Chance;
use crate::{
    continents::Continents,
    spatial::{at, span, xy, Graph, Node, Point},
};
use atlas_catalogue::Closed;
use atlas_map::{
    regions::polygon,
    spatial::{Overlay, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::{f64::consts::PI, sync::Arc};

pub use atlas_materials::Crust;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corridor {
    Fault,
    Suture,
    Rift,
    Margin,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Province {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(default)]
    pub pinned: bool,
    #[serde(with = "crate::store::compact_id")]
    pub parent: Id,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub center: Point,
    pub crust: Crust,
    pub bearing: f64,
    pub length: f64,
    pub corridors: Graph<Corridor>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Structure {
    pub provinces: Vec<Arc<Province>>,
    #[serde(default)]
    pub belts: Vec<Arc<TectonicBelt>>,
}
mod tectonics;
pub use tectonics::{BeltKind, TectonicBelt};
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StructureControls {
    pub orientation: f64,
    pub activity: f64,
    pub diversity: f64,
    pub spacing: f64,
}
impl Default for StructureControls {
    fn default() -> Self {
        Self {
            orientation: 0.4,
            activity: 0.5,
            diversity: 0.75,
            spacing: 0.3,
        }
    }
}

impl Province {
    fn terrane_crust(&self, setting: Corridor, controls: StructureControls, draw: Chance) -> Crust {
        if draw.unit([1., 0.]) >= controls.diversity {
            return self.crust;
        }
        let u = draw.unit([2., 0.]);
        match setting {
            Corridor::Suture => match self.crust {
                Crust::Metamorphic => {
                    if u < 0.55 {
                        Crust::Shield
                    } else {
                        Crust::Sedimentary
                    }
                }
                _ => Crust::Metamorphic,
            },
            Corridor::Rift => {
                if self.crust == Crust::Sedimentary
                    || (u < controls.activity.max(0.25) && self.crust != Crust::Volcanic)
                {
                    Crust::Volcanic
                } else {
                    Crust::Sedimentary
                }
            }
            Corridor::Fault | Corridor::Margin => match self.crust {
                Crust::Shield => {
                    if u < 0.42 {
                        Crust::Metamorphic
                    } else if u < 0.42 + 0.38 * controls.activity {
                        Crust::Volcanic
                    } else {
                        Crust::Sedimentary
                    }
                }
                Crust::Sedimentary => {
                    if u < 0.45 {
                        Crust::Metamorphic
                    } else if u < 0.45 + 0.35 * controls.activity {
                        Crust::Volcanic
                    } else {
                        Crust::Shield
                    }
                }
                Crust::Metamorphic => {
                    if u < 0.48 {
                        Crust::Sedimentary
                    } else if u < 0.48 + 0.34 * controls.activity {
                        Crust::Volcanic
                    } else {
                        Crust::Shield
                    }
                }
                Crust::Volcanic => {
                    if u < 0.62 {
                        Crust::Sedimentary
                    } else {
                        Crust::Metamorphic
                    }
                }
                other => other,
            },
        }
    }
}

mod crust;
mod lithology;
pub use lithology::Lithology;
mod ragged;
mod terranes;

/// Which province holds a point. Each outline is prepared once and found through an index
/// of the provinces' envelopes, so a lookup is a few indexed containment tests rather than
/// exact distances to every long ring nearby. A point no outline holds, in a gap between
/// them, takes the nearest province.
pub struct ProvinceLocator<'a> {
    envelopes: atlas_map::spatial::BoundsIndex,
    areas: Vec<std::rc::Rc<dyn atlas_map::spatial::AreaMask>>,
    nearest: Box<dyn atlas_map::spatial::SpatialIndex + 'a>,
    /// A wrapping world's west edge and width: points beyond it are brought round into it.
    wrap: Option<(f64, f64)>,
}
impl<'a> ProvinceLocator<'a> {
    pub fn new(k: &'a dyn SpatialKernel, provinces: &[Arc<Province>]) -> Result<Self, String> {
        let mut envelopes = atlas_map::spatial::BoundsIndex::default();
        let mut areas = Vec::with_capacity(provinces.len());
        for p in provinces {
            envelopes.push(k.bounds(&p.geometry)?);
            areas.push(k.prepare_area(&p.geometry)?);
        }
        let shapes: Vec<Geometry> = provinces.iter().map(|p| p.geometry.clone()).collect();
        Ok(Self {
            envelopes,
            areas,
            nearest: k.index(&shapes)?,
            wrap: None,
        })
    }
    /// Look up points of any chart of a wrapping world in its provinces, which lie in the
    /// world's own longitudes.
    pub fn wrapping(self, world: crate::scale::WorldFrame) -> Self {
        Self {
            wrap: world.width().map(|w| (world.bounds.0, w)),
            ..self
        }
    }
    /// The province whose outline holds `p`.
    pub fn containing(&self, mut p: Point) -> Result<Option<usize>, String> {
        if let Some((west, width)) = self.wrap {
            p[0] = west + (p[0] - west).rem_euclid(width);
        }
        let here = Geometry::Point {
            coordinates: Position::XY(p),
        };
        for i in self.envelopes.query(Bounds(p[0], p[1], p[0], p[1])) {
            if self.areas[i].covers(&here)? {
                return Ok(Some(i));
            }
        }
        Ok(None)
    }
    /// The province holding `p`, or the nearest where none does.
    pub fn at(&self, mut p: Point) -> Result<Option<usize>, String> {
        if let Some((west, width)) = self.wrap {
            p[0] = west + (p[0] - west).rem_euclid(width);
        }
        match self.containing(p)? {
            Some(i) => Ok(Some(i)),
            None => self.nearest.nearest(Position::XY(p)),
        }
    }
}

impl Structure {
    /// Refinement ordinarily reuses the parent's rock partition. A newly declared island
    /// introduces dry ground where that parent has only marine substrate.
    pub(crate) fn regional_islands(
        &mut self,
        k: &dyn SpatialKernel,
        land: &Continents,
        seed: u64,
        settings: &crate::geology::Settings,
    ) -> Result<(), String> {
        let mut added = vec![];
        for mass in &land.land {
            if settings
                .instructions
                .declarations
                .iter()
                .any(|d| d.outcome == crate::intent::GeographicOutcome::Island && d.id == mass.id)
            {
                crust::compose(
                    k,
                    mass,
                    seed,
                    settings.structure,
                    settings.scale,
                    &mut added,
                )?;
            }
        }
        self.adopt(k, &added, land)
    }
    pub fn world(
        kernel: &dyn SpatialKernel,
        frame: Bounds,
        land: &Continents,
        seed: u64,
        controls: StructureControls,
    ) -> Result<Self, String> {
        Self::at_scale(
            kernel,
            crate::scale::WorldFrame {
                bounds: frame,
                geography: None,
            },
            land,
            seed,
            controls,
            Default::default(),
        )
    }
    pub fn at_scale(
        kernel: &dyn SpatialKernel,
        world: crate::scale::WorldFrame,
        land: &Continents,
        seed: u64,
        controls: StructureControls,
        scale: crate::scale::Scale,
    ) -> Result<Self, String> {
        if !controls.orientation.is_finite()
            || !(0.05..=1.).contains(&controls.spacing)
            || !(0.0..=1.).contains(&controls.diversity)
        {
            return Err("Invalid geological structure controls".into());
        }
        let mut provinces = vec![];
        for mass in &land.land {
            crust::compose(kernel, mass, seed, controls, scale, &mut provinces)?;
        }
        let belts = tectonics::compose(kernel, world, land, &mut provinces, seed, controls)?;
        Ok(Self { provinces, belts })
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Refinement needs the child's frame, outline, land, seed, structure controls, sampling scale and ScaleContext; none derives from another"
    )]
    pub fn region(
        &self,
        kernel: &dyn SpatialKernel,
        bounds: Bounds,
        boundary: Option<&crate::spatial::Boundary>,
        land: &Continents,
        seed: u64,
        controls: StructureControls,
        sampling: crate::scale::Scale,
        ctx: crate::scale::ScaleContext,
    ) -> Result<Self, String> {
        let mut marine_provinces: Vec<Arc<Province>> = vec![];
        let mut continental: Vec<Province> = vec![];
        let belts = self
            .belts
            .iter()
            .filter(|b| crate::spatial::intersects(b.support(), bounds))
            .cloned()
            .collect();
        let pad = span(bounds) * 0.12;
        let marine_box = Bounds(
            bounds.0 - pad,
            bounds.1 - pad,
            bounds.2 + pad,
            bounds.3 + pad,
        );
        let land_union = if land.land.is_empty() {
            None
        } else {
            kernel.union_all(
                &land
                    .land
                    .iter()
                    .map(|m| m.geometry.clone())
                    .collect::<Vec<_>>(),
            )?
        };
        for p in self.provinces.iter().filter(|p| p.crust.item().marine) {
            if !crate::spatial::intersects(kernel.bounds(&p.geometry)?, marine_box) {
                continue;
            }
            let Some(mut clipped) = kernel
                .clip_by_rect(&p.geometry, marine_box)?
                .and_then(polygon)
            else {
                continue;
            };
            if let Some(ref dry) = land_union {
                let Some(sea_only) = kernel
                    .overlay(&clipped, dry, Overlay::Difference)?
                    .and_then(polygon)
                else {
                    continue;
                };
                clipped = sea_only;
            }
            if kernel.area(&clipped)? <= 0. {
                continue;
            }
            let mut mp = (**p).clone();
            mp.center = xy(kernel.interior_position(&clipped)?);
            mp.geometry = clipped;
            marine_provinces.push(Arc::new(mp));
        }
        let Some(dry_union) = land_union else {
            return Ok(Self {
                provinces: marine_provinces,
                belts,
            });
        };
        let domain = if let Some(b) = boundary {
            let Some(area) = kernel
                .overlay(&dry_union, &b.geometry, Overlay::Intersection)?
                .and_then(polygon)
            else {
                return Ok(Self {
                    provinces: marine_provinces,
                    belts,
                });
            };
            area
        } else if let Some(area) = kernel.clip_by_rect(&dry_union, bounds)?.and_then(polygon) {
            area
        } else {
            return Ok(Self {
                provinces: marine_provinces,
                belts,
            });
        };

        let (max_splits, min_host_km2) = match ctx.band {
            crate::scale::ScaleBand::Country => (2usize, ctx.least_region_km2 * 6.),
            crate::scale::ScaleBand::Province => (1usize, ctx.least_region_km2 * 10.),
            _ => (0usize, f64::INFINITY),
        };
        let detail_m = if ctx.adaptive > 1 { ctx.finest_m } else { 0. };

        for province in self.provinces.iter().filter(|p| !p.crust.item().marine) {
            if province.pinned {
                continental.push((**province).clone());
                continue;
            }
            let Some(shape) = kernel
                .clip_by_rect(&province.geometry, bounds)?
                .and_then(polygon)
            else {
                continue;
            };
            if kernel.area(&shape)? <= 0. {
                continue;
            }
            let Some(shape) = kernel
                .overlay(&shape, &domain, Overlay::Intersection)?
                .and_then(polygon)
            else {
                continue;
            };
            let host_area_km2 = kernel.area(&shape)? / 1e6;
            if host_area_km2 <= 0. {
                continue;
            }
            let mut p = (**province).clone();
            p.geometry = shape;
            p.center = xy(kernel.interior_position(&p.geometry)?);
            p.corridors = clip_corridors(&p.corridors, bounds);

            let setting = p
                .corridors
                .edges
                .first()
                .map_or(Corridor::Fault, |e| e.attribute);

            if max_splits > 0 && host_area_km2 >= min_host_km2 && controls.diversity > 0. {
                let splits = if max_splits > 1 && host_area_km2 >= min_host_km2 * 2.5 {
                    2
                } else {
                    1
                };
                for split_idx in 0..splits {
                    let cur_area_km2 = kernel.area(&p.geometry)? / 1e6;
                    if cur_area_km2 < min_host_km2 {
                        break;
                    }
                    let seed_center = if split_idx == 0 {
                        p.center
                    } else {
                        xy(kernel.interior_position(&p.geometry)?)
                    };
                    let room = match boundary {
                        Some(b) => b.inside_distance(seed_center)?,
                        None => crate::spatial::edge_distance(bounds, seed_center),
                    };
                    let host_span = (cur_area_km2 * 1e6).sqrt();
                    let length = span(bounds)
                        .min(room.max(host_span * 0.25))
                        .min(p.length)
                        .min(host_span * 0.95)
                        * controls.spacing.sqrt();
                    if length <= ctx.spacing_m * 2. {
                        continue;
                    }
                    let local_draw = Chance::for_seed(seed, "regional contact")
                        .about(&p.id.to_bytes())
                        .nth(split_idx);
                    let local_bearing = p.bearing
                        + controls.orientation
                        + local_draw.signed([0., split_idx as f64]) * 0.65;
                    let local_id = Id::v5(
                        p.id,
                        &serde_json::to_vec(&(bounds, seed, sampling.level, split_idx))
                            .map_err(|e| e.to_string())?,
                    );
                    let root = Node {
                        id: Id::v5(local_id, b"contact"),
                        position: seed_center,
                    };
                    let mask = kernel.prepare_area(&p.geometry)?;
                    let corridors = crust::crustal_trace(
                        &*mask,
                        root,
                        local_bearing,
                        length * (0.55 + controls.activity) / 12.,
                        local_draw,
                        setting,
                    )?;
                    let reach = ragged::Reach {
                        base: length * 0.14,
                        spread: 0.6,
                        detail_m,
                        chance: local_draw.nth(9),
                    };
                    if let Some((geometry, remainder)) =
                        ragged::split_about(kernel, &p.geometry, &corridors, reach)?
                    {
                        let sub_area = kernel.area(&geometry)?;
                        let rem_area = kernel.area(&remainder)?;
                        if sub_area > 0. && rem_area > 0. {
                            let center = xy(kernel.interior_position(&geometry)?);
                            let crust = p.terrane_crust(setting, controls, local_draw);
                            continental.push(Province {
                                pinned: false,
                                id: local_id,
                                parent: p.id,
                                geometry,
                                center,
                                crust,
                                bearing: local_bearing,
                                length,
                                corridors,
                            });
                            p.geometry = remainder;
                            p.center = xy(kernel.interior_position(&p.geometry)?);
                        }
                    }
                }
            }
            continental.push(p);
        }

        // Cover refined headlands and new procedural coastal islands so no dry land
        // falls back to a marine province.
        cover_uncovered_land(kernel, &domain, &mut continental, seed, controls, ctx)?;

        let mut provinces = marine_provinces;
        provinces.extend(continental.into_iter().map(Arc::new));
        Ok(Self { provinces, belts })
    }
    pub fn adopt(
        &mut self,
        k: &dyn SpatialKernel,
        pins: &[Arc<Province>],
        land: &Continents,
    ) -> Result<(), String> {
        if pins.is_empty() {
            return Ok(());
        }
        let shapes = land
            .land
            .iter()
            .map(|m| m.geometry.clone())
            .collect::<Vec<_>>();
        let domain = if shapes.is_empty() {
            None
        } else {
            k.union_all(&shapes)?
        };
        for pin in pins {
            let fits = match (&domain, pin.crust.item().marine) {
                (None, marine) => marine,
                (Some(land), true) => k
                    .overlay(&pin.geometry, land, Overlay::Intersection)?
                    .and_then(polygon)
                    .is_none(),
                (Some(land), false) => {
                    atlas_map::regions::contains_outline(land, &pin.geometry, k)?
                }
            };
            if !fits {
                return Err("A pinned geological province crosses its required shoreline".into());
            }
            let mut next = vec![];
            for p in &self.provinces {
                if p.id == pin.id {
                    continue;
                }
                if !k.relation(
                    &p.geometry,
                    &pin.geometry,
                    atlas_map::spatial::Predicate::Intersects,
                )? {
                    next.push(p.clone());
                    continue;
                }
                let Some(geometry) = k
                    .overlay(&p.geometry, &pin.geometry, Overlay::Difference)?
                    .and_then(atlas_map::regions::polygon)
                else {
                    continue;
                };
                let mut other = (**p).clone();
                if !k.covers_points(&geometry, &[Position::XY(p.center)])?[0] {
                    other.center = xy(k.interior_position(&geometry)?);
                }
                other.geometry = geometry;
                next.push(Arc::new(other));
            }
            next.push(pin.clone());
            self.provinces = next;
        }
        Ok(())
    }
}

fn clip_corridors(graph: &Graph<Corridor>, bounds: Bounds) -> Graph<Corridor> {
    let mut out = Graph::default();
    for e in &graph.edges {
        let a = graph.nodes[&e.from];
        let b = graph.nodes[&e.to];
        let seg = Bounds(
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[0].max(b[0]),
            a[1].max(b[1]),
        );
        if crate::spatial::intersects(seg, bounds) {
            out.connect(
                Node {
                    id: e.from,
                    position: a,
                },
                Node {
                    id: e.to,
                    position: b,
                },
                e.attribute,
            );
        }
    }
    out
}

fn cover_uncovered_land(
    kernel: &dyn SpatialKernel,
    domain: &Geometry,
    continental: &mut Vec<Province>,
    seed: u64,
    controls: StructureControls,
    ctx: crate::scale::ScaleContext,
) -> Result<(), String> {
    let uncovered = if continental.is_empty() {
        Some(domain.clone())
    } else {
        let existing: Vec<Geometry> = continental.iter().map(|p| p.geometry.clone()).collect();
        match kernel.union_all(&existing)? {
            Some(covered) => kernel
                .overlay(domain, &covered, Overlay::Difference)?
                .and_then(polygon),
            None => Some(domain.clone()),
        }
    };
    let Some(uncovered) = uncovered else {
        return Ok(());
    };
    let pieces = atlas_map::regions::parts(&uncovered);
    let mut additions: Vec<Vec<Geometry>> = vec![vec![]; continental.len()];
    let mut new_island_provinces: Vec<Province> = vec![];
    for (pi, part) in pieces.into_iter().enumerate() {
        let area = kernel.area(&part)?;
        if area <= 0. {
            continue;
        }
        let center = xy(kernel.interior_position(&part)?);
        let nearest = continental
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let da = (a.center[0] - center[0]).hypot(a.center[1] - center[1]);
                let db = (b.center[0] - center[0]).hypot(b.center[1] - center[1]);
                da.total_cmp(&db)
            })
            .map(|(i, _)| i);
        let detached = nearest.is_none_or(|ni| {
            kernel
                .distance(&part, &continental[ni].geometry)
                .unwrap_or(0.)
                > ctx.spacing_m * 0.5
        });
        let area_km2 = area / 1e6;
        if detached && (area_km2 >= ctx.least_region_km2 * 0.25 || nearest.is_none()) {
            let draw = Chance::for_seed(seed, "regional island province").nth(pi as i32);
            let crust = if draw.unit([1., 0.]) < controls.activity * 0.6 {
                Crust::Volcanic
            } else if draw.unit([2., 0.]) < 0.5 {
                Crust::Metamorphic
            } else {
                Crust::Sedimentary
            };
            let id = Id::v5(
                Id::from_name("regional island province"),
                &[
                    seed.to_le_bytes().as_slice(),
                    &center[0].to_le_bytes(),
                    &center[1].to_le_bytes(),
                ]
                .concat(),
            );
            new_island_provinces.push(Province {
                pinned: false,
                id,
                parent: nearest.map_or(Id::NIL, |ni| continental[ni].id),
                geometry: part,
                center,
                crust,
                bearing: draw.angle([3., 0.]),
                length: area.sqrt().max(ctx.spacing_m),
                corridors: Graph::default(),
            });
        } else if let Some(ni) = nearest {
            additions[ni].push(part);
        }
    }
    for (ni, extra) in additions.into_iter().enumerate() {
        if extra.is_empty() {
            continue;
        }
        let mut shapes = Vec::with_capacity(extra.len() + 1);
        shapes.push(continental[ni].geometry.clone());
        shapes.extend(extra);
        if let Some(merged) = kernel.union_all(&shapes)?.and_then(polygon) {
            continental[ni].geometry = merged;
        }
    }
    continental.extend(new_island_provinces);
    Ok(())
}

#[cfg(test)]
mod regional_tests {
    use super::*;
    use crate::continents::{LandOrigin, Landmass};
    use crate::scale::{Quality, Scale, ScaleContext};
    use atlas_map::regions::rectangle;
    use atlas_spatial::geometry::NativeGeos;

    #[test]
    fn regional_structure_splits_with_contrasting_crust_covers_headlands_and_clips_marine() {
        let k = NativeGeos::new(0.01).unwrap();
        let frame = Bounds(0., 0., 900_000., 900_000.);
        let parent_land_poly = rectangle(Bounds(80_000., 80_000., 560_000., 820_000.));
        let marine_poly = rectangle(Bounds(560_000., 80_000., 860_000., 820_000.));
        // Refined land adds a protruding headland into the marine strip plus a detached coastal island.
        let headland = rectangle(Bounds(540_000., 360_000., 660_000., 520_000.));
        let refined_main = k
            .overlay(&parent_land_poly, &headland, Overlay::Union)
            .unwrap()
            .unwrap();
        let island = rectangle(Bounds(720_000., 400_000., 770_000., 450_000.));
        let refined_land = Continents {
            land: vec![
                Arc::new(Landmass {
                    id: Id::from_name("main"),
                    origin: LandOrigin::default(),
                    geometry: refined_main,
                    pinned: false,
                    reaches: Vec::new(),
                }),
                Arc::new(Landmass {
                    id: Id::from_name("skerry"),
                    origin: LandOrigin::default(),
                    geometry: island,
                    pinned: false,
                    reaches: Vec::new(),
                }),
            ],
            ..Default::default()
        };
        let parent_structure = Structure {
            provinces: vec![
                Arc::new(Province {
                    pinned: false,
                    id: Id::from_name("host"),
                    parent: Id::from_name("main"),
                    geometry: parent_land_poly,
                    center: [320_000., 450_000.],
                    crust: Crust::Sedimentary,
                    bearing: 0.3,
                    length: 400_000.,
                    corridors: Graph::default(),
                }),
                Arc::new(Province {
                    pinned: false,
                    id: Id::from_name("shelf"),
                    parent: Id::NIL,
                    geometry: marine_poly,
                    center: [710_000., 450_000.],
                    crust: Crust::ShelfSediment,
                    bearing: 0.,
                    length: 300_000.,
                    corridors: Graph::default(),
                }),
            ],
            belts: vec![],
        };
        let scale = Scale {
            quality: Quality::Standard,
            level: 1,
            adaptive: None,
        };
        let ctx = ScaleContext::of(frame, scale, None, true, Some(20_000.));
        let controls = StructureControls {
            activity: 0.75,
            diversity: 0.8,
            ..StructureControls::default()
        };
        let refined = parent_structure
            .region(&k, frame, None, &refined_land, 42, controls, scale, ctx)
            .unwrap();
        let cont: Vec<_> = refined
            .provinces
            .iter()
            .filter(|p| !p.crust.item().marine)
            .collect();
        let marine: Vec<_> = refined
            .provinces
            .iter()
            .filter(|p| p.crust.item().marine)
            .collect();
        assert!(
            cont.len() >= 3,
            "expected split sub-provinces + detached island province, got {}",
            cont.len()
        );
        assert!(
            cont.iter().any(|p| p.crust != Crust::Sedimentary),
            "expected contrasting crust on regional sub-provinces, got {:?}",
            cont.iter().map(|p| p.crust).collect::<Vec<_>>()
        );
        // Check that headland tip and detached island are covered by continental provinces
        // and excluded from marine provinces.
        let locator = ProvinceLocator::new(&k, &refined.provinces).unwrap();
        for pt in [[620_000., 440_000.], [745_000., 425_000.]] {
            let idx = locator.at(pt).unwrap().expect("point must be covered");
            assert!(
                !refined.provinces[idx].crust.item().marine,
                "refined land point {pt:?} must have continental crust, got {:?}",
                refined.provinces[idx].crust
            );
            for mp in &marine {
                let p_geom = Geometry::Point {
                    coordinates: Position::XY(pt),
                };
                assert!(
                    !k.prepare_area(&mp.geometry)
                        .unwrap()
                        .covers(&p_geom)
                        .unwrap(),
                    "marine province must not cover refined headland/island {pt:?}"
                );
            }
        }
    }
}
