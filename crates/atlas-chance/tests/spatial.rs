use atlas_chance::{
    chance::{sampled_band, seep, Chance, Front},
    noise::PeriodicFrame,
};

#[test]
fn a_periodic_noise_field_wraps_in_its_own_frame_and_filters_unresolved_bands() {
    let periodic = PeriodicFrame {
        width: 1200.,
        origin: [100., 50.],
    };
    let field = Chance::named(17, "geology.test").noise(450., 4);
    let value = field.across(&periodic, [130., 240.]);
    assert_eq!(value, field.on(&periodic, [30., 190.]));
    assert_eq!(value, field.across(&periodic, [1330., 240.]));
    let p = [2.5, -17.25];
    assert_eq!(sampled_band(87, p, 4., 8.), 0.);
    assert!(sampled_band(87, p, 64., 8.).abs() > 0.01);
}

#[test]
fn spreading_uses_the_available_paths_and_physical_distances_of_an_irregular_network() {
    let graph = [
        vec![(1, 2.), (2, 4.), (3, 3.)],
        vec![(0, 2.)],
        vec![(0, 4.)],
        vec![(0, 3.)],
    ];
    let front = Front {
        chance: Chance::named(12, "lava"),
        roughness: 0.,
    };
    let arrival = front.arrivals(&graph[..], &[1], 5., |_, to| (to != 3).then_some(1.));
    assert_eq!(arrival, [2., 0., f64::INFINITY, f64::INFINITY]);
    let mut amount = [9., 0., 0., 0.];
    seep(
        &graph[..],
        &mut amount,
        1.,
        |i| if i == 3 { 0. } else { 1. },
    );
    assert_eq!(amount, [3., 3., 3., 0.]);
}

/// A patch takes the cells nearest its source first, as many as asked, and only ground it
/// can cross; it stops short where that ground runs out.
#[test]
fn a_patch_grows_nearest_first_to_its_size_over_ground_it_can_cross() {
    let graph = [
        vec![(1, 1.)],
        vec![(0, 1.), (2, 1.)],
        vec![(1, 1.), (3, 1.)],
        vec![(2, 1.), (4, 1.)],
        vec![(3, 1.)],
    ];
    let front = Front {
        chance: Chance::named(4, "patch"),
        roughness: 0.,
    };
    let mut three = front.patch(&graph[..], 2, 3, |_, _| Some(1.));
    assert_eq!(three[0], 2);
    three.sort_unstable();
    assert_eq!(three, [1, 2, 3]);
    let walled = front.patch(&graph[..], 2, 5, |_, to| (to != 3).then_some(1.));
    assert_eq!(walled, [2, 1, 0]);
}
/// Sources that set out late arrive late: a cell takes the earliest arrival, so a near
/// source that starts late can lose the cell to a far one that started early.
#[test]
fn a_late_source_loses_ground_to_an_early_one() {
    // A line of five cells, one apart.
    let graph = [
        vec![(1, 1.)],
        vec![(0, 1.), (2, 1.)],
        vec![(1, 1.), (3, 1.)],
        vec![(2, 1.), (4, 1.)],
        vec![(3, 1.)],
    ];
    let front = Front {
        chance: Chance::named(3, "late"),
        roughness: 0.,
    };
    let arrival = front.arrivals_from(&graph[..], &[(0, 0.), (4, 3.)], 10., |_, _| Some(1.));
    assert_eq!(arrival, [0., 1., 2., 3., 3.]);
}
