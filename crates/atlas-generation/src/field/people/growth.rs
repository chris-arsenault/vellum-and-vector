//! What a City hands its people's pass: the ground the city's own steps last left.

/// The city as the people's pass finds it this turn.
pub struct Guidance {
    /// How near each cell stands to the city's principal roads, 0 to 1.
    pub road_access: Vec<f64>,
    pub crossings: Vec<crate::links::Link>,
    /// The template's weight at each cell; zero reserves it.
    pub weight: Vec<f64>,
    /// Each cell's draw from the city's prominent places and works, 0 to 1.
    pub places: Vec<f64>,
    /// The protection walls give each cell: every circuit round it, by the share of that
    /// circuit that stands.
    pub enclosed: Vec<f64>,
    /// The city's own seed, and which of the map's turns this is: the households' draws
    /// are made for both.
    pub seed: i32,
    pub turn: usize,
}

/// Travel benefits from roads most when both ends of the step are close to one.
pub(super) fn travel_friction(access: &[f64], a: usize, b: usize) -> f64 {
    1. - 0.5
        * access
            .get(a)
            .zip(access.get(b))
            .map_or(0., |(a, b)| a.min(*b))
            .powi(3)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_street_eases_the_step_along_it_and_no_street_changes_nothing() {
        let street = [1., 1., 0.];
        assert!(super::travel_friction(&street, 0, 1) < super::travel_friction(&street, 1, 2));
        assert_eq!(super::travel_friction(&[], 0, 1), 1.);
    }
}
