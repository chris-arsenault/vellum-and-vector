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
