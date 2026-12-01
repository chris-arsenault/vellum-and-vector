use super::*;
pub(super) fn apply(d: &mut Draft, edit: Edit, previous_settings: &Settings) -> io::Result<()> {
    if d.settings.local.is_some() {
        let inherited = match &edit {
            Edit::Reroll { owner } => owner == LAND || owner == ROCK,
            Edit::Structure { .. } | Edit::Coast { .. } => true,
            Edit::Pin { feature } => !d
                .geology
                .forms()
                .map_err(error)?
                .forms
                .iter()
                .any(|f| f.id == *feature),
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
    let kernel = d.kernel()?;
    let s = &mut d.settings;
    match edit {
        Edit::Seed { seed } => {
            s.seed = seed;
            s.rolls = [0; 4];
        }
        Edit::Reroll { owner } => {
            let i = [LAND, ROCK, FORMS, HEIGHT]
                .iter()
                .position(|&o| o == owner)
                .ok_or_else(|| error("Unknown product"))?;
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
                province.material = if province.material.marine() {
                    atlas_generation_v2::structure::Material::OceanBasalt
                } else {
                    atlas_generation_v2::structure::Material::Volcanic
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
                .index(&kernel)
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
                (point[0] - a.point[0]).hypot(point[1] - a.point[1]) < radius.max(a.radius)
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
            .instruction(3)
            .map_err(error)?;
            let previous = &d.geology.products[HEIGHT];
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
            return Ok(());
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
                    .index(&kernel)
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
            let instructions = Stage {
                frame: d.frame,
                footprint: d.footprint.as_ref(),
                parent: d.ancestor.as_deref(),
                settings: s,
            }
            .instruction(2)
            .map_err(error)?;
            let mut candidate = d.geology.branch();
            let amendment = atlas_generation_v2::geology::FormAmendment {
                producer: "author",
                base: d.geology.products[FORMS].id,
                cause: f.id,
                instructions,
            };
            let support = amend_form(&mut candidate, f, amendment).map_err(error)?;
            d.geology.accept(candidate).map_err(error)?;
            for surface in [&mut d.surface, &mut d.published].into_iter().flatten() {
                surface.invalidate(support);
            }
            return Ok(());
        }
    }
    d.regenerate(Some(previous_settings))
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
