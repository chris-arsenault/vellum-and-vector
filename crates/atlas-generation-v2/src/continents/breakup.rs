use super::*;
use atlas_map::regions::polygon;

// Candidate cuts are scored on the intact mainland. Several compatible necks
// may survive the same ranking when the fragmentation setting is raised.
struct Cut {
    score: f64,
    axis: Geometry,
    block: Geometry,
    normal: Point,
}
fn crossing(
    k: &dyn SpatialKernel,
    shape: &Geometry,
    center: Point,
    extent: f64,
    area: f64,
    roll: Chance,
) -> Result<Option<Cut>, String> {
    let (s, c) = roll.angle([3., 0.]).sin_cos();
    let point = |u: f64, v: f64| {
        Position::xy(
            center[0] + extent * (u * c - v * s),
            center[1] + extent * (u * s + v * c),
        )
    };
    let bend = roll.noise(0.27, 3);
    let mut ring: Vec<_> = (-24..=24)
        .map(|i| {
            let u = f64::from(i) / 20.;
            point(u, 0.067 * bend.signed([u, 0.]))
        })
        .collect();
    let Some(axis) = k.clip_trace(
        &Geometry::LineString {
            coordinates: ring.clone(),
        },
        shape,
    )?
    else {
        return Ok(None);
    };
    let length = k.length(&axis)?;
    ring.extend([point(1.2, 2.), point(-1.2, 2.), ring[0]]);
    let mask = Geometry::Polygon {
        coordinates: vec![ring],
    };
    let Some(left) = k
        .overlay(shape, &mask, Overlay::Intersection)?
        .and_then(polygon)
    else {
        return Ok(None);
    };
    let share = k.area(&left)? / area;
    let balance = share.min(1. - share);
    if balance < 0.13 || length <= 0. {
        return Ok(None);
    }
    let (block, sign) = if share < 0.5 {
        (left, 1.)
    } else {
        let Some(right) = k
            .overlay(shape, &mask, Overlay::Difference)?
            .and_then(polygon)
        else {
            return Ok(None);
        };
        (right, -1.)
    };
    if polygons(&block)?.len() != 1 {
        return Ok(None);
    }
    let score = balance * area.sqrt() / length * roll.between([4., 0.], [0.78, 1.22]);
    Ok(Some(Cut {
        score,
        axis,
        block,
        normal: [-s * sign, c * sign],
    }))
}
fn shift(p: &mut Position, normal: Point, amount: f64) {
    let [x, y] = xy(*p);
    *p = Position::xy(x + normal[0] * amount, y + normal[1] * amount);
}
fn ranked_cuts(
    k: &dyn SpatialKernel,
    shape: &Geometry,
    extent: f64,
    area: f64,
    draw: Chance,
) -> Result<Vec<Cut>, String> {
    let center = xy(k.interior_position(shape)?);
    let mut candidates = vec![];
    for attempt in 0..20 {
        let roll = draw.nth(attempt);
        let site = [
            center[0] + extent * 0.29 * roll.signed([1., 0.]),
            center[1] + extent * 0.29 * roll.signed([2., 0.]),
        ];
        if let Some(cut) = crossing(k, shape, site, extent, area, roll)? {
            candidates.push(cut);
        }
    }
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    Ok(candidates)
}
pub(super) fn rift(
    k: &dyn SpatialKernel,
    shape: Geometry,
    seed: u64,
    fragmentation: f64,
) -> Result<(Geometry, LandOrigin), String> {
    let draw = Chance::for_seed(seed, "continental extension");
    let limit = (fragmentation * (1.4 + 2.2 * draw.indexed(7)) + draw.indexed(0)).floor() as usize;
    if limit == 0 {
        return Ok((shape, LandOrigin::Continental));
    }
    let b = k.bounds(&shape)?;
    let extent = (b.2 - b.0).hypot(b.3 - b.1);
    let area = k.area(&shape)?;
    let candidates = ranked_cuts(k, &shape, extent, area, draw)?;
    // A short isthmus can open at modest fragmentation. A full-width crossing
    // through a compact mainland requires much greater extension.
    let resistance = (1. - fragmentation) * draw.between([5., 1.], [0.95, 2.15]);
    let opening = extent * draw.between([2., 0.], [0.016, 0.052]);
    let mut mainland = shape;
    let mut detached = vec![];
    let mut guides = vec![];
    for cut in candidates {
        if cut.score < resistance {
            break;
        }
        if !atlas_map::regions::contains_outline(&mainland, &cut.block, k)? {
            continue;
        }
        let Some(rest) = k
            .overlay(&mainland, &cut.block, Overlay::Difference)?
            .and_then(polygon)
        else {
            continue;
        };
        if k.area(&rest)? < 0.24 * area {
            continue;
        }
        let mut coords = polygons(&cut.block)?.to_vec();
        for p in coords.iter_mut().flatten().flatten() {
            shift(p, cut.normal, opening * 2.);
        }
        let moved = Geometry::MultiPolygon {
            coordinates: coords,
        };
        if k.relation(&moved, &rest, atlas_map::spatial::Predicate::Intersects)? {
            continue;
        }
        let mut paths = crate::spatial::trace_paths(&cut.axis);
        if paths.is_empty() {
            continue;
        }
        for p in paths.iter_mut().flatten() {
            shift(p, cut.normal, opening);
        }
        mainland = rest;
        detached.push(moved);
        guides.extend(paths);
        if detached.len() == limit {
            break;
        }
    }
    if detached.is_empty() {
        return Ok((mainland, LandOrigin::Continental));
    }
    detached.push(mainland);
    Ok((
        k.union_all(&detached)?.ok_or("Empty rift blocks")?,
        LandOrigin::Rifted {
            axis: Geometry::MultiLineString {
                coordinates: guides,
            },
            half_opening: opening,
        },
    ))
}

pub(super) fn embayment(
    k: &dyn SpatialKernel,
    shape: &Geometry,
    seed: u64,
    fragmentation: f64,
) -> Result<Geometry, String> {
    let roll = Chance::for_seed(seed, "marine depression");
    if roll.indexed(0) > 0.28 + 0.65 * fragmentation {
        return Ok(shape.clone());
    }
    let center = xy(k.interior_position(shape)?);
    let shore = k.boundary(shape)?.ok_or("Missing shore")?;
    let radius = k.distance(
        &shore,
        &Geometry::Point {
            coordinates: Position::XY(center),
        },
    )?;
    if radius <= 0. {
        return Ok(shape.clone());
    }
    let enclosed = roll.indexed(1) < 0.59;
    let mut axis = crate::chance::Walker {
        point: center,
        heading: roll.angle([2., 0.]),
    };
    let mut pieces = vec![];
    for j in 0..6 {
        let r = roll.nth(j);
        let width = radius * r.between([3., 0.], [0.13, 0.26]);
        pieces.push(lobe(
            axis.point,
            [width * 1.65, width],
            axis.heading,
            seed.wrapping_add(j as u64),
            0.37,
        ));
        axis.advance(
            0.32 * r.signed([4., 0.]),
            radius * if enclosed { 0.095 } else { 0.31 },
        );
    }
    let depression = k.union_all(&pieces)?.ok_or("Missing marine depression")?;
    Ok(k.overlay(shape, &depression, Overlay::Difference)?
        .and_then(polygon)
        .unwrap_or_else(|| shape.clone()))
}

pub(super) fn islands(
    k: &dyn SpatialKernel,
    coord: WorldFrame,
    seed: u64,
    c: &CoastControls,
    world: &mut Continents,
    channel: Option<&Geometry>,
) -> Result<(), String> {
    if world.land.is_empty() {
        return Ok(());
    }
    let draw = Chance::for_seed(seed, "offshore island systems");
    let frame = coord.bounds;
    let coast = match coord.width() {
        Some(w) => world
            .in_chart(
                k,
                Bounds(frame.0 - w / 2., frame.1, frame.2 + w / 2., frame.3),
                w,
                true,
            )?
            .index(k)?,
        None => world.index(k)?,
    };
    let mut groups = vec![];
    let sites = Islands {
        coord,
        k,
        frame,
        seed,
        c,
        coast: &coast,
        draw,
    };
    sites.shelf_chains(world, &mut groups)?;
    sites.ocean_tracks(&mut groups)?;
    // Keep shelf chains of adjacent landmasses spatially disjoint.
    let mut occupied = k.union_all(
        &world
            .land
            .iter()
            .flat_map(|m| coord.copies(&m.geometry))
            .collect::<Vec<_>>(),
    )?;
    if let Some(channel) = channel {
        occupied = match occupied {
            Some(g) => k.union_all(&[g, channel.clone()])?,
            None => Some(channel.clone()),
        };
    }
    for mut m in groups {
        if let Some(prior) = &occupied {
            let Some(g) = k
                .overlay(&m.geometry, prior, Overlay::Difference)?
                .and_then(polygon)
            else {
                continue;
            };
            m.geometry = g;
        }
        let mut obstacles = coord.copies(&m.geometry);
        obstacles.extend(occupied.take());
        occupied = k.union_all(&obstacles)?;
        world.land.push(Arc::new(m));
    }
    Ok(())
}
fn longest_shore(
    k: &dyn SpatialKernel,
    mass: &Landmass,
) -> Result<Option<(f64, Geometry)>, String> {
    let mut longest = (0., None);
    for p in polygons(&mass.geometry)? {
        let line = Geometry::LineString {
            coordinates: p[0].clone(),
        };
        let len = k.length(&line)?;
        if len > longest.0 {
            longest = (len, Some(line));
        }
    }
    let Some(line) = longest.1 else {
        return Ok(None);
    };
    Ok(Some((longest.0, line)))
}
struct Islands<'a> {
    coord: WorldFrame,
    k: &'a dyn SpatialKernel,
    frame: Bounds,
    seed: u64,
    c: &'a CoastControls,
    coast: &'a CoastIndex,
    draw: Chance,
}
impl Islands<'_> {
    fn shelf_chains(&self, world: &Continents, groups: &mut Vec<Landmass>) -> Result<(), String> {
        let Islands {
            coord,
            k,
            frame,
            seed,
            c,
            coast,
            draw,
        } = *self;
        // Ribbons of continental crust parallel the shelf edge. Their islands share
        // the mainland shelf group even when individual shoals do not emerge.
        for mass in &world.land {
            let site = draw.about(&mass.id.to_bytes());
            if site.indexed(0) >= c.fragmentation * 1.65 {
                continue;
            }
            let Some((perimeter, line)) = longest_shore(k, mass)? else {
                continue;
            };
            let spacing = (k.area(&mass.geometry)?.sqrt() * 0.053).min(span(frame) * 0.033);
            let crest = site.noise(spacing * 5., 3);
            let mut islands = vec![];
            let start = site.indexed(1);
            for i in 0..(5 + site.one_of([2., 0.], 9)) {
                let f = (start + i as f64 * spacing * 1.8 / perimeter).fract();
                let p = xy(k.line_at(&line, f)?);
                let q = xy(k.line_at(&line, (f + 0.002).fract())?);
                let angle = (q[1] - p[1]).atan2(q[0] - p[0]);
                let (s, cos) = angle.sin_cos();
                let elevation =
                    0.47 + 0.68 * crest.signed(p) + 0.15 * site.nth(i as i32).signed([4., 0.]);
                if elevation <= 0.12 {
                    continue;
                }
                let size = spacing * elevation.sqrt() * 0.78;
                for sign in [-1., 1.] {
                    let d = sign * spacing * 1.8;
                    let at = [p[0] - s * d, p[1] + cos * d];
                    if coast.distance(at)? < -size * 1.8 && coord.margin(at) > size * 1.8 {
                        islands.push(lobe(
                            at,
                            [size * 1.55, size * 0.65],
                            angle,
                            seed.wrapping_add(i as u64),
                            c.roughness,
                        ));
                        break;
                    }
                }
            }
            if islands.len() >= 3 {
                let id = Id::v5(mass.id, b"shelf fragments");
                if let Some(geometry) = k.union_all(&islands)? {
                    groups.push(Landmass {
                        id,
                        origin: LandOrigin::ShelfChain { mainland: mass.id },
                        geometry,
                        pinned: false,
                    });
                }
            }
        }
        Ok(())
    }
    fn ocean_tracks(&self, groups: &mut Vec<Landmass>) -> Result<(), String> {
        let Islands {
            coord,
            k,
            frame,
            seed,
            c,
            coast,
            draw,
        } = *self;
        // The youngest volcano emerges at the head of a plate-motion track.
        // The submerged older edifices remain available to geological structure.
        let mut heads: Vec<Point> = vec![];
        for i in 0..(1 + draw.one_of([3., 1.], 4)) {
            let plume = draw.nth(i as i32);
            let radius =
                span(frame) * plume.between([4., 0.], [0.009, 0.027]) * c.land_fraction.sqrt();
            let mut best = None;
            for j in 0..32 {
                let p = at(
                    frame,
                    plume.unit([j as f64, 0.]),
                    plume.unit([j as f64, 1.]),
                );
                let room = (-coast.distance(p)?).min(coord.margin(p)).min(
                    heads
                        .iter()
                        .map(|q| coord.dx(p[0] - q[0]).hypot(p[1] - q[1]))
                        .fold(f64::INFINITY, f64::min),
                );
                if room > radius * 6. && best.is_none_or(|(score, _)| room > score) {
                    best = Some((room, p));
                }
            }
            let Some((_, head)) = best else { continue };
            heads.push(head);
            let mut walker = crate::chance::Walker {
                point: head,
                heading: plume.angle([5., 0.]),
            };
            let mut track = vec![head];
            let mut islands = vec![lobe(
                head,
                [radius, radius * 0.85],
                walker.heading,
                seed.wrapping_add(i as u64),
                c.roughness,
            )];
            let emerged = 1 + plume.one_of([6., 0.], 3);
            for j in 1..(emerged + 5) {
                walker.advance(0.19 * plume.signed([j as f64, 3.]), radius * 2.8);
                if coord.margin(walker.point) < radius
                    || coast.distance(walker.point)? > -radius * 2.
                {
                    break;
                }
                track.push(walker.point);
                if j < emerged {
                    let size = radius * 0.69_f64.powi(j as i32);
                    islands.push(lobe(
                        walker.point,
                        [size, size * 0.78],
                        walker.heading,
                        plume.nth(j as i32).seed() as u32 as u64,
                        c.roughness,
                    ));
                }
            }
            if let Some(geometry) = k.union_all(&islands)? {
                groups.push(Landmass {
                    id: Id::v5(Id::from_name("oceanic plume"), &plume.seed().to_be_bytes()),
                    origin: LandOrigin::OceanicIsland { track, radius },
                    geometry,
                    pinned: false,
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_gis::geometry::NativeGeos;
    use atlas_map::regions::rectangle;

    #[test]
    fn a_short_neck_separates_substantial_conjugate_blocks() {
        let k = NativeGeos::new(0.01).unwrap();
        let land = k
            .union_all(&[
                rectangle(Bounds(0., 0., 350_000., 400_000.)),
                rectangle(Bounds(350_000., 170_000., 570_000., 230_000.)),
                rectangle(Bounds(570_000., 0., 920_000., 400_000.)),
            ])
            .unwrap()
            .unwrap();
        let area = k.area(&land).unwrap();
        let (whole, _) = rift(&k, land.clone(), 11, 0.).unwrap();
        assert_eq!(polygons(&whole).unwrap().len(), 1);
        let compact = rectangle(Bounds(0., 0., area.sqrt(), area.sqrt()));
        let breaks_at_moderate_extension = |shape: &Geometry| {
            [11, 13, 17, 41]
                .into_iter()
                .filter(|&seed| {
                    let (_, origin) = rift(&k, shape.clone(), seed, 0.45).unwrap();
                    matches!(origin, LandOrigin::Rifted { .. })
                })
                .count()
        };
        assert!(breaks_at_moderate_extension(&land) > breaks_at_moderate_extension(&compact));
        let mut necks = 0;
        for seed in [11, 13, 17, 41] {
            let (parts, origin) = rift(&k, land.clone(), seed, 1.).unwrap();
            let LandOrigin::Rifted { axis, .. } = origin else {
                continue;
            };
            let substantial = polygons(&parts)
                .unwrap()
                .iter()
                .filter(|rings| {
                    k.area(&Geometry::Polygon {
                        coordinates: (**rings).clone(),
                    })
                    .unwrap()
                        > area * 0.26
                })
                .count();
            // A mainland can have other, longer rifts in addition to its neck.
            let neck = crate::spatial::trace_paths(&axis)
                .into_iter()
                .map(|coordinates| Geometry::LineString { coordinates })
                .find(|g| {
                    let bounds = k.bounds(g).unwrap();
                    bounds.0 > 350_000. && bounds.2 < 570_000. && k.length(g).unwrap() < 160_000.
                });
            if let Some(neck) = neck {
                assert!(substantial >= 2);
                let land_overlap = k.clip_trace(&neck, &parts).unwrap();
                let still_dry = land_overlap.map_or(0., |g| k.length(&g).unwrap());
                assert!(still_dry < k.length(&neck).unwrap() * 0.1);
                necks += 1;
            }
        }
        assert!(necks >= 2, "{necks} substantial short-neck cuts");
    }
}
