use super::country::{Country, Living, Mode};
use super::network::Network;
use super::*;
use crate::ecology::{Landscape, Soils, Water};
use atlas_gis::geometry::NativeGeos;
mod works;

fn domain<'a>(
    k: &'a dyn SpatialKernel,
    inputs: &'a CivilInputs<'a>,
    frame: Bounds,
    detail: Detail,
) -> Domain<'a> {
    let outline = rectangle(frame);
    Domain {
        kernel: k,
        frame,
        detail,
        lineage: Lineage::of_world(42),
        inputs,
        land: Some(k.prepare_area(&outline).unwrap()),
        outline,
        water: k
            .index(
                &inputs
                    .rivers
                    .iter()
                    .map(|r| r.geometry.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        height: Box::new(|_| Ok(100.)),
        wrap: None,
    }
}
/// Four towns of a region, each with a small built ground.
fn small_network() -> Settlements {
    let town = |name: &str, p: Point| Settlement {
        name: Some(name.into()),
        census: Some(4_000),
        ..Settlement::new(
            Id::from_name(name),
            p,
            rectangle(Bounds(p[0] - 60., p[1] - 60., p[0] + 60., p[1] + 60.)),
        )
    };
    Settlements::of(vec![
        town("Estuary", [2000., 4200.]),
        town("Mines", [7600., 3800.]),
        town("Fields", [4500., 8000.]),
        town("Landing", [8500., 8500.]),
    ])
}

/// A strip of `cols` by `rows` stations two kilometres apart.
fn strip(cols: usize, rows: usize) -> Landscape {
    Landscape::flat(cols, rows, 2_000.)
}

/// Boats carry a load down a navigable river for a fraction of what carts cost on the
/// bank beside it, and upstream for more than downstream; a steep ridge costs walkers
/// far more than level ground.
#[test]
fn travel_costs_follow_the_way_of_travelling_and_the_grade() {
    let k = NativeGeos::new(0.001).unwrap();
    let mut land = strip(30, 3);
    for x in 0..30 {
        land.water[30 + x] = Water::Channel;
        for y in 0..3 {
            land.height[y * 30 + x] = 400. - 10. * x as f32;
        }
    }
    let soils = Soils::default();
    let mut c = Country::laid(&k, &land, &soils).unwrap();
    for x in 0..30 {
        c.discharge[30 + x] = 800.;
    }
    c.relink();
    let (west, east) = (30, 59);
    let by_boat = c.reach(&[(west, 0.)], f64::INFINITY, &|_| true).cost[east];
    let by_cart = c
        .reach(&[(0, 0.)], f64::INFINITY, &|l| l.mode == Mode::Land)
        .cost[29];
    assert!(
        by_boat * 4. < by_cart,
        "downstream {by_boat:.0} against the bank {by_cart:.0}"
    );
    let upstream = c.reach(&[(east, 0.)], f64::INFINITY, &|_| true).cost[west];
    assert!(
        upstream > by_boat * 1.5,
        "upstream {upstream:.0} against downstream {by_boat:.0}"
    );

    let mut ridge = strip(30, 1);
    for (x, h) in ridge.height.iter_mut().enumerate() {
        *h = if x % 2 == 0 { 100. } else { 700. };
    }
    let flat = strip(30, 1);
    let rough = Country::laid(&k, &ridge, &soils).unwrap();
    let level = Country::laid(&k, &flat, &soils).unwrap();
    let over = rough.reach(&[(0, 0.)], f64::INFINITY, &|_| true).cost[29];
    let across = level.reach(&[(0, 0.)], f64::INFINITY, &|_| true).cost[29];
    assert!(
        over > 2. * across,
        "ridge {over:.0} against level {across:.0}"
    );
}

/// Neighbouring places are joined directly; a journey between places further apart
/// runs through the ones between.
#[test]
fn journeys_run_through_the_places_between() {
    let k = NativeGeos::new(0.001).unwrap();
    let land = strip(40, 3);
    let soils = Soils::default();
    let c = Country::laid(&k, &land, &soils).unwrap();
    let net = Network::build(&c, vec![40 + 2, 40 + 20, 40 + 37], &|_| true);
    let joined = |a: usize, b: usize| net.edges.iter().any(|e| (e.a, e.b) == (a.min(b), a.max(b)));
    assert!(joined(0, 1) && joined(1, 2), "neighbours are joined");
    assert!(
        !joined(0, 2),
        "the far places are not joined past the middle one"
    );
    let trip = net.journeys(0, &|_| true);
    assert_eq!(
        trip.route(&net, 2).len(),
        2,
        "the journey passes the middle place"
    );
    assert!(net.edges.iter().all(|e| e.mode() == Mode::Land));
    let _ = Living::Cultivation;
}
