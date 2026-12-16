use super::*;
use crate::{
    continents::{lobe, LandOrigin, Landmass},
    elevation::HeightAnchor,
    geology::{Geology, Product, Stage},
    landforms::{Form, Shape},
    spatial::Graph,
    structure::{Corridor, Crust, Province},
};
use atlas_map::spatial::{Overlay, Predicate};
use std::sync::Arc;
use ProcessId::{GeologicalProvinces, LandformDefinitions, LandmassTopology};

impl Product {
    pub fn feature_geometry(&self, id: Id) -> Option<Geometry> {
        match self {
            Self::Geography(value) => match value.as_ref() {
                crate::geography::Outcome::Drainage(water) => water.feature_geometry(id),
                _ => None,
            },
            Self::Land(v) => v
                .land
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.geometry.clone()),
            Self::Rock(v) => v
                .provinces
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.geometry.clone()),
            Self::Forms(v) => v.forms.iter().find(|f| f.id == id).map(|f| f.geometry()),
            Self::Height(v) => v
                .grades
                .iter()
                .find(|a| a.id == id)
                .map(|a| a.outline.clone())
                .or_else(|| {
                    v.anchors
                        .iter()
                        .find(|a| a.id == id)
                        .map(|a| Geometry::Point {
                            coordinates: Position::XY(a.point),
                        })
                }),
        }
    }
}
impl Stage<'_> {
    pub(crate) fn realize_declarations(
        &self,
        k: &dyn SpatialKernel,
        upstream: &Geology,
        product: &mut Product,
        owner: crate::processes::ProcessId,
        seed: u64,
    ) -> Result<std::collections::BTreeMap<Id, String>, String> {
        let instructions = &self.settings.instructions;
        let inherited = instructions.inherited.iter().filter(|d| {
            instructions.forms.iter().any(|f| f.id == d.id)
                || self
                    .parent
                    .and_then(|g| g.revision(owner))
                    .is_some_and(|r| {
                        r.origin.notices.contains_key(&d.id)
                            && r.value.feature_geometry(d.id).is_none()
                    })
        });
        let mut notices = std::collections::BTreeMap::new();
        let mut waiting: Vec<_> = inherited
            .chain(&instructions.declarations)
            .filter(|d| d.outcome.owner() == owner)
            .collect();
        if waiting.is_empty() {
            return Ok(notices);
        }
        let context = Realization {
            stage: self,
            k,
            upstream,
            footprint: self.footprint.map(atlas_map::regions::as_geometry),
        };
        while !waiting.is_empty() {
            let next = waiting.iter().position(|d| {
                d.references()
                    .iter()
                    .all(|id| !waiting.iter().any(|other| other.id == *id))
            });
            let d = waiting
                .remove(next.ok_or("Geography instructions refer to each other in a cycle")?);
            if let Some(reason) = context.realize(product, d, seed)? {
                notices.insert(d.id, reason);
            }
        }
        Ok(notices)
    }
}
struct Realization<'a, 'b> {
    stage: &'a Stage<'b>,
    k: &'a dyn SpatialKernel,
    upstream: &'a Geology,
    footprint: Option<Geometry>,
}
impl Realization<'_, '_> {
    fn realize(
        &self,
        product: &mut Product,
        d: &GeographicIntent,
        seed: u64,
    ) -> Result<Option<String>, String> {
        let k = self.k;
        let upstream = self.upstream;
        let owner = d.outcome.owner();
        d.validate()?;
        if apply_bound_height(product, d)? {
            return Ok(None);
        }
        let geometry = |id| {
            product.feature_geometry(id).or_else(|| {
                [LandmassTopology, GeologicalProvinces, LandformDefinitions]
                    .into_iter()
                    .take_while(|&key| key != owner)
                    .find_map(|key| upstream.revision(key)?.value.feature_geometry(id))
            })
        };
        let references: std::collections::BTreeMap<_, _> = d
            .references()
            .into_iter()
            .filter_map(|id| geometry(id).map(|shape| (id, shape)))
            .collect();
        if references.len() != d.references().len() {
            // A reference can precede its declaration. Both are reconsidered when its owner changes.
            return Ok(Some("Waiting for referenced geography".into()));
        }
        if let Some(shape) = product.feature_geometry(d.id) {
            let props_ok = match &*product {
                Product::Forms(v) => v
                    .forms
                    .iter()
                    .find(|f| f.id == d.id)
                    .is_some_and(|f| d.height.is_none_or(|h| (f.height - h).abs() < 0.001)),
                _ => true,
            };
            if !props_ok || !retained_placement(k, &shape, &d.placement, &references)? {
                let reason = "The requested location or height conflicts with the kept feature";
                if d.required {
                    return Err(format!("{}: {reason}", d.name));
                }
                return Ok(Some(reason.into()));
            }
            return Ok(None);
        }
        self.place(product, d, seed, references)
    }
    fn place(
        &self,
        product: &mut Product,
        d: &GeographicIntent,
        seed: u64,
        references: std::collections::BTreeMap<Id, Geometry>,
    ) -> Result<Option<String>, String> {
        let k = self.k;
        let owner = d.outcome.owner();
        let site_draw = Chance::named(self.stage.settings.seed, "authored placement")
            .about(&d.id.to_bytes())
            .nth(d.placement_roll as i32);
        let detail = Chance::for_seed(seed, "authored geography").about(&d.id.to_bytes());
        let coast = match &*product {
            Product::Land(v) => v.index(k)?,
            _ => self.upstream.land()?.index(k)?,
        };
        let mut reason = format!(
            "No compatible {} site found within the search",
            if owner == LandmassTopology {
                "open-water"
            } else {
                "land"
            }
        );
        let mut attempt = |d: &GeographicIntent| {
            locate(
                k,
                (self.stage.frame, self.footprint.as_ref()),
                d,
                site_draw,
                |id| references.get(&id).cloned(),
                |p| {
                    let shore = coast.distance(p)?;
                    let open_water = owner == LandmassTopology;
                    if (open_water && shore >= -d.reach * 1.6) || (!open_water && shore <= 0.) {
                        return Ok(false);
                    }
                    let mut next = product.clone();
                    match self.construct(&mut next, d, p, detail) {
                        Ok(()) => {
                            if let Placement::Inside { feature } = d.placement {
                                let geometry = next
                                    .feature_geometry(d.id)
                                    .ok_or("Missing realized geography")?;
                                if !k.relation(
                                    &references[&feature],
                                    &geometry,
                                    Predicate::Covers,
                                )? {
                                    reason="The requested feature does not fit inside its reference at this reach".into();
                                    return Ok(false);
                                }
                            }
                            *product = next;
                            Ok(true)
                        }
                        Err(message) => {
                            reason = message;
                            Ok(false)
                        }
                    }
                },
            )
        };
        if attempt(d)?.is_some() {
            return Ok(None);
        }
        if d.prefer_location && !matches!(d.placement, Placement::Anywhere) {
            let fallback = GeographicIntent {
                placement: Placement::Anywhere,
                ..d.clone()
            };
            if attempt(&fallback)?.is_some() {
                return Ok(Some(
                    "Placed elsewhere; preferred location unavailable".into(),
                ));
            }
        }
        if d.required {
            return Err(format!("{}: {reason}", d.name));
        }
        Ok(Some(reason))
    }

    fn construct(
        &self,
        product: &mut Product,
        d: &GeographicIntent,
        center: Point,
        draw: Chance,
    ) -> Result<(), String> {
        let k = self.k;
        let g = self.upstream;
        let seed = draw.seed() as u32 as u64;
        let reach = d.reach;
        let course = match &d.placement {
            Placement::Along { course } => Some(course.as_slice()),
            _ => None,
        };
        let bearing = course.map_or_else(
            || draw.angle([0., 0.]),
            |points| {
                let end = points[points.len() - 1];
                (end[1] - points[0][1]).atan2(end[0] - points[0][0])
            },
        );
        let point = Geometry::Point {
            coordinates: Position::XY(center),
        };
        let domain = self
            .footprint
            .clone()
            .unwrap_or_else(|| atlas_map::regions::rectangle(self.stage.frame));
        let patch = lobe(
            center,
            [reach, reach * draw.between([1., 0.], [0.55, 0.9])],
            bearing,
            seed,
            self.stage.settings.coasts.roughness,
        );
        match product {
            Product::Land(v) => self.add_island(v, d, patch, &domain, center)?,
            Product::Rock(_) | Product::Forms(_) => {
                let rock = match &*product {
                    Product::Rock(rock) => rock.as_ref(),
                    _ => g.rock()?.as_ref(),
                };
                let province = rock
                    .provinces
                    .iter()
                    .find(|p| {
                        !p.crust.properties().marine
                            && k.relation(&p.geometry, &point, Predicate::Covers)
                                .unwrap_or(false)
                    })
                    .ok_or("No dry rock province supports this site")?;
                let path = course.map(|points| rough_course(points, reach, draw));
                let envelope = match (&d.placement, &path, product as &Product) {
                    (Placement::Within { outline }, _, Product::Rock(_)) => {
                        outline_geometry(outline)
                    }
                    (_, Some(path), _) => k
                        .buffer(&trace(path), reach * 0.32)?
                        .ok_or("The course has no width")?,
                    _ => patch,
                };
                let dry = g
                    .land()?
                    .land
                    .iter()
                    .find(|m| {
                        k.relation(&m.geometry, &point, Predicate::Covers)
                            .unwrap_or(false)
                    })
                    .ok_or("This arrangement needs land")?;
                let bounded = k
                    .overlay(&envelope, &domain, Overlay::Intersection)?
                    .ok_or("Outside the map")?;
                let geometry = k
                    .overlay(&bounded, &dry.geometry, Overlay::Intersection)?
                    .and_then(atlas_map::regions::polygon)
                    .ok_or("No land inside the requested area")?;
                let mut setting = Province {
                    id: d.id,
                    parent: province.id,
                    geometry,
                    center,
                    crust: province.crust,
                    bearing,
                    length: reach,
                    corridors: Graph::default(),
                    pinned: false,
                };
                if let Some(path) = path {
                    if !k.relation(&setting.geometry, &trace(&path), Predicate::Covers)? {
                        return Err("The sketched course leaves its dry land support".into());
                    }
                    setting.corridors = Graph::drawn(d.id, &path, Corridor::Fault)?;
                }
                match product {
                    Product::Rock(rock) => {
                        setting.crust = if d.outcome == GeographicOutcome::Shield {
                            Crust::Shield
                        } else {
                            Crust::Volcanic
                        };
                        self.check_province(&setting, rock)?;
                        Arc::make_mut(rock).adopt(k, &[Arc::new(setting)], g.land()?)?;
                    }
                    Product::Forms(forms) => {
                        let kind = match d.outcome {
                            GeographicOutcome::Range => Shape::Range,
                            GeographicOutcome::Valley => Shape::Valley,
                            _ => Shape::Plateau,
                        };
                        let mut f = Form::declared(
                            k,
                            &setting,
                            seed,
                            self.stage.settings.landforms,
                            kind,
                            d.id,
                        )?;
                        if let Some(h) = d.height {
                            f.height = h;
                        }
                        Arc::make_mut(forms).forms.push(Arc::new(f));
                    }
                    _ => unreachable!(),
                }
            }
            Product::Height(t) => {
                self.grade_ground(t, d, center, draw, &domain)?;
            }
            Product::Geography(_) => {
                return Err("Geology instruction addressed to a later stage".into())
            }
        }
        Ok(())
    }
    fn check_province(
        &self,
        setting: &Province,
        rock: &crate::structure::Structure,
    ) -> Result<(), String> {
        let instructions = &self.stage.settings.instructions;
        for p in &rock.provinces {
            let protected = p.pinned
                || instructions
                    .declarations
                    .iter()
                    .chain(&instructions.inherited)
                    .any(|d| d.id == p.id);
            if protected
                && self
                    .k
                    .intersection_areas(&setting.geometry, std::slice::from_ref(&p.geometry))?[0]
                    > 0.
            {
                return Err("The requested rock overlaps protected or declared geology".into());
            }
        }
        Ok(())
    }
    fn add_island(
        &self,
        v: &mut Arc<crate::continents::Continents>,
        d: &GeographicIntent,
        patch: Geometry,
        domain: &Geometry,
        center: Point,
    ) -> Result<(), String> {
        let k = self.k;
        let pins = &self.stage.settings.instructions;
        for province in pins
            .provinces
            .iter()
            .filter(|p| p.crust.properties().marine)
        {
            if k.relation(&patch, &province.geometry, Predicate::Intersects)? {
                return Err("The island would cover a kept marine province".into());
            }
        }
        let protected: Vec<_> = pins
            .heights
            .iter()
            .filter(|a| a.height <= 0.)
            .map(|a| a.point)
            .chain(
                pins.forms
                    .iter()
                    .filter(|f| !f.kind.supports_shore_distance(1.))
                    .map(|f| f.center),
            )
            .map(Position::XY)
            .collect();
        if !protected.is_empty() && k.covers_points(&patch, &protected)?.contains(&true) {
            return Err("The island would cover a protected marine feature".into());
        }
        if !atlas_map::regions::contains_outline(domain, &patch, k)? {
            return Err("The requested island extends past the map boundary".into());
        }
        if v.land.iter().any(|m| {
            k.relation(&m.geometry, &patch, Predicate::Intersects)
                .unwrap_or(true)
        }) {
            return Err("The island needs open water clear of existing shores".into());
        }
        Arc::make_mut(v).land.push(Arc::new(Landmass {
            id: d.id,
            origin: LandOrigin::OceanicIsland {
                track: vec![center, [center[0] + d.reach, center[1] + d.reach * 0.3]],
                radius: d.reach,
            },
            geometry: patch,
            pinned: false,
            reaches: Vec::new(),
        }));
        Ok(())
    }
    fn grade_ground(
        &self,
        t: &mut Arc<crate::elevation::Terrain>,
        d: &GeographicIntent,
        center: Point,
        draw: Chance,
        domain: &Geometry,
    ) -> Result<(), String> {
        let k = self.k;
        let reach = d.reach;
        let height = d.height.unwrap_or_else(|| match d.outcome {
            GeographicOutcome::Highland => draw.between([2., 0.], [1400., 2400.]),
            _ => draw.between([2., 0.], [80., 220.]),
        });
        if let Placement::Within { outline } = &d.placement {
            let area = k.canonical(&outline_geometry(outline))?;
            let bounded = k
                .overlay(&area, domain, Overlay::Intersection)?
                .and_then(atlas_map::regions::polygon)
                .ok_or("The marked area is outside this map")?;
            for grade in &t.grades {
                if grade.id != d.id
                    && k.intersection_areas(&bounded, std::slice::from_ref(&grade.outline))?[0] > 0.
                    && (grade.height - height).abs() > 1.
                {
                    return Err("The marked area overlaps another requested elevation".into());
                }
            }
            Arc::make_mut(t)
                .grades
                .push(crate::elevation::RegionalGrade {
                    id: d.id,
                    outline: bounded,
                    height,
                    feather: reach,
                });
            return Ok(());
        }
        if t.anchors.iter().any(|a| {
            (a.point[0] - center[0]).hypot(a.point[1] - center[1]) < reach
                && (a.height - height).abs() > 1.
        }) {
            return Err("The graded ground would alter an existing height requirement".into());
        }
        Arc::make_mut(t).anchors.push(HeightAnchor {
            id: d.id,
            point: center,
            radius: reach,
            height,
        });
        Ok(())
    }
}
fn apply_bound_height(product: &mut Product, d: &GeographicIntent) -> Result<bool, String> {
    if !matches!(d.placement, Placement::Existing { .. }) {
        return Ok(false);
    }
    let Product::Forms(forms) = product else {
        return Err("A bound height needs a landform".into());
    };
    let forms = &mut Arc::make_mut(forms).forms;
    let Some(index) = forms.iter().position(|f| f.id == d.id) else {
        return Ok(false);
    };
    let slot = &mut forms[index];
    let same_kind = matches!(
        (slot.kind, d.outcome),
        (
            Shape::Range | Shape::FoldBelt | Shape::FaultBlocks,
            GeographicOutcome::Range
        ) | (
            Shape::Plateau | Shape::LavaPlateau | Shape::Mesa,
            GeographicOutcome::Plateau
        ) | (Shape::Valley, GeographicOutcome::Valley)
    );
    if !same_kind {
        if slot.pinned {
            return Err(format!("{} conflicts with a kept landform", d.name));
        }
        forms.remove(index);
        return Ok(false);
    }
    if let Some(height) = d.height {
        if slot.pinned && (slot.height - height).abs() > 0.001 {
            return Err(format!("{} conflicts with the kept height", d.name));
        }
        Arc::make_mut(slot).height = height;
    }
    Ok(true)
}
fn rough_course(points: &[Point], reach: f64, draw: Chance) -> Vec<Point> {
    let mut path = vec![points[0]];
    for (i, pair) in points.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        let offset = draw.signed([i as f64, 1.]) * reach.min(length) * 0.18 / length;
        path.push([
            (a[0] + b[0]) * 0.5 - dy * offset,
            (a[1] + b[1]) * 0.5 + dx * offset,
        ]);
        path.push(b);
    }
    path
}
fn retained_placement(
    k: &dyn SpatialKernel,
    shape: &Geometry,
    p: &Placement,
    refs: &std::collections::BTreeMap<Id, Geometry>,
) -> Result<bool, String> {
    let point = |p| Geometry::Point {
        coordinates: Position::XY(p),
    };
    match p {
        Placement::Anywhere | Placement::Existing { .. } => Ok(true),
        Placement::At { point: p } => Ok(k.distance(shape, &point(*p))? < 0.01),
        Placement::Near { point: p, radius } => Ok(k.distance(shape, &point(*p))? <= *radius),
        Placement::Inside { feature } => k.relation(&refs[feature], shape, Predicate::Covers),
        Placement::Within { outline } => {
            k.relation(&outline_geometry(outline), shape, Predicate::Intersects)
        }
        Placement::Along { course } => Ok(k
            .covers_points(
                shape,
                &course.iter().copied().map(Position::XY).collect::<Vec<_>>(),
            )?
            .into_iter()
            .all(|b| b)),
        Placement::Between { first, second } => {
            let [a, b] = k.nearest_points(&refs[first], &refs[second])?.map(xy);
            k.relation(&trace(&[a, b]), shape, Predicate::Intersects)
        }
    }
}
fn outline_geometry(points: &[Point]) -> Geometry {
    let mut ring: Vec<_> = points.iter().copied().map(Position::XY).collect();
    if ring.first() != ring.last() {
        ring.push(ring[0]);
    }
    Geometry::Polygon {
        coordinates: vec![ring],
    }
}
