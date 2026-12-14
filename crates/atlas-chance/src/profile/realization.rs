//! One feature's own draw of a profile's character.
use crate::chance::Chance;

/// The character one feature takes from its profile: a set of named traits drawn once
/// for that feature and shared by every operation that shapes it.
///
/// Each trait is log-normal about one. Its log is `spread × (√c · z₀ + √(1−c) · zₙ)`,
/// where `z₀` is the feature's common factor, `zₙ` the trait's own standard normal draw and
/// `c` the coupling. At coupling nought the traits vary independently. As coupling rises,
/// a feature that draws more of one coupled trait draws more of the others: the
/// correlation between two traits with couplings c₁ and c₂ is √(c₁c₂). An unrelated
/// purpose draws from another name and is unchanged by these.
#[derive(Clone, Copy, Debug)]
pub struct Realization {
    chance: Chance,
}

impl Realization {
    /// `chance` names the profile's purpose about the feature's identity, as
    /// [`Chance::about`] gives it.
    pub const fn new(chance: Chance) -> Self {
        Self { chance }
    }
    /// The draws for one named part of the feature: its lattice, its noise.
    pub const fn part(&self, name: &str) -> Chance {
        Chance::named(self.chance.seed(), name)
    }
    /// A standard normal draw of this feature for `name`.
    pub fn latent(&self, name: &str) -> f64 {
        self.part(name).bell([0., 0.])
    }
    /// The trait `name`: one, scaled by `exp(spread × coupled normal)`.
    pub fn trait_factor(&self, name: &str, spread: f64, coupling: f64) -> f64 {
        let c = coupling.clamp(0., 1.);
        let z = c.sqrt() * self.latent("character") + (1. - c).sqrt() * self.latent(name);
        (spread * z).exp()
    }
    /// A direction in radians from nought to π, for an axis the feature keeps.
    pub fn axis(&self, name: &str) -> f64 {
        self.part(name).unit([0., 1.]) * std::f64::consts::PI
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traits(coupling: f64) -> (Vec<f64>, Vec<f64>) {
        (0..2_000)
            .map(|i| {
                let r = Realization::new(Chance::named(7, "test.profile").nth(i));
                (
                    r.trait_factor("a", 1., coupling).ln(),
                    r.trait_factor("b", 1., coupling).ln(),
                )
            })
            .unzip()
    }

    fn correlation(a: &[f64], b: &[f64]) -> f64 {
        let n = a.len() as f64;
        let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
        let cov: f64 = a.iter().zip(b).map(|(x, y)| (x - ma) * (y - mb)).sum();
        let va: f64 = a.iter().map(|x| (x - ma).powi(2)).sum();
        let vb: f64 = b.iter().map(|y| (y - mb).powi(2)).sum();
        cov / (va * vb).sqrt()
    }

    #[test]
    fn coupled_traits_move_together_and_uncoupled_traits_do_not() {
        let (a, b) = traits(0.8);
        assert!(correlation(&a, &b) > 0.7, "{}", correlation(&a, &b));
        let (a, b) = traits(0.);
        assert!(correlation(&a, &b).abs() < 0.1, "{}", correlation(&a, &b));
    }

    #[test]
    fn a_feature_keeps_its_character_and_another_feature_draws_its_own() {
        let one = Realization::new(Chance::named(7, "test.profile").about(b"one"));
        let again = Realization::new(Chance::named(7, "test.profile").about(b"one"));
        let other = Realization::new(Chance::named(7, "test.profile").about(b"two"));
        assert_eq!(
            one.trait_factor("a", 0.5, 0.5),
            again.trait_factor("a", 0.5, 0.5)
        );
        assert_ne!(
            one.trait_factor("a", 0.5, 0.5),
            other.trait_factor("a", 0.5, 0.5)
        );
    }
}
