use super::*;
use atlas_catalogue::Closed;
use atlas_generation_v2::processes::ProcessId as P;
pub(super) fn apply(
    d: &mut Draft,
    edit: Edit,
    previous_settings: &Settings,
    planner: Planner,
) -> io::Result<()> {
    if d.settings.local.is_some() {
        let inherited = match &edit {
            Edit::Reroll { owner } => matches!(
                P::of(owner),
                Some(P::LandmassTopology | P::GeologicalProvinces)
            ),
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
    // Generation pauses after each stage. A change keeps the stage it changes and returns
    // every later stage to pending; running the next stage is a change of its own.
    let stages = d.stage().process_stages();
    let requested = reach_after(d, &edit).min(stages.len());
    let limit = d.stage().parent_stage_limit();
    if matches!(edit, Edit::Advance) && requested > limit {
        let missing = stages.get(limit).map_or("the next stage", |(n, _)| *n);
        return Err(error(format!(
            "Run '{missing}' on the parent map before advancing this refined map"
        )));
    }
    if matches!(edit, Edit::Rerun { .. }) && requested > limit {
        let missing = stages.get(limit).map_or("the requested stage", |(n, _)| *n);
        return Err(error(format!(
            "Run '{missing}' on the parent map before rerunning through '{missing}'"
        )));
    }
    d.settings.through = requested.min(limit);
    if matches!(edit, Edit::Advance) {
        return d.update_processes(planner);
    }
    if matches!(edit, Edit::RefreshParent) {
        return refresh_parent(d, previous_settings, planner);
    }
    if let Edit::Rerun {
        from,
        reroll,
        through,
    } = edit
    {
        return rerun_from(d, &from, reroll, through.as_deref(), planner);
    }
    d.geology.ensure_geology_loaded().map_err(error)?;
    let kernel = d.kernel()?;
    let editing_intent = matches!(edit, Edit::Declare { .. } | Edit::Forget { .. });
    let s = &mut d.settings;
    match edit {
        Edit::Advance | Edit::RefreshParent | Edit::Rerun { .. } => unreachable!("handled above"),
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
        Edit::ProcessControls { owner, controls } => {
            let owner = named_process(&owner)?;
            check_process(d, owner)?;
            if !controls.is_object() {
                return Err(error("Process settings must be an object"));
            }
            let controls = (planner.controls)(owner, controls).map_err(error)?;
            d.settings.processes.entry(owner).or_default().controls = Some(controls);
            return d.update_processes(planner);
        }
        Edit::RerollStage { stage } if resolve_stage(&stages, &stage).is_none() => {
            // The geology stage: every geology step rolls again.
            for roll in &mut s.rolls {
                *roll = roll
                    .checked_add(1)
                    .ok_or_else(|| error("Reroll index exhausted"))?;
            }
        }
        Edit::RerollStage { stage } => {
            let stage = resolve_stage(&stages, &stage).unwrap_or(stage.as_str());
            let owners: Vec<_> = d
                .stage()
                .panels(&d.geology)
                .map_err(error)?
                .into_iter()
                .filter(|p| p.stage == stage)
                .map(|p| p.owner)
                .collect();
            if owners.is_empty() {
                return Err(error("Choose a generation stage available on this map"));
            }
            for owner in owners {
                let settings = d
                    .settings
                    .processes
                    .entry(named_process(&owner)?)
                    .or_default();
                settings.roll = settings
                    .roll
                    .checked_add(1)
                    .ok_or_else(|| error("Reroll index exhausted"))?;
            }
            return d.update_processes(planner);
        }
        Edit::Reroll { owner } => {
            let owner = named_process(&owner)?;
            if !owner.is_geology() {
                check_process(d, owner)?;
                let settings = d.settings.processes.entry(owner).or_default();
                settings.roll = settings
                    .roll
                    .checked_add(1)
                    .ok_or_else(|| error("Reroll index exhausted"))?;
                return d.update_processes(planner);
            }
            let i = owner.ordinal();
            s.rolls[i] = s.rolls[i]
                .checked_add(1)
                .ok_or_else(|| error("Reroll index exhausted"))?;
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
                province.crust = if province.crust.item().marine {
                    atlas_generation_v2::structure::Crust::OceanBasalt
                } else {
                    atlas_generation_v2::structure::Crust::Volcanic
                };
            } else {
                province.corridors = atlas_generation_v2::spatial::Graph::drawn(
                    feature,
                    &points,
                    atlas_generation_v2::structure::Corridor::Fault,
                )
                .map_err(error)?;
                province.bearing = (points[1][1] - points[0][1]).atan2(points[1][0] - points[0][0]);
            }
            province.pinned = true;
            s.instructions.provinces.retain(|p| p.id != feature);
            s.instructions.provinces.push(Arc::new(province));
        }
        Edit::Coast { feature, geometry } => {
            let shape = d.kernel()?.canonical(&geometry).map_err(error)?;
            atlas_generation_v2::continents::polygons(&shape).map_err(error)?;
            pin(d, feature, Some(shape))?;
        }
        Edit::Height {
            point,
            radius,
            height,
        } => {
            let anchor = HeightAnchor {
                id: new_id(),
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
                .index_for(&kernel, terrain.coordinates(), d.frame)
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
                let room = atlas_generation_v2::spatial::Boundary::new(&kernel, border)
                    .map_err(error)?
                    .inside_distance(point)
                    .map_err(error)?;
                if room <= radius + atlas_generation_v2::spatial::span(d.frame) * 0.1 {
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
            let origin = atlas_generation_v2::stage::Origin {
                producer: "author".into(),
                instructions,
                base: Some(previous.id),
                cause: Some(anchor.id),
                change: atlas_generation_v2::stage::Change::Local(anchor.support()),
                ..previous.origin.clone()
            };
            let mut terrain = (**terrain).clone();
            terrain.anchors.push(anchor);
            let revision = atlas_generation_v2::stage::Revision::create(
                origin,
                atlas_generation_v2::geology::Product::Height(Arc::new(terrain)),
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
                        &kernel,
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
            let amendment = atlas_generation_v2::geology::FormAmendment {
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
/// How many stages after geology stay run after `edit`. Geology edits leave none; a
/// process edit keeps its own stage; running the next stage adds one.
fn stage_token_eq(a: &str, b: &str) -> bool {
    let mut ai = a
        .bytes()
        .filter(|c| !matches!(c, b'-' | b'_' | b' '))
        .map(|c| c.to_ascii_lowercase());
    let mut bi = b
        .bytes()
        .filter(|c| !matches!(c, b'-' | b'_' | b' '))
        .map(|c| c.to_ascii_lowercase());
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => continue,
            _ => return false,
        }
    }
}

fn is_geology_stage_name(name: &str) -> bool {
    stage_token_eq(name, "geology")
        || stage_token_eq(name, "continental geology")
        || stage_token_eq(name, "local geology")
}

fn resolve_stage<'a>(stages: &[(&'a str, Vec<P>)], name: &str) -> Option<&'a str> {
    stages
        .iter()
        .find(|(n, _)| *n == name || stage_token_eq(n, name))
        .map(|(n, _)| *n)
}

fn reach_after(d: &Draft, edit: &Edit) -> usize {
    let stage = d.stage();
    let stages = stage.process_stages();
    let through = d.settings.through;
    let owned = |owner: P| stage.reach_after_change(owner);
    match edit {
        Edit::Advance => through + 1,
        Edit::RefreshParent => through,
        Edit::Rerun {
            through: target, ..
        } => {
            if let Some(name) = target {
                if is_geology_stage_name(name) {
                    0
                } else {
                    resolve_stage(&stages, name)
                        .and_then(|canonical| stages.iter().position(|(n, _)| *n == canonical))
                        .map_or(through, |i| i + 1)
                }
            } else {
                through.max(stages.len())
            }
        }
        Edit::Reroll { owner } | Edit::ProcessControls { owner, .. } => {
            P::of(owner).map_or(0, owned)
        }
        Edit::RerollStage { stage: name } => resolve_stage(&stages, name)
            .and_then(|canonical| stages.iter().find(|(n, _)| *n == canonical))
            .map_or(0, |(_, owners)| owned(owners[0])),
        Edit::Declare { instructions } => instructions
            .iter()
            .map(|i| owned(i.outcome.owner()))
            .min()
            .unwrap_or(through),
        Edit::Forget { instruction } => d
            .settings
            .instructions
            .declarations
            .iter()
            .find(|i| i.id == *instruction)
            .map_or(through, |i| owned(i.outcome.owner())),
        _ => 0,
    }
}
/// The process an edit names by its owner id.
fn named_process(owner: &str) -> io::Result<P> {
    P::of(owner).ok_or_else(|| error(format!("No process named {owner}")))
}
fn check_process(d: &Draft, owner: P) -> io::Result<()> {
    if d.stage()
        .panels(&d.geology)
        .map_err(error)?
        .iter()
        .any(|p| p.owner == owner.owner())
    {
        Ok(())
    } else {
        Err(error("Choose a process generated at this map scale"))
    }
}

/// Re-run from any named stage (`geology`, `climate`, `hydrology`, `ecology`, `civilization`,
/// `urban`, `street`) or process ID (`elevation`, `street-layout`, `local-holdings`, etc.)
/// onward while keeping every earlier product container intact.
fn rerun_from(
    d: &mut Draft,
    from: &str,
    reroll: bool,
    through: Option<&str>,
    planner: Planner,
) -> io::Result<()> {
    let stages = d.stage().process_stages();
    if let Some(target) = through {
        if !is_geology_stage_name(target) && resolve_stage(&stages, target).is_none() {
            let valid: Vec<&str> = std::iter::once("geology")
                .chain(stages.iter().map(|(n, _)| *n))
                .collect();
            return Err(error(format!(
                "No stage named '{target}'. Valid stages: {}",
                valid.join(", ")
            )));
        }
    }

    // 1. Geology stage or one geology process.
    let named = P::of(from);
    if is_geology_stage_name(from) || named.is_some_and(P::is_geology) {
        let start_step = named.map_or(0, P::ordinal);
        if reroll {
            for roll in &mut d.settings.rolls[start_step..] {
                *roll = roll
                    .checked_add(1)
                    .ok_or_else(|| error("Reroll index exhausted"))?;
            }
        }
        d.geology.ensure_geology_loaded().map_err(error)?;
        let mut candidate = d.geology.branch();
        for &owner in &P::ALL[start_step..] {
            candidate.withdraw(owner);
        }
        d.geology.accept(candidate).map_err(error)?;
        return d.regenerate(None, planner);
    }

    // 2. Process stage name (case- and hyphen-insensitive) or individual process ID.
    let (start, reroll_owners): (P, Vec<P>) = if let Some(canonical) = resolve_stage(&stages, from)
    {
        let (_, stage_owners) = stages
            .iter()
            .find(|(n, _)| *n == canonical)
            .ok_or_else(|| error(format!("No processes in stage {canonical}")))?;
        let start = *stage_owners.first().ok_or_else(|| {
            error(format!(
                "Stage '{canonical}' is not active at this map scale"
            ))
        })?;
        (start, stage_owners.clone())
    } else if let Some(process) = named {
        check_process(d, process)?;
        (process, vec![process])
    } else {
        let stage_names: Vec<&str> = std::iter::once("geology")
            .chain(stages.iter().map(|(n, _)| *n))
            .collect();
        let process_names: Vec<String> = d
            .stage()
            .panels(&d.geology)
            .map_err(error)?
            .into_iter()
            .map(|p| p.owner)
            .collect();
        return Err(error(format!(
            "Unknown stage or process '{from}'. Active stages: {}. Active processes: {}",
            stage_names.join(", "),
            process_names.join(", ")
        )));
    };

    if reroll {
        for owner in reroll_owners {
            let settings = d.settings.processes.entry(owner).or_default();
            settings.roll = settings
                .roll
                .checked_add(1)
                .ok_or_else(|| error("Reroll index exhausted"))?;
        }
    }

    let mut candidate = d.geology.branch();
    for &owner in &P::ALL[start.ordinal()..] {
        candidate.withdraw(owner);
    }
    d.geology.accept(candidate).map_err(error)?;
    d.update_processes(planner)
}

/// Non-destructively refresh only the child processes whose consumed parent inputs changed
/// (or where optional parent coast/earthwork products were newly added), keeping all child
/// pins, declarations, height anchors, and process controls intact.
fn refresh_parent(d: &mut Draft, previous: &Settings, planner: Planner) -> io::Result<()> {
    let Some(ancestor) = d.ancestor.as_ref() else {
        return Err(error("This map has no parent to refresh from"));
    };
    let mut stale: std::collections::BTreeSet<P> = d.stale_parent_owners().into_iter().collect();
    if d.settings.local.is_none() {
        for opt in [P::MagicPressure, P::MagicAurora] {
            if ancestor.has_product(opt) && !d.parent_inputs.contains_key(opt.owner()) {
                stale.insert(opt);
            }
        }
    }
    for facts in P::after_geology() {
        let opt = facts.entry.key;
        if facts.earthworks
            && ancestor.has_product(opt)
            && !d.parent_inputs.contains_key(opt.owner())
        {
            stale.insert(opt);
        }
    }
    let first_affected = P::ALL.iter().copied().find(|&owner| {
        d.geology.has_product(owner)
            && parent_reads_of(owner, d.settings.local)
                .iter()
                .any(|dep| stale.contains(dep))
    });
    let Some(start) = first_affected else {
        return d.update_processes(planner);
    };
    if start.is_geology() {
        d.geology.ensure_geology_loaded().map_err(error)?;
        let mut candidate = d.geology.branch();
        for &owner in &P::ALL[start.ordinal()..] {
            candidate.withdraw(owner);
        }
        d.geology.accept(candidate).map_err(error)?;
        return d.regenerate(Some(previous), planner);
    }
    let mut candidate = d.geology.branch();
    for &owner in &P::ALL[start.ordinal()..] {
        candidate.withdraw(owner);
    }
    d.geology.accept(candidate).map_err(error)?;
    d.update_processes(planner)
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
    let kernel = d.kernel()?;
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
    d.invalidate_earthworks(&old)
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
    use atlas_generation_v2::intent::{GeographicOutcome, Placement};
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
        atlas_generation_v2::landforms::Shape::Range => GeographicOutcome::Range,
        atlas_generation_v2::landforms::Shape::Plateau => GeographicOutcome::Plateau,
        atlas_generation_v2::landforms::Shape::Valley => GeographicOutcome::Valley,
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
        pins.provinces
            .push(Arc::new(atlas_generation_v2::structure::Province {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_matching_is_case_and_separator_insensitive() {
        let stages = vec![
            ("Magic foundations", vec![P::MagicSources]),
            ("Climate", vec![P::Wind]),
            ("Hydrology", vec![P::RiversLakes]),
        ];
        assert_eq!(resolve_stage(&stages, "climate"), Some("Climate"));
        assert_eq!(resolve_stage(&stages, "CLIMATE"), Some("Climate"));
        assert_eq!(
            resolve_stage(&stages, "magic-foundations"),
            Some("Magic foundations")
        );
        assert_eq!(
            resolve_stage(&stages, "magic_foundations"),
            Some("Magic foundations")
        );
        assert!(is_geology_stage_name("geology"));
        assert!(is_geology_stage_name("Geology"));
        assert!(is_geology_stage_name("continental-geology"));
        assert!(is_geology_stage_name("Local geology"));
        assert_eq!(resolve_stage(&stages, "nonexistent"), None);
    }
}
