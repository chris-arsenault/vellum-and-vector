use super::*;
use crate::continents::polygons;
use crate::forming::{self, Extent as FormExtent, Ground as FormGround, Seed, Style, Swell};
type Partition = (Vec<District>, Vec<CityTract>);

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

#[allow(clippy::too_many_arguments)]
pub(super) fn partition(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    body: &Geometry,
    ds: &[&DistrictProgram],
    charter: Option<&CityCharter>,
    sheltered: Option<&Geometry>,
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
        let claims = claim_faces(input, &free, &unfixed, c, seed)?;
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
    allocate_population(
        k,
        s,
        body,
        (charter, sheltered),
        &mut territories,
        &mut tracts,
    )?;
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
    seed: u64,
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
            let face_seed = seed ^ ((face_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            grow(
                input,
                &spec,
                &contenders,
                unfixed,
                c,
                face_seed,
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
    (charter, sheltered): (Option<&CityCharter>, Option<&Geometry>),
    territories: &mut [District],
    tracts: &mut [CityTract],
) -> Result<(), String> {
    let segregation = charter.map_or(0.5, |ch| ch.posture.standing_segregation);
    // Standing enclosure raises enclosed urban density relative to unwalled gate suburbs/outskirts.
    let mut shelter_shares = vec![0.0_f64; tracts.len()];
    if let Some(walled) = sheltered {
        let walled_slice = std::slice::from_ref(walled);
        for (i, t) in tracts.iter_mut().enumerate() {
            let area = k.area(&t.geometry)?.max(1.0);
            let inside = k.intersection_areas(&t.geometry, walled_slice)?[0];
            let share = (inside / area).clamp(0.0, 1.0);
            shelter_shares[i] = share;
            let mult = if share > 0.5 {
                1.0 + 0.14 * share
            } else {
                0.72 + 0.28 * share
            };
            t.demand.density = (t.demand.density * mult).clamp(0.08, 1.0);
        }
    }
    if let Some(pop) = s.census {
        let area_ratio = k.area(body)? / k.area(&s.envelope)?.max(0.001);
        let population = (pop as f64 * area_ratio.clamp(0., 1.)).round() as u64;
        let support = tracts
            .iter()
            .zip(shelter_shares.iter())
            .map(|(t, &share)| {
                let wall_boost = if sheltered.is_some() {
                    1.0 + (WALL_SHELTER_DENSITY_BOOST - 1.0 + 0.15 * segregation) * share
                } else {
                    1.0
                };
                Ok(k.area(&t.geometry)?
                    * (0.1 + t.demand.density)
                    * (0.2 + t.demand.housing)
                    * wall_boost)
            })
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
/// Partition a multi-contender face using `forming::form_by_seed` (`Extent::Partition`),
/// interpolating smooth terrain-following arrival-time contours instead of coarse Voronoi teeth.
#[allow(clippy::too_many_arguments)]
fn grow(
    input: &UrbanInputs<'_>,
    face: &FaceSpec<'_>,
    contenders: &[Contender],
    ds: &[&DistrictProgram],
    c: &LayoutControls,
    face_seed: u64,
    claims: &mut [Vec<Geometry>],
) -> Result<(), String> {
    let k = input.kernel;
    let mut unique: Vec<&Contender> = Vec::with_capacity(contenders.len());
    for cand in contenders {
        if let Some(pos) = unique
            .iter()
            .position(|u| distance(u.entry, cand.entry) < 0.5)
        {
            if cand.entry_cost < unique[pos].entry_cost {
                unique[pos] = cand;
            }
        } else {
            unique.push(cand);
        }
    }
    if unique.len() < 2 {
        claims[unique[0].owner].push(face.geometry.clone());
        return Ok(());
    }
    let bounds = k.bounds(face.geometry)?;
    let face_span = (bounds.2 - bounds.0).hypot(bounds.3 - bounds.1).max(30.);
    let mesh_m = (face_span / 20.).clamp(24., 110.);
    let min_entry = unique
        .iter()
        .map(|u| u.entry_cost)
        .fold(f64::INFINITY, f64::min);
    let seed_meta: Vec<(usize, f64, f64)> = unique
        .iter()
        .map(|u| {
            let pull = district_pull(ds[u.owner], c);
            let handicap = 1. / (1. + (u.entry_cost - min_entry) / face_span.max(120.));
            (u.owner, pull * handicap, u.center_height)
        })
        .collect();
    let seeds: Vec<Seed> = unique
        .iter()
        .map(|u| Seed {
            at: u.entry,
            cause: Some(ds[u.owner].id),
            km2: f64::INFINITY,
            reach_m: f64::INFINITY,
        })
        .collect();

    let sample = |p: Point| (input.height)(p);
    let favour = |_: &f64| 1.0_f64;
    let seed_favour = |idx: usize, h: &f64| -> f64 {
        let (_, base_pull, base_h) = seed_meta[idx];
        let band = 1. + 0.018 * (h - base_h).abs();
        (base_pull / band).clamp(0.05, 4.0)
    };
    let toll = |ha: &f64, hb: &f64| -> f64 {
        let dh = (ha - hb).abs();
        let grade = dh / mesh_m.max(1.);
        dh * (10. + 22. * grade)
    };
    let style = Style {
        purpose: "district partition",
        seed: face_seed,
        mesh_m,
        detail: None,
        sample: &sample,
        favour: &favour,
        toll: &toll,
        drag: None,
        seeds,
        scattered: None,
        extent: FormExtent::Partition { least_km2: 0.0 },
        pace: Swell {
            strength: 0.24 * c.boundary_flexibility,
            scale_m: (face_span * 0.36).max(80.),
        },
        warp: Swell {
            strength: (face_span * 0.03 * c.boundary_flexibility).clamp(4., 45.),
            scale_m: (face_span * 0.24).max(70.),
        },
    };
    let places = forming::form_by_seed(
        k,
        &FormGround {
            area: face.geometry,
            parts: &[],
        },
        &style,
        &seed_favour,
    )?;
    if places.is_empty() {
        claims[unique[0].owner].push(face.geometry.clone());
        return Ok(());
    }
    for place in places {
        let owner = place
            .cause
            .and_then(|id| ds.iter().position(|d| d.id == id))
            .unwrap_or_else(|| {
                unique
                    .iter()
                    .min_by(|a, b| {
                        distance(a.entry, place.seed).total_cmp(&distance(b.entry, place.seed))
                    })
                    .unwrap()
                    .owner
            });
        if let Some(clipped) = area_only(
            k,
            k.overlay(face.geometry, &place.geometry, Overlay::Intersection)?,
        )? {
            claims[owner].push(clipped);
        }
    }
    Ok(())
}
