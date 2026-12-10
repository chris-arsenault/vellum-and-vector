use super::*;
use crate::continents::polygons;
use atlas_chance::chance::Noise;
use atlas_hpc::{Direction, KeyedHeap};
type Partition = (Vec<District>, Vec<CityTract>);
type Adjacency = Vec<Vec<(usize, f64)>>;

struct Contender {
    owner: usize,
    entry: Point,
    entry_cost: f64,
    center_height: f64,
}
struct FaceSpec<'a> {
    geometry: &'a Geometry,
    exterior: &'a [Position],
    area: f64,
}
struct TerrainGraph<'a> {
    neighbors: &'a [Vec<(usize, f64)>],
    heights: &'a [f64],
    relief: f64,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn partition(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    ds: &[&DistrictProgram],
    c: &LayoutControls,
    seed: u64,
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
        let draw = Chance::for_seed(seed, "district boundary survey").about(&s.id.to_bytes());
        let claims = claim_faces(input, &free, &unfixed, c, draw)?;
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
fn district_pull(d: &DistrictProgram, c: &LayoutControls) -> f64 {
    0.8 + c.boundary_flexibility * (0.25 * d.demand.housing + 0.2 * d.demand.work)
}
fn claim_faces(
    input: &UrbanInputs<'_>,
    free: &Geometry,
    unfixed: &[&DistrictProgram],
    c: &LayoutControls,
    draw: Chance,
) -> Result<Vec<Vec<Geometry>>, String> {
    let k = input.kernel;
    let mut claims = vec![Vec::<Geometry>::new(); unfixed.len()];
    let center_heights = unfixed
        .iter()
        .map(|d| (input.height)(d.center))
        .collect::<Result<Vec<_>, _>>()?;
    for (face_idx, rings) in polygons(free)?.iter().enumerate() {
        let face = Geometry::Polygon {
            coordinates: rings.clone(),
        };
        let face_area = k.area(&face)?;
        if face_area <= 0.01 {
            continue;
        }
        let spec = FaceSpec {
            geometry: &face,
            exterior: &rings[0],
            area: face_area,
        };
        let contenders = contenders_for_face(input, &spec, unfixed, &center_heights, c)?;
        if contenders.len() < 2 {
            let owner = contenders[0].owner;
            claims[owner].push(face);
        } else {
            let face_draw = draw.about(&(face_idx as u64).to_le_bytes());
            grow(
                input,
                &spec,
                &contenders,
                unfixed,
                c,
                face_draw,
                &mut claims,
            )?;
        }
    }
    Ok(claims)
}
fn contenders_for_face(
    input: &UrbanInputs<'_>,
    face: &FaceSpec<'_>,
    unfixed: &[&DistrictProgram],
    center_heights: &[f64],
    c: &LayoutControls,
) -> Result<Vec<Contender>, String> {
    let k = input.kernel;
    let direct_gap = c.road_grain_m * (0.02 + 0.12 * c.boundary_flexibility);
    let mut nearest = Vec::with_capacity(unfixed.len());
    let mut active = vec![false; unfixed.len()];
    for (i, d) in unfixed.iter().enumerate() {
        let near = xy(k.nearest_points(face.geometry, &point(d.center))?[0]);
        let gap = distance(near, d.center);
        let pull = district_pull(d, c);
        nearest.push((near, gap, gap / pull));
        if gap <= direct_gap {
            active[i] = true;
        }
    }
    // Any face larger than a local block lets every district closest to part of its perimeter
    // contend for its side of the face (splitting large quarters and perimeter wall rings).
    let bounds = k.bounds(face.geometry)?;
    let face_span = (bounds.2 - bounds.0).hypot(bounds.3 - bounds.1);
    if unfixed.len() > 1
        && (face.area > (c.road_grain_m * 0.6).powi(2) || face_span > c.road_grain_m * 1.1)
    {
        for &pos in face.exterior {
            let p = xy(pos);
            let best = (0..unfixed.len())
                .min_by(|&a, &b| {
                    let da = distance(p, unfixed[a].center) / district_pull(unfixed[a], c);
                    let db = distance(p, unfixed[b].center) / district_pull(unfixed[b], c);
                    da.total_cmp(&db)
                })
                .unwrap();
            active[best] = true;
        }
    }
    if !active.iter().any(|&a| a) {
        let best = (0..nearest.len())
            .min_by(|&a, &b| nearest[a].2.total_cmp(&nearest[b].2))
            .unwrap();
        active[best] = true;
    }
    let mut out = Vec::new();
    for (i, &is_active) in active.iter().enumerate() {
        if !is_active {
            continue;
        }
        let (entry, gap, _) = nearest[i];
        let entry_cost = if gap <= 0.01 {
            0.
        } else {
            let h_entry = (input.height)(entry)?;
            let h_mid = (input.height)([
                0.5 * (unfixed[i].center[0] + entry[0]),
                0.5 * (unfixed[i].center[1] + entry[1]),
            ])?;
            let pull = district_pull(unfixed[i], c);
            slope_cost(gap, center_heights[i], h_entry, h_mid, 10.) / pull
        };
        out.push(Contender {
            owner: i,
            entry,
            entry_cost,
            center_height: center_heights[i],
        });
    }
    Ok(out)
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
fn slope_cost(span: f64, ha: f64, hb: f64, h_mid: f64, relief: f64) -> f64 {
    let vertical = (h_mid - ha).abs() + (h_mid - hb).abs();
    let grade = vertical / span.max(1.);
    let rel_step = vertical / relief.max(6.);
    span * (1. + 18. * grade + 160. * grade * grade + 2.8 * rel_step)
}
fn sample_face_sites(
    k: &dyn SpatialKernel,
    face: &Geometry,
    face_area: f64,
    contenders: &[Contender],
    draw: Chance,
) -> Result<(Vec<Position>, Vec<usize>), String> {
    let bounds = k.bounds(face)?;
    let mut sites: Vec<Position> = Vec::new();
    let mut seed_sites = Vec::with_capacity(contenders.len());
    for contender in contenders {
        if let Some(idx) = sites
            .iter()
            .position(|a| distance(xy(*a), contender.entry) < 0.05)
        {
            seed_sites.push(idx);
        } else {
            seed_sites.push(sites.len());
            sites.push(Position::XY(contender.entry));
        }
    }
    let target = (contenders.len() * 60).clamp(160, 320) as f64;
    let bbox_w = (bounds.2 - bounds.0).max(1.);
    let bbox_h = (bounds.3 - bounds.1).max(1.);
    let bbox_area = bbox_w * bbox_h;
    // Scale step to face area, capped so thin diagonal/ring shapes stay bounded in candidates.
    let step = (face_area / target)
        .sqrt()
        .max((bbox_area / 1_200.).sqrt())
        .max(6.);
    let cols = (bbox_w / step).ceil().max(1.) as usize;
    let rows = (bbox_h / step).ceil().max(1.) as usize;
    let mut candidates = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for col in 0..cols {
            let jx = 0.12 + 0.76 * draw.unit([col as f64, r as f64]);
            let jy = 0.12 + 0.76 * draw.unit([col as f64 + 10_003., r as f64]);
            let x = (bounds.0 + (col as f64 + jx) * step).min(bounds.2);
            let y = (bounds.1 + (r as f64 + jy) * step).min(bounds.3);
            candidates.push(Position::XY([x, y]));
        }
    }
    let inside = k.covers_points(face, &candidates)?;
    for (p, ok) in candidates.into_iter().zip(inside) {
        if ok && !sites.iter().any(|a| distance(xy(*a), xy(p)) < 0.05) {
            sites.push(p);
        }
    }
    Ok((sites, seed_sites))
}
#[allow(clippy::too_many_arguments)]
fn grow(
    input: &UrbanInputs<'_>,
    face: &FaceSpec<'_>,
    contenders: &[Contender],
    ds: &[&DistrictProgram],
    c: &LayoutControls,
    draw: Chance,
    claims: &mut [Vec<Geometry>],
) -> Result<(), String> {
    let k = input.kernel;
    let (sites, seed_sites) = sample_face_sites(k, face.geometry, face.area, contenders, draw)?;
    if sites.len() < 2 {
        claims[contenders[0].owner].push(face.geometry.clone());
        return Ok(());
    }
    let heights = sites
        .iter()
        .map(|p| (input.height)(xy(*p)))
        .collect::<Result<Vec<_>, _>>()?;
    let bounds = k.bounds(face.geometry)?;
    let relief = height_relief(&heights);
    let neighbors = build_terrain_graph(
        input,
        face.geometry,
        bounds,
        &sites,
        &heights,
        relief,
        c,
        draw,
    )?;
    let graph = TerrainGraph {
        neighbors: &neighbors,
        heights: &heights,
        relief,
    };
    let owners = grow_front(&graph, contenders, &seed_sites, ds, c);
    let cells = k.voronoi_cells(&sites, bounds)?;
    merge_owner_cells(k, face.geometry, cells, &owners, claims)
}
fn height_relief(heights: &[f64]) -> f64 {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for &h in heights {
        low = low.min(h);
        high = high.max(h);
    }
    (high - low).max(0.)
}
#[allow(clippy::too_many_arguments)]
fn build_terrain_graph(
    input: &UrbanInputs<'_>,
    face: &Geometry,
    bounds: atlas_map::Bounds,
    sites: &[Position],
    heights: &[f64],
    relief: f64,
    c: &LayoutControls,
    draw: Chance,
) -> Result<Adjacency, String> {
    let k = input.kernel;
    let pairs = if sites.len() == 2 {
        vec![[0, 1]]
    } else {
        k.delaunay_edges(sites)?
    };
    let face_span = (bounds.2 - bounds.0)
        .hypot(bounds.3 - bounds.1)
        .max(c.road_grain_m);
    let grain_noise = Noise::new(draw.about(b"terrain grain"), (face_span * 0.22).max(60.), 3);
    let ridge_noise = Noise::new(
        draw.about(b"contour meander"),
        (face_span * 0.12).max(35.),
        3,
    );
    let mut neighbors = vec![vec![]; sites.len()];
    let mask = k.prepare_area(face)?;
    for [a, b] in pairs {
        let pa = xy(sites[a]);
        let pb = xy(sites[b]);
        let span = distance(pa, pb);
        let mid = [0.5 * (pa[0] + pb[0]), 0.5 * (pa[1] + pb[1])];
        let h_mid = (input.height)(mid)?;
        let cut = if mask.covers(&line(&[pa, pb]))? {
            1.
        } else {
            1. + 5. * c.boundary_flexibility
        };
        let n = (grain_noise.signed(mid) + 0.45 * ridge_noise.signed(mid)).clamp(-0.85, 1.35);
        let grain = (1. + 0.55 * c.boundary_flexibility * n).max(0.35);
        let cost = cut * grain * slope_cost(span, heights[a], heights[b], h_mid, relief);
        neighbors[a].push((b, cost));
        neighbors[b].push((a, cost));
    }
    Ok(neighbors)
}
fn grow_front(
    graph: &TerrainGraph<'_>,
    contenders: &[Contender],
    seed_sites: &[usize],
    ds: &[&DistrictProgram],
    c: &LayoutControls,
) -> Vec<usize> {
    let mut costs = vec![f64::INFINITY; graph.neighbors.len()];
    let mut owners = vec![contenders[0].owner; graph.neighbors.len()];
    let mut owner_heights = vec![0.; ds.len()];
    let mut queue = KeyedHeap::new([Direction::Ascending], Direction::Ascending);
    for (contender, &site_idx) in contenders.iter().zip(seed_sites) {
        owner_heights[contender.owner] = contender.center_height;
        if contender.entry_cost < costs[site_idx] {
            costs[site_idx] = contender.entry_cost;
            owners[site_idx] = contender.owner;
            queue.push(site_idx as u32, [contender.entry_cost]);
        }
    }
    let relief_strength = ((graph.relief - 1.5) / 10.).clamp(0., 1.);
    while let Some((idx, [cost])) = queue.pop() {
        let i = idx as usize;
        if cost > costs[i] {
            continue;
        }
        let owner_idx = owners[i];
        let pull = district_pull(ds[owner_idx], c);
        let base_height = owner_heights[owner_idx];
        for &(next, edge) in &graph.neighbors[i] {
            let elev_band = 1.
                + 1.8 * relief_strength * (graph.heights[next] - base_height).abs()
                    / graph.relief.max(8.);
            let candidate = cost + edge * elev_band / pull;
            if candidate < costs[next] {
                costs[next] = candidate;
                owners[next] = owner_idx;
                queue.push(next as u32, [candidate]);
            }
        }
    }
    owners
}
fn merge_owner_cells(
    k: &dyn SpatialKernel,
    face: &Geometry,
    cells: Vec<Option<Geometry>>,
    owners: &[usize],
    claims: &mut [Vec<Geometry>],
) -> Result<(), String> {
    let mut by_owner = vec![Vec::<Geometry>::new(); claims.len()];
    for (i, cell) in cells.into_iter().enumerate() {
        if let Some(g) = cell {
            by_owner[owners[i]].push(g);
        }
    }
    for (owner, parts) in by_owner.into_iter().enumerate() {
        if let Some(merged) = union(k, &parts)? {
            if let Some(clipped) = area_only(k, k.overlay(face, &merged, Overlay::Intersection)?)? {
                claims[owner].push(clipped);
            }
        }
    }
    Ok(())
}
