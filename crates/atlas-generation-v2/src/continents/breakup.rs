use super::chain_form::{ChainFormFacts, ChainGround, ChainSetting, CHAIN_FORMS};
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
    // A break follows weakness in the crust, not a straight line: the conjugate shores
    // keep matching bulges and re-entrants down to a few thousandths of the mainland.
    let bend = roll.noise(0.27, 9);
    let mut ring: Vec<_> = (-360..=360)
        .map(|i| {
            let u = f64::from(i) / 300.;
            point(u, 0.16 * bend.signed([u, 0.]))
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
/// How a detached block leaves its mainland: turned about a pole by `turn` radians, then
/// carried `distance` along the cut's normal. A narrow rift is a short carry without
/// a turn; a drift opens an ocean that is wider at one end.
#[derive(Clone, Copy)]
struct Opening {
    pole: Point,
    turn: f64,
    normal: Point,
    distance: f64,
}
impl Opening {
    fn apply(&self, [x, y]: Point, share: f64) -> Point {
        let (s, c) = (self.turn * share).sin_cos();
        let [dx, dy] = [x - self.pole[0], y - self.pole[1]];
        let d = self.distance * share;
        [
            self.pole[0] + c * dx - s * dy + self.normal[0] * d,
            self.pole[1] + s * dx + c * dy + self.normal[1] * d,
        ]
    }
    fn moved(&self, block: &Geometry) -> Result<Geometry, String> {
        let mut coords = polygons(block)?.to_vec();
        for p in coords.iter_mut().flatten().flatten() {
            *p = Position::XY(self.apply(xy(*p), 1.));
        }
        Ok(Geometry::MultiPolygon {
            coordinates: coords,
        })
    }
}
/// The openings tried for a cut, widest first, ending with the narrow rift.
fn openings(
    cut: &Cut,
    draw: Chance,
    n: i32,
    extent: f64,
    narrow: f64,
    drift: bool,
) -> Vec<Opening> {
    let r = draw.nth(40 + n);
    let ends = crate::spatial::trace_paths(&cut.axis);
    let pole = ends
        .first()
        .and_then(|line| {
            if r.happens([0., 0.], 0.5) {
                line.first()
            } else {
                line.last()
            }
        })
        .map_or([0., 0.], |p| xy(*p));
    let narrow = Opening {
        pole,
        turn: 0.,
        normal: cut.normal,
        distance: narrow * 2.,
    };
    if !drift {
        return vec![narrow];
    }
    let wide = extent * r.between([1., 0.], [0.07, 0.2]);
    let turn = r.signed([2., 0.]) * 0.25;
    let mut tried: Vec<_> = [1., 0.6, 0.35]
        .iter()
        .map(|share| Opening {
            pole,
            turn: turn * share,
            normal: cut.normal,
            distance: wide * share,
        })
        .collect();
    tried.push(narrow);
    tried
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
/// Whether a moved block has room where it lands: inside the map and clear of other land.
pub(super) type Room<'a> = &'a dyn Fn(&Geometry) -> Result<bool, String>;

pub(super) fn rift(
    k: &dyn SpatialKernel,
    shape: Geometry,
    seed: u64,
    fragmentation: f64,
    room: Room,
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
    // Greater extension carries more detached blocks off as separate continents with an
    // ocean between conjugate shores; the rest stay across a narrow rift sea.
    let drifting = 0.15 + 0.6 * fragmentation;
    let mut mainland = shape;
    let mut detached = vec![];
    let mut guides = vec![];
    for (n, cut) in candidates.into_iter().enumerate() {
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
        let mut paths = crate::spatial::trace_paths(&cut.axis);
        if paths.is_empty() {
            continue;
        }
        let drift = draw.nth(60 + n as i32).happens([0., 0.], drifting);
        let mut chosen = None;
        for o in openings(&cut, draw, n as i32, extent, opening, drift) {
            let moved = o.moved(&cut.block)?;
            if !k.relation(&moved, &rest, atlas_map::spatial::Predicate::Intersects)?
                && room(&moved)?
            {
                chosen = Some((o, moved));
                break;
            }
        }
        let Some((o, moved)) = chosen else { continue };
        // The guide runs midway between the conjugate shores.
        for p in paths.iter_mut().flatten() {
            *p = Position::XY(o.apply(xy(*p), 0.5));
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
    if roll.indexed(0) > 0.42 + 0.55 * fragmentation {
        return Ok(shape.clone());
    }
    let area = k.area(shape)?;
    if area <= 0. {
        return Ok(shape.clone());
    }
    let mass_span = area.sqrt();
    // Pick the longest outer ring of the landmass and scan candidate coastal gate sites
    // that have deep continental room behind the outer coastal ridge.
    let mut longest_ring: Option<Vec<Point>> = None;
    let mut best_perim = 0.0_f64;
    for p in polygons(shape)? {
        let ring: Vec<Point> = p[0].iter().map(|q| xy(*q)).collect();
        let perim = perimeter(&ring);
        if perim > best_perim {
            best_perim = perim;
            longest_ring = Some(ring);
        }
    }
    let Some(ring) = longest_ring else {
        return Ok(shape.clone());
    };
    if best_perim <= 200. {
        return Ok(shape.clone());
    }
    let mask = k.prepare_area(shape)?;
    let covers_pt = |pt: Point| -> Result<bool, String> {
        mask.covers(&Geometry::Point {
            coordinates: Position::XY(pt),
        })
    };

    let n_bays = if fragmentation > 0.45 && roll.happens([1., 0.], 0.55) {
        2usize
    } else {
        1usize
    };
    let mut current = shape.clone();
    let mut placed_gates: Vec<Point> = Vec::new();

    for b_idx in 0..n_bays {
        let br = roll.nth(20 + b_idx as i32);
        let ridge_w = mass_span * br.between([0., 0.], [0.042, 0.072]);
        let bay_hw = ridge_w * br.between([0., 1.], [0.85, 1.35]);
        let throat_hw = (bay_hw * br.between([1., 0.], [0.22, 0.34])).max(mass_span * 0.011);

        // Search 18 candidate gate stations around the perimeter for a clean outer shore
        // backed by deep inland room (`d = 2.6 * ridge_w` inside land) and ocean outside (`d = -0.6 * ridge_w` in sea).
        let mut chosen_site: Option<(Point, Point, Point)> = None;
        for attempt in 0..18 {
            let start = (br.unit([2., attempt as f64]) + 0.37 * b_idx as f64).rem_euclid(1.0);
            let sample = walk_shore(&ring, start, ridge_w * 0.5, ridge_w * 0.25);
            let Some(&(shore_pt, left_n)) = sample.get(sample.len() / 2) else {
                continue;
            };
            if placed_gates
                .iter()
                .any(|g| (g[0] - shore_pt[0]).hypot(g[1] - shore_pt[1]) < mass_span * 0.38)
            {
                continue;
            }
            // Orient `inland` unit vector into the continent and `seaward = -inland` into open water
            let in_pos = covers_pt([
                shore_pt[0] + left_n[0] * ridge_w * 0.65,
                shore_pt[1] + left_n[1] * ridge_w * 0.65,
            ])?;
            let in_neg = covers_pt([
                shore_pt[0] - left_n[0] * ridge_w * 0.65,
                shore_pt[1] - left_n[1] * ridge_w * 0.65,
            ])?;
            let inland = match (in_pos, in_neg) {
                (true, false) => left_n,
                (false, true) => [-left_n[0], -left_n[1]],
                _ => continue,
            };
            let tangent = [-inland[1], inland[0]];
            // Ensure deep inland room for the basin AND intact coastal barrier peninsulas flanking the gate!
            let deep_ok = covers_pt([
                shore_pt[0] + inland[0] * ridge_w * 2.5,
                shore_pt[1] + inland[1] * ridge_w * 2.5,
            ])?;
            let flank_a = covers_pt([
                shore_pt[0] + inland[0] * ridge_w * 0.85 + tangent[0] * bay_hw * 1.4,
                shore_pt[1] + inland[1] * ridge_w * 0.85 + tangent[1] * bay_hw * 1.4,
            ])?;
            let flank_b = covers_pt([
                shore_pt[0] + inland[0] * ridge_w * 0.85 - tangent[0] * bay_hw * 1.4,
                shore_pt[1] + inland[1] * ridge_w * 0.85 - tangent[1] * bay_hw * 1.4,
            ])?;
            if deep_ok && flank_a && flank_b {
                chosen_site = Some((shore_pt, inland, tangent));
                break;
            }
        }

        let Some((gate_pt, inland, tangent)) = chosen_site else {
            continue;
        };
        placed_gates.push(gate_pt);
        let in_ang = inland[1].atan2(inland[0]);
        let tan_ang = tangent[1].atan2(tangent[0]);
        let at_local = |u_tan: f64, d_in: f64| -> Point {
            [
                gate_pt[0] + tangent[0] * u_tan + inland[0] * d_in,
                gate_pt[1] + tangent[1] * u_tan + inland[1] * d_in,
            ]
        };

        let mut water_pieces = Vec::new();
        // 1. Narrow Golden-Gate / Sill entrance throat punching orthogonally through the coastal ridge!
        for step_g in 0..4 {
            let d_g = (-0.25 + 0.52 * step_g as f64) * ridge_w;
            let u_j = throat_hw * 0.22 * br.signed([3., step_g as f64]);
            water_pieces.push(lobe(
                at_local(u_j, d_g),
                [ridge_w * 0.46, throat_hw],
                in_ang + 0.14 * br.signed([4., step_g as f64]),
                seed.wrapping_add(101 + step_g as u64 + b_idx as u64 * 37),
                0.22,
            ));
        }

        // 2. Select among 3 physical bottleneck-bay interior generators:
        //    0 -> Fault-Trough Twin-Lobed Parallel Bay (San Francisco / San Pablo + South Bay)
        //    1 -> Multi-Arm Branching Fjord-Sound (Puget Sound / Sydney Harbour)
        //    2 -> Rounded Lowland Spit-Gate Lagoon Bay (Port Phillip / Galveston)
        let generator = br.one_of([5., 0.], 3);
        let mut bay_islands = Vec::new();
        match generator {
            0 => {
                // Shore-parallel structural trough behind the coastal barrier ridge (North + South lobes + delta arm!)
                let d_axis = ridge_w * 1.58;
                let n_len = bay_hw * br.between([6., 0.], [1.45, 2.25]);
                let s_len = bay_hw * br.between([6., 1.], [1.15, 1.95]);
                for k_l in -3..=3 {
                    let t = k_l as f64 / 3.0;
                    let u_l = if t >= 0. { t * n_len } else { t * s_len };
                    let pinch = 0.72 + 0.36 * (std::f64::consts::PI * t).cos().abs();
                    let d_l = d_axis + ridge_w * 0.22 * br.signed([7., (k_l + 4) as f64]);
                    water_pieces.push(lobe(
                        at_local(u_l, d_l),
                        [bay_hw * 0.92 * pinch, bay_hw * 0.72 * pinch],
                        tan_ang + 0.18 * br.signed([8., (k_l + 4) as f64]),
                        seed.wrapping_add(211 + (k_l + 4) as u64 + b_idx as u64 * 53),
                        0.32,
                    ));
                }
                // Inner delta strait arm reaching further inland (Carquinez / Suisun)
                water_pieces.push(lobe(
                    at_local(n_len * 0.48, d_axis + bay_hw * 0.92),
                    [bay_hw * 0.88, bay_hw * 0.38],
                    in_ang + 0.25,
                    seed.wrapping_add(263 + b_idx as u64 * 53),
                    0.30,
                ));
                // Rocky bay island (Angel Island) standing inside the central bay behind the gate!
                let isle_r = (throat_hw * 0.62).max(mass_span * 0.006);
                bay_islands.push(lobe(
                    at_local(throat_hw * 0.75, ridge_w * 1.38),
                    [isle_r * 1.35, isle_r * 0.92],
                    tan_ang + 0.3,
                    seed.wrapping_add(293 + b_idx as u64 * 53),
                    0.28,
                ));
            }
            1 => {
                // Multi-fingered branching glacial fjord-sound behind a narrow entrance sill!
                for arm_i in 0..3 {
                    let ar = br.nth(30 + arm_i);
                    let fan_ang = in_ang + (arm_i as f64 - 1.0) * 0.68 + 0.18 * ar.signed([0., 0.]);
                    let mut cur = at_local(0., ridge_w * 1.25);
                    for s_i in 0..3 {
                        let w_a = bay_hw * (0.58 - 0.12 * s_i as f64);
                        let step_a = bay_hw * 0.78;
                        cur = [
                            cur[0] + step_a * fan_ang.cos(),
                            cur[1] + step_a * fan_ang.sin(),
                        ];
                        water_pieces.push(lobe(
                            cur,
                            [step_a * 0.88, w_a],
                            fan_ang + 0.15 * ar.signed([1., s_i as f64]),
                            seed.wrapping_add(317 + (arm_i * 7 + s_i) as u64),
                            0.30,
                        ));
                    }
                }
            }
            _ => {
                // Broad rounded Port-Phillip / Galveston lagoon-bay behind converging spit jaws!
                let c_bay = at_local(bay_hw * 0.15 * br.signed([9., 0.]), ridge_w * 1.72);
                water_pieces.push(lobe(
                    c_bay,
                    [bay_hw * 1.65, bay_hw * 1.22],
                    tan_ang + 0.25 * br.signed([9., 1.]),
                    seed.wrapping_add(401 + b_idx as u64 * 41),
                    0.34,
                ));
            }
        }

        let Some(mut bay_cut) = k.union_all(&water_pieces)? else {
            continue;
        };
        if !bay_islands.is_empty() {
            if let Some(isles) = k.union_all(&bay_islands)? {
                if let Some(trimmed) = k.overlay(&bay_cut, &isles, Overlay::Difference)? {
                    bay_cut = trimmed;
                }
            }
        }
        if let Some(carved) = k
            .overlay(&current, &bay_cut, Overlay::Difference)?
            .and_then(polygon)
        {
            current = carved;
        }
    }
    Ok(current)
}

/// The island chains a world raises: off its mainlands where ribbons of their crust stand
/// on the shelf, and in open water over plumes. Each takes the form of chain its ground
/// favours (`chain_form.rs`), and its islands are laid along its course by that form.
pub(super) fn islands(
    k: &dyn SpatialKernel,
    (coord, scale): (WorldFrame, Scale),
    seed: u64,
    c: &CoastControls,
    world: &mut Continents,
    (channel, great_cold): (Option<&Geometry>, &GreatCold),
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
        shown_m: crate::scale::ScaleContext::of(frame, scale, None, false, None).finest_m,
        great_cold,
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
/// The outer ring of the landmass's polygon with the longest shore, as points.
fn longest_shore(mass: &Landmass) -> Result<Option<Vec<Point>>, String> {
    let mut longest: (f64, Option<Vec<Point>>) = (0., None);
    for p in polygons(&mass.geometry)? {
        let ring: Vec<Point> = p[0].iter().map(|q| xy(*q)).collect();
        let len = perimeter(&ring);
        if len > longest.0 {
            longest = (len, Some(ring));
        }
    }
    Ok(longest.1)
}
fn perimeter(ring: &[Point]) -> f64 {
    ring.windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}
/// Points every `step` metres along a closed `ring` for `length` metres from the share
/// `start` of the way round it, each with the unit direction to its left.
fn walk_shore(ring: &[Point], start: f64, length: f64, step: f64) -> Vec<(Point, Point)> {
    let n = ring.len();
    let mut arcs = Vec::with_capacity(n);
    let mut total = 0.;
    for i in 0..n {
        arcs.push(total);
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        total += (b[0] - a[0]).hypot(b[1] - a[1]);
    }
    if total <= 0. || step <= 0. {
        return Vec::new();
    }
    let count = (length.min(total) / step).ceil() as usize;
    (0..=count)
        .map(|j| {
            let s = (start * total + j as f64 * length.min(total) / count.max(1) as f64)
                .rem_euclid(total);
            let i = arcs.partition_point(|&a| a <= s).max(1) - 1;
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let l = d[0].hypot(d[1]).max(1e-12);
            let t = ((s - arcs[i]) / l).clamp(0., 1.);
            ([a[0] + d[0] * t, a[1] + d[1] * t], [-d[1] / l, d[0] / l])
        })
        .collect()
}
struct Islands<'a> {
    coord: WorldFrame,
    k: &'a dyn SpatialKernel,
    frame: Bounds,
    seed: u64,
    c: &'a CoastControls,
    coast: &'a CoastIndex,
    draw: Chance,
    /// The finest length the map shows: no island is laid finer.
    shown_m: f64,
    great_cold: &'a GreatCold,
}
impl Islands<'_> {
    fn cold(&self, p: Point) -> Option<f64> {
        let g = self.coord.geography?;
        Some(self.great_cold.air_c(g.latitude(self.coord.bounds, p[1])))
    }
    /// The form drawn for a chain raised on `setting` at `p`, `size` metres across.
    fn form(
        &self,
        id: Id,
        setting: ChainSetting,
        p: Point,
        size: f64,
    ) -> Option<&'static ChainFormFacts> {
        let ground = ChainGround {
            setting,
            cold_c: self.cold(p),
            size_m: size,
            finest_m: self.shown_m,
        };
        Chance::for_seed(self.seed, "continents.chain.form")
            .about(&id.to_bytes())
            .item(&CHAIN_FORMS, [0., 0.], &ground)
    }
    /// The islands of a raised chain that have room: in open water clear of every shore
    /// by half their width, and inside the map. Each starts as a smooth ellipse whose
    /// shoreline [`Continents::shape_coasts`] shapes immediately afterwards with
    /// [`super::coast_form::COAST_FORMS`].
    fn laid(&self, raised: &chain::Raised) -> Result<Vec<Geometry>, String> {
        let mut out = Vec::new();
        let step = (self.shown_m / 2.).max(50.);
        for island in &raised.islands {
            if self.coord.margin(island.centre) <= island.long {
                continue;
            }
            let mut room = true;
            for p in chain::rim(island) {
                if self.coast.distance(p)? > -island.wide / 2. {
                    room = false;
                    break;
                }
            }
            if !room {
                continue;
            }
            let mut ring: Vec<Position> = atlas_chance::profile::outline(island, step)
                .into_iter()
                .map(Position::XY)
                .collect();
            if let Some(&first) = ring.first() {
                ring.push(first);
                out.push(Geometry::Polygon {
                    coordinates: vec![ring],
                });
            }
        }
        Ok(out)
    }
    fn shelf_chains(&self, world: &Continents, groups: &mut Vec<Landmass>) -> Result<(), String> {
        let Islands {
            k,
            frame,
            seed,
            c,
            coast,
            draw,
            ..
        } = *self;
        // Chains stand on the shelf off a mainland: ribbons of its crust, sand heaped
        // along it, its drowned hills, or the volcanoes of an arc behind a trench.
        for mass in &world.land {
            let site = draw.about(&mass.id.to_bytes());
            if site.indexed(0) >= c.fragmentation * 1.65 {
                continue;
            }
            let Some(ring) = longest_shore(mass)? else {
                continue;
            };
            let perimeter = perimeter(&ring);
            let spacing = (k.area(&mass.geometry)?.sqrt() * 0.053).min(span(frame) * 0.033);
            let size = 2. * spacing;
            let length = (5 + site.one_of([2., 0.], 9)) as f64 * spacing * 1.8;
            let start = site.indexed(1);
            let id = Id::v5(mass.id, b"shelf fragments");
            let setting = match mass.origin {
                LandOrigin::Rifted { .. } => ChainSetting::RiftedShelf,
                _ => ChainSetting::ContinentalShelf,
            };
            let middle = walk_shore(&ring, start + length / 2. / perimeter, 0., 1.);
            let Some(&(mid, _)) = middle.first() else {
                continue;
            };
            let Some(form) = self.form(id, setting, mid, size) else {
                continue;
            };
            let reach = length * form.course.reach;
            let mut shore = walk_shore(&ring, start, reach, (size / 4.).min(reach / 32.));
            // The sea lies on one side of the whole ring; turn the normals toward it.
            let probe = |(p, d): (Point, Point), sign: f64| {
                coast.distance([p[0] + sign * d[0] * spacing, p[1] + sign * d[1] * spacing])
            };
            let Some(&mid) = shore.get(shore.len() / 2) else {
                continue;
            };
            let sign = if probe(mid, 1.)? < 0. {
                1.
            } else if probe(mid, -1.)? < 0. {
                -1.
            } else {
                continue;
            };
            for (_, d) in &mut shore {
                *d = [d[0] * sign, d[1] * sign];
            }
            let measure = chain::Measure {
                size,
                length: reach,
                finest: self.shown_m,
            };
            let chance = Chance::for_seed(seed, "continents.chain").about(&id.to_bytes());
            let Some(raised) = chain::raise(
                &chain::Site::Offshore(shore),
                &form.plan(c.roughness / CoastControls::default().roughness),
                measure,
                chance,
            ) else {
                continue;
            };
            let islands = self.laid(&raised)?;
            if islands.len() >= 2 {
                if let Some(geometry) = k.union_all(&islands)? {
                    groups.push(Landmass {
                        id,
                        origin: LandOrigin::ShelfChain { mainland: mass.id },
                        geometry,
                        pinned: false,
                        reaches: Vec::new(),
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
            ..
        } = *self;
        // A plume raises a chain in open water: a track of volcanoes the plate carried
        // off it, the youngest at its head, or in a warm sea an atoll on the one it sank.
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
            let id = Id::v5(Id::from_name("oceanic plume"), &plume.seed().to_be_bytes());
            let size = 2. * radius;
            let Some(form) = self.form(id, ChainSetting::OpenOcean, head, size) else {
                continue;
            };
            let heading = plume.angle([5., 0.]);
            let raised = chain::raise(
                &chain::Site::Plume { head, heading },
                &form.plan(c.roughness / CoastControls::default().roughness),
                chain::Measure {
                    size,
                    // The track the plate carried off the plume: eight volcanoes spaced
                    // as they rise.
                    length: 8. * 2.8 * radius,
                    finest: self.shown_m,
                },
                Chance::for_seed(seed, "continents.chain").about(&id.to_bytes()),
            );
            let Some(raised) = raised else { continue };
            let islands = self.laid(&raised)?;
            if islands.is_empty() {
                continue;
            }
            let track = if raised.closed {
                vec![
                    head,
                    [
                        head[0] + heading.cos() * size,
                        head[1] + heading.sin() * size,
                    ],
                ]
            } else {
                raised.course.clone()
            };
            if let Some(geometry) = k.union_all(&islands)? {
                groups.push(Landmass {
                    id,
                    origin: LandOrigin::OceanicIsland { track, radius },
                    geometry,
                    pinned: false,
                    reaches: Vec::new(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_map::regions::rectangle;
    use atlas_spatial::geometry::NativeGeos;

    fn open(_: &Geometry) -> Result<bool, String> {
        Ok(true)
    }

    /// The widest water between any two of the parts.
    fn widest_gap(k: &NativeGeos, parts: &Geometry) -> f64 {
        let blocks: Vec<_> = polygons(parts)
            .unwrap()
            .iter()
            .map(|p| Geometry::Polygon {
                coordinates: p.clone(),
            })
            .collect();
        let mut widest = 0_f64;
        for (i, a) in blocks.iter().enumerate() {
            for b in &blocks[i + 1..] {
                widest = widest.max(k.distance(a, b).unwrap());
            }
        }
        widest
    }

    /// How many guides there are and how many bend away from their chord.
    fn bent_guides(k: &NativeGeos, axis: &Geometry) -> (usize, usize) {
        let lines = crate::spatial::trace_paths(axis);
        let bent = lines
            .iter()
            .filter(|line| {
                let [a, b] = [line[0], line[line.len() - 1]].map(xy);
                let chord = (b[0] - a[0]).hypot(b[1] - a[1]);
                let length = k
                    .length(&Geometry::LineString {
                        coordinates: (*line).clone(),
                    })
                    .unwrap();
                length > 1.02 * chord
            })
            .count();
        (lines.len(), bent)
    }

    #[test]
    fn extension_drifts_blocks_across_an_ocean_along_an_irregular_break() {
        let k = NativeGeos::new(0.01).unwrap();
        let land = rectangle(Bounds(0., 0., 2_000_000., 1_000_000.));
        let extent = 2_000_000_f64.hypot(1_000_000.);
        let (mut widest, mut breaks, mut bent) = (0_f64, 0, 0);
        for seed in [3, 5, 7, 11, 13, 17] {
            let (parts, origin) = rift(&k, land.clone(), seed, 1., &open).unwrap();
            if let LandOrigin::Rifted { axis, .. } = origin {
                widest = widest.max(widest_gap(&k, &parts));
                let (n, b) = bent_guides(&k, &axis);
                breaks += n;
                bent += b;
            }
        }
        // The widest narrow rift is about a tenth of the mainland's extent.
        assert!(widest > 0.11 * extent, "widest opening {}", widest / extent);
        assert!(
            breaks > 0 && bent * 3 >= breaks * 2,
            "{bent} of {breaks} breaks bend"
        );
        // With no room anywhere, nothing detaches.
        for seed in [3, 5, 7] {
            let (parts, origin) = rift(&k, land.clone(), seed, 1., &|_| Ok(false)).unwrap();
            assert!(matches!(origin, LandOrigin::Continental));
            assert_eq!(polygons(&parts).unwrap().len(), 1);
        }
    }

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
        let (whole, _) = rift(&k, land.clone(), 11, 0., &open).unwrap();
        assert_eq!(polygons(&whole).unwrap().len(), 1);
        let compact = rectangle(Bounds(0., 0., area.sqrt(), area.sqrt()));
        let breaks_at_moderate_extension = |shape: &Geometry| {
            [11, 13, 17, 41]
                .into_iter()
                .filter(|&seed| {
                    let (_, origin) = rift(&k, shape.clone(), seed, 0.45, &open).unwrap();
                    matches!(origin, LandOrigin::Rifted { .. })
                })
                .count()
        };
        assert!(breaks_at_moderate_extension(&land) > breaks_at_moderate_extension(&compact));
        let mut necks = 0;
        for seed in [11, 13, 17, 41] {
            let (parts, origin) = rift(&k, land.clone(), seed, 1., &open).unwrap();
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
