//! The ground a City's districts divide: where claims hold the land and more of it is
//! built than not, joined across bridges and kept apart from neighbouring settlements.
use super::{
    fields::{policy, position},
    geometry::pos,
    Urban,
};
use crate::spatial::{Overlay, SpatialKernel};
use crate::{atlas::state::State, features::Feature, field::geographic_contours};
use atlas_map::{
    regions::{parts, point},
    Geometry,
};
use std::io;

/// The built share from which ground belongs to a district: more of it built than not.
pub(super) const DISTRICT_BUILT: f64 = 0.5;
pub(super) struct SettlementGround {
    centre: atlas_map::Position,
    radius: f64,
    /// The settlement's own census.
    people: f64,
    /// Each neighbouring settlement's place and census.
    neighbours: Vec<(Geometry, f64)>,
}
/// The census a settlement record carries. A record without one counts as a single
/// household.
fn census(settlement: &Feature) -> f64 {
    ["settlementPopulation", "population"]
        .iter()
        .filter_map(|key| settlement.attributes.get(*key)?.as_f64())
        .find(|people| *people > 0.)
        .unwrap_or(5.)
}
/// How strongly a settlement of `people` draws ground `distance` away to itself: by its
/// size, falling with the square of the distance, as trade between two towns divides the
/// country between them. Ground within a quarter of it is at its door.
fn pull(people: f64, distance: f64, quarter: f64) -> f64 {
    people / distance.max(quarter).powi(2)
}
impl SettlementGround {
    pub(super) fn captured(state: &State) -> io::Result<Self> {
        let policy = policy(state)?;
        let city = crate::atlas::regional::city::captured_settlement(state)?;
        let radius = city
            .as_ref()
            .and_then(|f| f.attributes.get("builtKm2"))
            .and_then(serde_json::Value::as_f64)
            .filter(|&km2| km2 > 0.)
            .map_or(policy.quarter(), |km2| {
                (km2 * 1e6 / std::f64::consts::PI).sqrt()
            });
        let id = state.scope.city.as_ref().map(|c| c.settlement);
        let neighbours = super::values(state, "settlement")?
            .into_iter()
            .filter(|f| Some(f.id) != id && crate::field::poi::reads::inhabited(f))
            .map(|f| {
                let people = census(&f);
                (f.geometry, people)
            })
            .collect();
        Ok(Self {
            centre: pos(policy.site.centre),
            radius,
            people: city.as_ref().map_or(5., census),
            neighbours,
        })
    }
}

/// Whether a neighbouring settlement draws a body `distance` from the seat more strongly
/// than this settlement does. A city keeps a quarter that has grown to reach a village;
/// a town of like size keeps the ground nearer to itself.
fn drawn_away(
    kernel: &dyn SpatialKernel,
    body: &Geometry,
    distance: f64,
    settlement: &SettlementGround,
    quarter: f64,
) -> io::Result<bool> {
    let own = pull(settlement.people, distance, quarter);
    for (place, people) in &settlement.neighbours {
        let away = kernel.distance(body, place).map_err(io::Error::other)?;
        if pull(*people, away, quarter) > own {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Nearby occupied banks and banks connected by a surveyed bridge belong to one
/// settlement. The space used to find those neighbours stays outside its land.
pub(super) fn principal_ground(
    kernel: &dyn SpatialKernel,
    ground: &Geometry,
    settlement: &SettlementGround,
    quarter: f64,
    crossings: &[Geometry],
) -> io::Result<Option<Geometry>> {
    let mut joins = vec![ground.clone()];
    joins.extend_from_slice(crossings);
    let Some(joined) = kernel.union_all(&joins).map_err(io::Error::other)? else {
        return Ok(None);
    };
    let Some(neighborhoods) = kernel
        .buffer(&joined, quarter / 2.)
        .map_err(io::Error::other)?
    else {
        return Ok(None);
    };
    let seat = point(settlement.centre);
    let mut bodies = Vec::new();
    for area in parts(&neighborhoods) {
        if let Some(occupied) = kernel
            .overlay(ground, &area, Overlay::Intersection)
            .map_err(io::Error::other)?
            .and_then(atlas_map::regions::polygon)
        {
            let distance = kernel
                .distance(&occupied, &seat)
                .map_err(io::Error::other)?;
            bodies.push((occupied, distance));
        }
    }
    // The body nearest the seat, within the settlement's own radius, is the settlement's
    // whoever its neighbours are: the seat may stand on a court inside it, and a small town
    // beside a great one still has its own ground.
    let home = bodies
        .iter()
        .map(|(_, distance)| *distance)
        .fold(f64::INFINITY, f64::min)
        .min(settlement.radius);
    let mut settled = Vec::new();
    let mut principal = None;
    let mut best = 0.;
    for (occupied, distance) in bodies {
        let m2 = kernel.area(&occupied).map_err(io::Error::other)?;
        if distance > home && drawn_away(kernel, &occupied, distance, settlement, quarter)? {
            continue;
        }
        if distance <= settlement.radius {
            settled.push(occupied);
            continue;
        }
        let score = m2 / (1. + distance / quarter).powi(2);
        if score > best {
            best = score;
            principal = Some(occupied);
        }
    }
    if settled.is_empty() {
        return Ok(principal);
    }
    kernel.union_all(&settled).map_err(io::Error::other)
}

pub(super) fn crossings(u: &Urban, mesh: &crate::lattice::TriangularLattice) -> Vec<Geometry> {
    u.bridge_links(mesh)
        .into_iter()
        .map(|deck| super::geometry::line(&[position(mesh, deck.a), position(mesh, deck.b)]))
        .collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod district_ground_tests {
    use super::super::Element;
    use super::*;
    use atlas_map::{regions::rectangle, Bounds, Position};

    #[test]
    fn district_ground_is_claimed_and_mostly_built() {
        let housing = super::super::fields::Claims {
            home: 0.7,
            people: 1400.,
            built: 0.9,
            ..Default::default()
        };
        let farmland = super::super::fields::Claims {
            home: 0.02,
            people: 30.,
            farm: 0.65,
            ..Default::default()
        };
        let eligible = |claim: super::super::fields::Claims| {
            let occupied = occupation(claim, 0.4, true);
            district_margin(occupied, 1., claim.built) > 0.
        };
        assert!(eligible(housing));
        assert!(!eligible(farmland));
        // People on ground that is mostly open do not make it a district.
        assert!(!eligible(super::super::fields::Claims {
            built: 0.2,
            ..housing
        }));
        assert!(!eligible(super::super::fields::Claims {
            reserved: true,
            ..housing
        }));
    }

    #[test]
    fn principal_city_keeps_detached_homes_and_a_bridged_bank_without_taking_a_neighboring_town() {
        let k = atlas_gis::geometry::NativeGeos::new(0.001).unwrap();
        let a = rectangle(Bounds(-70., -40., 60., 40.));
        let b = rectangle(Bounds(240., -40., 340., 40.));
        let detached = rectangle(Bounds(-15., 105., 15., 135.));
        let other_town = rectangle(Bounds(480., -40., 560., 40.));
        let ground = k.union_all(&[a, b, detached, other_town]).unwrap().unwrap();
        let settlement = SettlementGround {
            centre: Position::xy(0., 0.),
            radius: 150.,
            people: 2_000.,
            neighbours: vec![(point(Position::xy(520., 0.)), 1_500.)],
        };
        let sites = [[0., 0.], [290., 0.], [0., 120.], [520., 0.], [150., 0.]].map(pos);
        let membership = |crossings: &[Geometry]| {
            let g = principal_ground(&k, &ground, &settlement, 30., crossings)
                .unwrap()
                .unwrap();
            k.covers_points(&g, &sites).unwrap()
        };
        assert_eq!(membership(&[]), [true, false, true, false, false]);
        let mesh = crate::lattice::WorldLatticeOptions::default()
            .build(Bounds(-150., -150., 750., 200.), 100., 0., |_, _| true)
            .unwrap();
        let mut u = Urban::default();
        let deck = super::super::geometry::line(&[[50., 0.], [250., 0.]]);
        let mut bridge = Element::way(deck, "thoroughfare", "Avenue", 8.);
        bridge.attributes.insert(
            "roadFeatures".into(),
            serde_json::json!([{"kind":"bridge", "segment":0}]),
        );
        u.routes.push(bridge);
        assert_eq!(
            membership(&crossings(&u, &mesh)),
            [true, true, true, false, false]
        );
    }

    #[test]
    fn built_bodies_go_to_the_settlement_whose_people_draw_them_most() {
        let k = atlas_gis::geometry::NativeGeos::new(0.001).unwrap();
        // The seat stands on an open court. Its home quarter lies to the west, a second
        // quarter to the east with a hamlet's marker inside it, and a third body further
        // east round another settlement's marker. A quarter is 300 m.
        let home = rectangle(Bounds(-2_000., -400., -350., 400.));
        let east = rectangle(Bounds(500., -400., 2_000., 400.));
        let far = rectangle(Bounds(3_000., -300., 3_600., 300.));
        let ground = k.union_all(&[home, east, far]).unwrap().unwrap();
        let sites = [[-1_000., 0.], [1_000., 0.], [3_300., 0.]].map(pos);
        let hamlet = point(Position::xy(1_500., 0.));
        let other = point(Position::xy(3_300., 0.));
        let membership = |people: f64, neighbours: Vec<(Geometry, f64)>| {
            let settlement = SettlementGround {
                centre: Position::xy(0., 0.),
                radius: 4_000.,
                people,
                neighbours,
            };
            let g = principal_ground(&k, &ground, &settlement, 300., &[])
                .unwrap()
                .unwrap();
            k.covers_points(&g, &sites).unwrap()
        };
        // A city keeps the quarter a hamlet stands in; a town of its own size keeps its
        // ground.
        let town = vec![(hamlet.clone(), 400.), (other.clone(), 150_000.)];
        assert_eq!(membership(200_000., town), [true, true, false]);
        // A village the city has grown to reach becomes one of its quarters.
        let village = vec![(hamlet.clone(), 400.), (other.clone(), 500.)];
        assert_eq!(membership(200_000., village), [true, true, true]);
        // Places of like size divide the ground between them by distance.
        let peers = vec![(hamlet.clone(), 600.), (other.clone(), 600.)];
        assert_eq!(membership(600., peers), [true, false, false]);
        // A small town keeps its home body with a great neighbour's marker inside it.
        let great = vec![
            (point(Position::xy(-1_200., 0.)), 20_000.),
            (hamlet, 400.),
            (other, 20_000.),
        ];
        assert_eq!(membership(800., great), [true, false, false]);
    }
}

pub(super) fn contour(state: &State, values: &[f64], level: f64) -> io::Result<Option<Geometry>> {
    let members: Vec<_> = values
        .iter()
        .enumerate()
        .filter_map(|(i, v)| (*v > level).then_some(i))
        .collect();
    if members.is_empty() {
        return Ok(None);
    }
    let shape = geographic_contours::membership(state, &members, &|i| Ok(0.5 + values[i] - level))?;
    geographic_contours::clip(state, shape)
}

/// Hands the turn's walls to the map, then finds the ground the city's districts divide.
pub(super) fn develop(
    state: &mut State,
    u: &mut Urban,
    frame: &Geometry,
    reserved: &[Feature],
) -> io::Result<()> {
    state.regional.as_mut().unwrap().city.walls = std::mem::take(&mut u.defense);
    let margins = district_margins(u);
    districtable_ground(state, u, frame, reserved, &margins)
}

/// Each cell's district margin, from the claims summary. The interior prior counts only
/// where people or buildings already hold the ground.
fn district_margins(u: &Urban) -> Vec<f64> {
    let fields = &u.fields;
    fields
        .claims
        .iter()
        .enumerate()
        .map(|(c, x)| {
            let occupied = occupation(*x, fields.access[c], fields.inside[c]);
            let demand = if x.reserved || x.people + x.built <= 0. {
                0.
            } else {
                fields.stencil[c]
            };
            district_margin(occupied, demand, x.built)
        })
        .collect()
}

/// How firmly claims hold a cell: its homes, more so beside a road, its work and above all
/// its buildings, less where farms or ruins take the ground. Reserved ground and ground
/// outside the map's frame are not held.
fn occupation(x: super::fields::Claims, access: f64, inside: bool) -> f64 {
    if x.reserved || !inside {
        return 0.;
    }
    let reserve = 1. + x.farm * 2. + x.ruin * 3.;
    (x.home * (0.70 + 0.42 * access) + x.work * 0.65 + x.built * 3.) / reserve
}

// owner-direction(2026-11-27): city districts should have near 100 percent urban coverage
/// Ground belongs to a district where claims occupy it and more of it is built than not.
/// The interior prior strengthens local claims; it cannot claim unoccupied land on its own.
fn district_margin(occupied: f64, demand: f64, built: f64) -> f64 {
    (occupied + 1.25 * demand * occupied.min(1.) - 0.68).min(built - DISTRICT_BUILT)
}

fn union(k: &dyn SpatialKernel, shapes: &[Geometry]) -> io::Result<Option<Geometry>> {
    if shapes.is_empty() {
        return Ok(None);
    }
    k.union_all(shapes).map_err(io::Error::other)
}

fn districtable_ground(
    state: &State,
    u: &mut Urban,
    frame: &Geometry,
    reserved: &[Feature],
    main: &[f64],
) -> io::Result<()> {
    let k = state.spatial.as_ref();
    let mesh = state.field().mesh();
    let template = policy(state)?;
    u.domain = None;
    if let Some(shape) = contour(state, main, 0.)? {
        let reach = template.quarter().max(mesh.spacing()) * 0.60;
        if let Some(expanded) = k.buffer(&shape, reach).map_err(io::Error::other)? {
            if let Some(closed) = k.buffer(&expanded, -reach).map_err(io::Error::other)? {
                let mut settled = Vec::new();
                for g in parts(&closed) {
                    if k.relation(
                        &g,
                        state.scope.settled_outline(),
                        crate::spatial::Predicate::Intersects,
                    )
                    .map_err(io::Error::other)?
                    {
                        settled.push(g);
                    }
                }
                if let Some(occupied) = union(k, &settled)? {
                    u.domain = principal_ground(
                        k,
                        &occupied,
                        &SettlementGround::captured(state)?,
                        template.quarter(),
                        &crossings(u, mesh),
                    )?;
                }
            }
        }
    }
    if let Some(g) = u.domain.take() {
        // Reserved places and protected ground stay outside the districts.
        let mut holes: Vec<_> = reserved.iter().map(|f| f.geometry.clone()).collect();
        let protected: Vec<_> = u
            .fields
            .claims
            .iter()
            .map(|claim| f64::from(claim.reserved as u8))
            .collect();
        holes.extend(contour(state, &protected, 0.5)?);
        let reserve = union(k, &holes)?;
        let core = k
            .overlay(&g, frame, crate::spatial::Overlay::Intersection)
            .map_err(io::Error::other)?;
        let eligible = match (core, reserve) {
            (Some(g), Some(h)) => k
                .overlay(&g, &h, crate::spatial::Overlay::Difference)
                .map_err(io::Error::other)?,
            (g, _) => g,
        };
        if let Some(land) = eligible {
            // A park or public court may cut the principal settlement in two.
            // Both inhabited banks still need districts.
            u.domain = union(k, &parts(&land))?;
        }
    }
    Ok(())
}
