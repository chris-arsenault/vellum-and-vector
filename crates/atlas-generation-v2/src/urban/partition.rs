use super::*;
use crate::continents::polygons;
use atlas_hpc::{Direction, KeyedHeap};
type Partition = (Vec<District>, Vec<CityTract>);

#[allow(clippy::too_many_arguments)]
pub(super) fn partition(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    ds: &[&DistrictProgram],
    c: &LayoutControls,
    water: &[(Id, Geometry)],
    works: &[CityWork],
) -> Result<Partition, String> {
    let k = input.kernel;
    let buildable = buildable(k, body, water, works)?;
    let mut territories = Vec::new();
    let mut tracts = Vec::new();
    let mut pinned = Vec::new();
    let mut fixed = BTreeSet::new();
    for pin in c.district_pins.iter().filter(|d| d.settlement == s.id) {
        let d = ds
            .iter()
            .find(|d| d.id == pin.id)
            .ok_or("Pinned district needs its accepted program")?;
        if !fixed.insert(pin.id)
            || k.area(&pin.geometry)? <= 0.
            || !k.relation(body, &pin.geometry, Predicate::Covers)?
        {
            return Err(
                "Pinned districts need distinct identities and polygons inside their settlement"
                    .into(),
            );
        }
        for other in &pinned {
            if k.intersection_areas(other, std::slice::from_ref(&pin.geometry))?[0] > 0.001 {
                return Err("Pinned district polygons overlap".into());
            }
        }
        let pieces = match &buildable {
            Some(b) => area_only(k, k.overlay(b, &pin.geometry, Overlay::Intersection)?)?,
            None => None,
        };
        if let Some(pieces) = pieces {
            append_tracts(d, &pieces, &mut tracts)?;
        }
        territories.push(District {
            id: d.id,
            settlement: s.id,
            geometry: pin.geometry.clone(),
            population: None,
            demand: d.demand,
        });
        pinned.push(pin.geometry.clone());
    }
    let free = match (buildable, union(k, &pinned)?) {
        (Some(b), Some(p)) => area_only(k, k.overlay(&b, &p, Overlay::Difference)?)?,
        (b, None) => b,
        _ => None,
    };
    let unfixed: Vec<_> = ds
        .iter()
        .copied()
        .filter(|d| !fixed.contains(&d.id))
        .collect();
    if let Some(free) = free.filter(|_| !unfixed.is_empty()) {
        let claims = claim_faces(input, &free, &unfixed, c)?;
        for (d, parts) in unfixed.iter().zip(claims) {
            if let Some(geometry) = area_only(k, union(k, &parts)?)? {
                append_tracts(d, &geometry, &mut tracts)?;
                territories.push(District {
                    id: d.id,
                    settlement: s.id,
                    geometry,
                    population: None,
                    demand: d.demand,
                });
            }
        }
    }
    allocate_population(k, s, body, &mut territories, &mut tracts)?;
    Ok((territories, tracts))
}
fn buildable(
    k: &dyn SpatialKernel,
    body: &Geometry,
    water: &[(Id, Geometry)],
    works: &[CityWork],
) -> Result<Option<Geometry>, String> {
    let mut barriers = water.iter().map(|(_, g)| g.clone()).collect::<Vec<_>>();
    for w in works {
        match w.kind {
            WorkKind::Wall | WorkKind::PrincipalWay => {
                if let Some(bed) = k.buffer(&w.geometry, w.width_m.max(1.) * 0.5)? {
                    barriers.push(bed);
                }
            }
            WorkKind::Park | WorkKind::Reservation => barriers.push(w.geometry.clone()),
            _ => (),
        }
    }
    match union(k, &barriers)? {
        Some(e) => area_only(k, k.overlay(body, &e, Overlay::Difference)?),
        None => Ok(Some(body.clone())),
    }
}
fn claim_faces(
    input: &UrbanInputs<'_>,
    free: &Geometry,
    unfixed: &[&DistrictProgram],
    c: &LayoutControls,
) -> Result<Vec<Vec<Geometry>>, String> {
    let k = input.kernel;
    let mut claims = vec![Vec::<Geometry>::new(); unfixed.len()];
    for rings in polygons(free)? {
        let face = Geometry::Polygon {
            coordinates: rings.clone(),
        };
        if k.area(&face)? <= 0.01 {
            continue;
        }
        let mut contenders = Vec::new();
        let mut offset = Vec::new();
        for (i, d) in unfixed.iter().enumerate() {
            let near = k.nearest_points(&face, &point(d.center))?;
            let gap = distance(xy(near[0]), d.center);
            offset.push(gap / (0.8 + 0.16 * d.demand.housing + 0.10 * d.demand.work));
            if gap <= c.road_grain_m * (0.02 + 0.12 * c.boundary_flexibility) {
                contenders.push((i, xy(near[0])));
            }
        }
        if contenders.len() < 2 {
            let owner = contenders.first().map(|(i, _)| *i).unwrap_or_else(|| {
                (0..offset.len())
                    .min_by(|&i, &j| offset[i].total_cmp(&offset[j]))
                    .unwrap()
            });
            claims[owner].push(face);
        } else {
            grow(input, &face, &contenders, unfixed, c, &mut claims)?;
        }
    }
    Ok(claims)
}
fn allocate_population(
    k: &dyn SpatialKernel,
    s: &Settlement,
    body: &Geometry,
    territories: &mut [District],
    tracts: &mut [CityTract],
) -> Result<(), String> {
    if let Some(pop) = s.census {
        let area_ratio = k.area(body)? / k.area(&s.envelope)?.max(0.001);
        let population = (pop as f64 * area_ratio.clamp(0., 1.)).round() as u64;
        let support = tracts
            .iter()
            .map(|t| Ok(k.area(&t.geometry)? * (0.1 + t.demand.density) * (0.2 + t.demand.housing)))
            .collect::<Result<Vec<f64>, String>>()?;
        let total = support.iter().sum::<f64>();
        let mut sum = 0.;
        let mut assigned = 0;
        for (t, weight) in tracts.iter_mut().zip(support) {
            sum += weight;
            let cumulative =
                (population as f64 * sum / total.max(f64::MIN_POSITIVE)).round() as u64;
            t.population = Some(cumulative.saturating_sub(assigned));
            assigned = cumulative;
        }
        for d in territories {
            d.population = Some(
                tracts
                    .iter()
                    .filter(|t| t.district == d.id)
                    .filter_map(|t| t.population)
                    .sum(),
            );
        }
    }
    Ok(())
}
fn append_tracts(
    d: &DistrictProgram,
    geometry: &Geometry,
    tracts: &mut Vec<CityTract>,
) -> Result<(), String> {
    for (i, rings) in polygons(geometry)?.iter().enumerate() {
        tracts.push(CityTract {
            id: child(d.id, &format!("inhabited tract {i}")),
            district: d.id,
            geometry: Geometry::Polygon {
                coordinates: rings.clone(),
            },
            population: None,
            demand: d.demand,
        });
    }
    Ok(())
}

fn grow(
    input: &UrbanInputs<'_>,
    face: &Geometry,
    centers: &[(usize, Point)],
    ds: &[&DistrictProgram],
    c: &LayoutControls,
    claims: &mut [Vec<Geometry>],
) -> Result<(), String> {
    let k = input.kernel;
    let mut sites: Vec<_> = centers.iter().map(|(_, p)| Position::XY(*p)).collect();
    let draw =
        Chance::for_seed(0, "district boundary survey").about(&ds[centers[0].0].id.to_bytes());
    for p in survey(input, face, (centers.len() * 8).max(16), draw)? {
        if !sites.iter().any(|a| distance(xy(*a), p) < 0.01) {
            sites.push(Position::XY(p));
        }
    }
    let heights = sites
        .iter()
        .map(|p| (input.height)(xy(*p)))
        .collect::<Result<Vec<_>, _>>()?;
    let cells = k.voronoi_cells(&sites, k.bounds(face)?)?;
    let pairs = if sites.len() == 2 {
        vec![[0, 1]]
    } else {
        k.delaunay_edges(&sites)?
    };
    let mut neighbors = vec![vec![]; sites.len()];
    let mask = k.prepare_area(face)?;
    for [a, b] in pairs {
        let span = distance(xy(sites[a]), xy(sites[b]));
        let cut = if mask.covers(&line(&[xy(sites[a]), xy(sites[b])]))? {
            1.
        } else {
            1. + 2.5 * c.boundary_flexibility
        };
        let cost = cut * (span + 3. * (heights[a] - heights[b]).abs());
        neighbors[a].push((b, cost));
        neighbors[b].push((a, cost));
    }
    let owners = grow_front(&neighbors, centers, ds, c);
    for (i, cell) in cells.into_iter().enumerate() {
        if let Some(g) = cell {
            if let Some(g) = area_only(k, k.overlay(face, &g, Overlay::Intersection)?)? {
                claims[owners[i]].push(g);
            }
        }
    }
    Ok(())
}
fn grow_front(
    neighbors: &[Vec<(usize, f64)>],
    centers: &[(usize, Point)],
    ds: &[&DistrictProgram],
    c: &LayoutControls,
) -> Vec<usize> {
    let mut costs = vec![f64::INFINITY; neighbors.len()];
    let mut owners = vec![0; neighbors.len()];
    let mut queue = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    for (i, (owner, _)) in centers.iter().enumerate() {
        costs[i] = 0.;
        owners[i] = *owner;
        queue.push(i as u32, [0.]);
    }
    while let Some((idx, [cost])) = queue.pop() {
        let i = idx as usize;
        if cost > costs[i] {
            continue;
        }
        let owner = ds[owners[i]];
        let pull =
            0.8 + c.boundary_flexibility * (0.25 * owner.demand.housing + 0.2 * owner.demand.work);
        for &(next, edge) in &neighbors[i] {
            let candidate = cost + edge / pull;
            if candidate < costs[next] {
                costs[next] = candidate;
                owners[next] = owners[i];
                queue.push(next as u32, [candidate]);
            }
        }
    }
    owners
}
