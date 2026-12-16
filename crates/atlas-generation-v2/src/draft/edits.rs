use super::*;
use crate::processes::ProcessId as P;
use atlas_catalogue::Closed;
pub(super) fn apply(
    d: &mut Draft,
    plan: Change,
    previous_settings: &Settings,
    planner: Planner,
) -> io::Result<()> {
    let Change {
        withdraw,
        rolls,
        controls,
        edit,
        refresh,
        ..
    } = plan;
    let Some(edit) = edit else {
        let mut geology = false;
        for owner in rolls {
            let roll = if owner.is_geology() {
                geology = true;
                &mut d.settings.rolls[owner.ordinal()]
            } else {
                &mut d.settings.processes.entry(owner).or_default().roll
            };
            *roll = roll
                .checked_add(1)
                .ok_or_else(|| error("Reroll index exhausted"))?;
        }
        if let Some((owner, controls)) = controls {
            d.settings.processes.entry(owner).or_default().controls = Some(controls);
        }
        if let Some(first) = withdraw {
            geology |= first.is_geology();
            if geology {
                d.geology.ensure_geology_loaded().map_err(error)?;
            }
            let mut candidate = d.geology.branch();
            for &owner in &P::ALL[first.ordinal()..] {
                candidate.withdraw(owner);
            }
            d.geology.accept(candidate).map_err(error)?;
        }
        return if geology {
            if withdraw.is_none() {
                d.geology.ensure_geology_loaded().map_err(error)?;
            }
            d.regenerate(
                (refresh || withdraw.is_none()).then_some(previous_settings),
                planner,
            )
        } else {
            d.update_processes(planner)
        };
    };
    if d.settings.local.is_some() {
        let inherited = match &edit {
            Edit::Structure { .. } | Edit::Coast { .. } => true,
            Edit::Pin { feature } => {
                d.geology
                    .ensure_loaded(P::LandformDefinitions)
                    .map_err(error)?;
                !d.geology
                    .forms()
                    .map_err(error)?
                    .forms
                    .iter()
                    .any(|f| f.id == *feature)
            }
            Edit::Controls(c) => {
                c.coasts != d.settings.coasts || c.structure != d.settings.structure
            }
            _ => false,
        };
        if inherited {
            return Err(error(
                "Local geology inherits coastlines and provinces from its parent",
            ));
        }
    }
    d.geology.ensure_geology_loaded().map_err(error)?;
    let kernel = planner.kernel;
    let editing_intent = matches!(edit, Edit::Declare { .. } | Edit::Forget { .. });
    let s = &mut d.settings;
    match edit {
        Edit::KeepHeight { feature, height } => {
            keep_height(d, feature, height)?;
            return redraw_instruction(d, previous_settings, planner);
        }
        Edit::Declare { instructions } => declare(d, instructions)?,
        Edit::Forget { instruction } => {
            let index = s
                .instructions
                .declarations
                .iter()
                .position(|d| d.id == instruction)
                .ok_or_else(|| error("Select an instruction on this map"))?;
            s.instructions.declarations.remove(index);
        }
        Edit::Seed { seed } => {
            s.seed = seed;
            s.rolls = [0; 4];
            for process in s.processes.values_mut() {
                process.roll = 0;
            }
        }
        Edit::Controls(controls) => controls.install(s),
        Edit::Pin { feature } => pin(d, feature, None)?,
        Edit::Structure { feature, points } => {
            let mut province = d
                .geology
                .rock()
                .map_err(error)?
                .provinces
                .iter()
                .find(|p| p.id == feature)
                .map(|p| (**p).clone())
                .ok_or_else(|| error("Select a geological province"))?;
            let positions = points
                .iter()
                .copied()
                .map(atlas_map::Position::XY)
                .collect::<Vec<_>>();
            if positions.is_empty()
                || !kernel
                    .covers_points(&province.geometry, &positions)
                    .map_err(error)?
                    .into_iter()
                    .all(|inside| inside)
            {
                return Err(error("Place the structural anchors inside this province"));
            }
            province.center = points[0];
            if points.len() == 1 {
                province.crust = if province.crust.properties().marine {
                    crate::structure::Crust::OceanBasalt
                } else {
                    crate::structure::Crust::Volcanic
                };
            } else {
                province.corridors = crate::spatial::Graph::drawn(
                    feature,
                    &points,
                    crate::structure::Corridor::Fault,
                )
                .map_err(error)?;
                province.bearing = (points[1][1] - points[0][1]).atan2(points[1][0] - points[0][0]);
            }
            province.pinned = true;
            s.instructions.provinces.retain(|p| p.id != feature);
            s.instructions.provinces.push(Arc::new(province));
        }
        Edit::Coast { feature, geometry } => {
            let shape = planner.kernel.canonical(&geometry).map_err(error)?;
            crate::continents::polygons(&shape).map_err(error)?;
            pin(d, feature, Some(shape))?;
        }
        Edit::Height {
            id,
            point,
            radius,
            height,
        } => {
            let anchor = HeightAnchor {
                id,
                point,
                radius,
                height,
            };
            anchor.validate().map_err(error)?;
            if !contains_point(d.frame, point) {
                return Err(error("Choose a point on this map"));
            }
            let terrain = d.geology.terrain().map_err(error)?;
            if terrain
                .continents
                .index_for(kernel, terrain.coordinates(), d.frame)
                .map_err(error)?
                .distance(point)
                .map_err(error)?
                .signum()
                != height.signum()
            {
                return Err(error(
                    "The height must agree with the adopted land or water at this point",
                ));
            }
            if let Some(border) = d.footprint.as_ref().filter(|_| d.parent.is_some()) {
                let room = crate::spatial::Boundary::new(kernel, border)
                    .map_err(error)?
                    .inside_distance(point)
                    .map_err(error)?;
                if room <= radius + crate::spatial::span(d.frame) * 0.1 {
                    return Err(error("The anchor reaches the inherited regional boundary"));
                }
            }
            if terrain.anchors.iter().any(|a| {
                terrain
                    .coordinates()
                    .dx(point[0] - a.point[0])
                    .hypot(point[1] - a.point[1])
                    < radius.max(a.radius)
            }) {
                return Err(error("This height edit conflicts with a pinned height"));
            }
            s.instructions.heights.push(anchor);
            let instructions = Stage {
                frame: d.frame,
                footprint: d.footprint.as_ref(),
                parent: d.ancestor.as_deref(),
                settings: s,
            }
            .instruction(P::Elevation)
            .map_err(error)?;
            let previous = &d.geology.products[P::Elevation.owner()];
            let origin = crate::stage::Origin {
                producer: "author".into(),
                instructions,
                base: Some(previous.id),
                cause: Some(anchor.id),
                change: crate::stage::Change::Local(anchor.support()),
                ..previous.origin.clone()
            };
            let mut terrain = (**terrain).clone();
            terrain.anchors.push(anchor);
            let revision = crate::stage::Revision::create(
                origin,
                crate::geology::Product::Height(Arc::new(terrain)),
            )
            .map_err(error)?;
            let mut next = d.geology.branch();
            next.install(vec![revision], |_| Ok(())).map_err(error)?;
            d.geology.accept(next).map_err(error)?;
            for surface in [&mut d.surface, &mut d.published].into_iter().flatten() {
                surface.invalidate(anchor.support());
            }
            return d.update_processes(planner);
        }
        Edit::Landform {
            points,
            feature,
            height,
            width,
        } => {
            if !height.is_finite() || height <= 0. || !width.is_finite() || width <= 0. {
                return Err(error("Landform dimensions must be finite and positive"));
            }
            let mut f = d
                .geology
                .forms()
                .map_err(error)?
                .forms
                .iter()
                .find(|f| f.id == feature)
                .map(|f| (**f).clone())
                .ok_or_else(|| error("Unknown landform"))?;
            f.height = height;
            if !points.is_empty() {
                f.redraw(&points).map_err(error)?;
                let shore = d
                    .geology
                    .land()
                    .map_err(error)?
                    .index_for(
                        kernel,
                        d.geology.terrain().map_err(error)?.coordinates(),
                        d.frame,
                    )
                    .map_err(error)?
                    .distance(f.center)
                    .map_err(error)?;
                if !f.kind.supports_shore_distance(shore) {
                    return Err(error("Choose ground compatible with this landform"));
                }
            }
            f.resize_width(width);
            f.pinned = true;
            s.instructions.forms.retain(|p| p.id != feature);
            s.instructions.forms.push(Arc::new(f.clone()));
            let edits_inherited_form = d
                .geology
                .terrain()
                .ok()
                .and_then(|t| t.captured_parent.as_ref())
                .is_some_and(|cp| cp.inherited_forms.contains(&f.id));
            if !s.instructions.declarations.is_empty()
                || !s.instructions.inherited.is_empty()
                || edits_inherited_form
            {
                return redraw_instruction(d, previous_settings, planner);
            }
            let instructions = Stage {
                frame: d.frame,
                footprint: d.footprint.as_ref(),
                parent: d.ancestor.as_deref(),
                settings: s,
            }
            .instruction(P::LandformDefinitions)
            .map_err(error)?;
            let mut candidate = d.geology.branch();
            let amendment = crate::geology::FormAmendment {
                producer: "author",
                base: d.geology.products[P::LandformDefinitions.owner()].id,
                cause: f.id,
                instructions,
            };
            let support = amend_form(&mut candidate, f, amendment).map_err(error)?;
            d.geology.accept(candidate).map_err(error)?;
            for surface in [&mut d.surface, &mut d.published].into_iter().flatten() {
                surface.invalidate(support);
            }
            return d.update_processes(planner);
        }
    }
    if editing_intent {
        return redraw_instruction(d, previous_settings, planner);
    }
    d.regenerate(Some(previous_settings), planner)
}
/// With coasts, substrate and detail seeds fixed, only changed formation supports and grades
/// contribute different heights. Keep materialized terrain outside those extents.
fn redraw_instruction(d: &mut Draft, previous: &Settings, planner: Planner) -> io::Result<()> {
    let old = d.geology.clone();
    let mut surfaces = [d.surface.take(), d.published.take()];
    d.regenerate(Some(previous), planner)?;
    if [P::LandmassTopology, P::GeologicalProvinces]
        .into_iter()
        .any(|owner| old.revision_id(owner) != d.geology.revision_id(owner))
    {
        return Ok(());
    }
    let kernel = planner.kernel;
    let periodic_width = d.geology.terrain().map_err(error)?.coordinates().width();
    let mut invalidate = |bounds: Bounds| {
        for surface in surfaces.iter_mut().flatten() {
            surface.invalidate(bounds);
            if let Some(width) = periodic_width {
                for dx in [-width, width] {
                    surface.invalidate(Bounds(bounds.0 + dx, bounds.1, bounds.2 + dx, bounds.3));
                }
            }
        }
    };
    for (from, to) in [(&old, &d.geology), (&d.geology, &old)] {
        let to_forms: BTreeMap<_, _> = to
            .forms()
            .map_err(error)?
            .forms
            .iter()
            .map(|f| (f.id, f))
            .collect();
        for f in &from.forms().map_err(error)?.forms {
            if to_forms.get(&f.id) != Some(&f) {
                invalidate(f.support());
            }
        }
        let a = from.terrain().map_err(error)?;
        let b = to.terrain().map_err(error)?;
        for anchor in &a.anchors {
            if !b.anchors.contains(anchor) {
                invalidate(anchor.support());
            }
        }
        for grade in &a.grades {
            if !b.grades.contains(grade) {
                invalidate(kernel.bounds(&grade.outline).map_err(error)?);
            }
        }
    }
    [d.surface, d.published] = surfaces;
    d.invalidate_earthworks(&old, planner.kernel)
}
pub(super) fn instructions(d: &Draft) -> Vec<Value> {
    let declarations = &d.settings.instructions;
    let geometry = |id| {
        d.geology
            .products
            .values()
            .find_map(|r| r.value.feature_geometry(id))
    };
    declarations
        .inherited
        .iter()
        .map(|i| (i, true))
        .chain(declarations.declarations.iter().map(|i| (i, false)))
        .map(|(i, inherited)| {
            let shape = geometry(i.id);
            let notice = d
                .geology
                .revision(i.outcome.owner())
                .and_then(|revision| revision.origin.notices.get(&i.id));
            let status = if let Some(reason) = notice {
                reason.as_str()
            } else if shape.is_some() {
                "satisfied"
            } else if inherited {
                "outside or unresolved in this selection"
            } else if i.references().iter().any(|id| geometry(*id).is_none()) {
                "waiting for referenced geography"
            } else {
                "no compatible site found"
            };
            json!({"instruction":i,"inherited":inherited,"status":status})
        })
        .collect()
}
fn keep_height(d: &mut Draft, feature: Id, height: f64) -> io::Result<()> {
    let s = &mut d.settings;
    use crate::intent::{GeographicOutcome, Placement};
    if s.instructions
        .inherited
        .iter()
        .any(|i| i.id == feature && i.height.is_some_and(|h| h != height))
    {
        return Err(error("Change the inherited height on its parent map"));
    }
    let f = d
        .geology
        .forms()
        .map_err(error)?
        .forms
        .iter()
        .find(|f| f.id == feature)
        .ok_or_else(|| error("Choose a landform"))?;
    if f.pinned {
        return Err(error("This shape is already kept in full"));
    }
    let outcome = match f.kind {
        crate::landforms::Shape::Range => GeographicOutcome::Range,
        crate::landforms::Shape::Plateau => GeographicOutcome::Plateau,
        crate::landforms::Shape::Valley => GeographicOutcome::Valley,
        _ => return Err(error("Choose a range, plateau or valley")),
    };
    if let Some(existing) = s
        .instructions
        .declarations
        .iter_mut()
        .find(|i| i.id == feature)
    {
        existing.height = Some(height);
        existing.validate().map_err(error)?;
    } else {
        let instruction = GeographicIntent {
            id: feature,
            name: format!("{} height", f.kind.name()),
            outcome,
            required: true,
            prefer_location: true,
            height: Some(height),
            placement: Placement::Existing { point: f.center },
            reach: f.length,
            placement_roll: 0,
        };
        instruction.validate().map_err(error)?;
        s.instructions.declarations.push(instruction);
    }
    Ok(())
}
fn declare(d: &mut Draft, instructions: Vec<GeographicIntent>) -> io::Result<()> {
    d.geology.ensure_all_loaded().map_err(error)?;
    let s = &mut d.settings;
    if instructions.is_empty() {
        return Err(error("Specify at least one instruction"));
    }
    for instruction in instructions {
        instruction.validate().map_err(error)?;
        if s.local.is_some()
            && matches!(
                instruction.outcome.owner(),
                P::LandmassTopology | P::GeologicalProvinces
            )
        {
            return Err(error(
                "This scale inherits its coasts and rock from its parent",
            ));
        }
        if s.instructions
            .inherited
            .iter()
            .any(|d| d.id == instruction.id)
        {
            return Err(error("Edit an inherited instruction on its parent map"));
        }
        if !s
            .instructions
            .declarations
            .iter()
            .any(|old| old.id == instruction.id)
            && d.geology
                .products
                .values()
                .any(|p| p.value.feature_geometry(instruction.id).is_some())
        {
            return Err(error("Use a new identity for a new geographic instruction"));
        }
        if let Some(existing) = s
            .instructions
            .declarations
            .iter_mut()
            .find(|d| d.id == instruction.id)
        {
            *existing = instruction;
        } else {
            s.instructions.declarations.push(instruction);
        }
    }
    for d in &s.instructions.declarations {
        for id in d.references() {
            if let Some(target) = s.instructions.declarations.iter().find(|i| i.id == id) {
                if target.outcome.owner() > d.outcome.owner() {
                    return Err(error(
                        "Choose a reference that is generated before this feature",
                    ));
                }
            }
        }
    }
    Ok(())
}
fn pin(d: &mut Draft, id: Id, geometry: Option<Geometry>) -> io::Result<()> {
    let pins = &mut d.settings.instructions;
    if let Some(m) = d
        .geology
        .land()
        .map_err(error)?
        .land
        .iter()
        .find(|m| m.id == id)
    {
        let mut m = (**m).clone();
        m.pinned = true;
        if let Some(shape) = geometry {
            m.geometry = shape;
            m.origin = Default::default();
        }
        pins.land.retain(|p| p.id != id);
        pins.land.push(Arc::new(m));
        return Ok(());
    }
    if geometry.is_some() {
        return Err(error("Select a landmass to redraw its coast"));
    }
    if let Some(p) = d
        .geology
        .rock()
        .map_err(error)?
        .provinces
        .iter()
        .find(|p| p.id == id)
    {
        pins.provinces.retain(|p| p.id != id);
        pins.provinces.push(Arc::new(crate::structure::Province {
            pinned: true,
            ..(**p).clone()
        }));
        return Ok(());
    }
    let mut f = d
        .geology
        .forms()
        .map_err(error)?
        .forms
        .iter()
        .find(|f| f.id == id)
        .map(|f| (**f).clone())
        .ok_or_else(|| error("Unknown feature"))?;
    f.pinned = true;
    pins.forms.retain(|p| p.id != id);
    pins.forms.push(Arc::new(f));
    Ok(())
}
