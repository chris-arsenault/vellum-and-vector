//! NameForge's character chains, trained from the complete atlas place corpora.
use crate::random::Random;
use std::{collections::BTreeMap, io};

pub struct Model {
    order: usize,
    transitions: BTreeMap<String, Vec<(char, f64)>>,
}
impl Model {
    pub fn train(samples: &str, order: usize) -> io::Result<Self> {
        if order == 0 {
            return Err(io::Error::other("Markov order must be positive"));
        }
        let mut transitions: BTreeMap<String, Vec<(char, f64)>> = BTreeMap::new();
        for sample in samples.split_whitespace() {
            if sample.contains(['^', '$']) {
                return Err(io::Error::other("Name contains a Markov boundary marker"));
            }
            if sample.chars().count() < 2 {
                continue;
            }
            let padded: Vec<_> = format!("{}{}$", "^".repeat(order), sample.to_lowercase())
                .chars()
                .collect();
            for window in padded.windows(order + 1) {
                let row = transitions
                    .entry(window[..order].iter().collect())
                    .or_default();
                let character = window[order];
                match row.iter_mut().find(|(held, _)| *held == character) {
                    Some((_, count)) => *count += 1.0,
                    None => row.push((character, 1.0)),
                }
            }
        }
        if transitions.is_empty() {
            return Err(io::Error::other("Markov training has no usable names"));
        }
        Ok(Self { order, transitions })
    }
    fn attempt(&self, random: &mut Random, maximum: usize) -> Option<String> {
        let mut state = "^".repeat(self.order);
        let mut word = String::new();
        for _ in 0..=maximum {
            let row = self.transitions.get(&state)?;
            let weights: Vec<_> = row.iter().map(|(_, count)| *count).collect();
            let next = row[random.weighted(&weights)?].0;
            if next == '$' {
                return Some(word);
            }
            word.push(next);
            state = state.chars().skip(1).chain([next]).collect();
        }
        None
    }
    pub fn generate(
        &self,
        random: &mut Random,
        minimum: usize,
        maximum: usize,
    ) -> io::Result<String> {
        if minimum == 0 || maximum < minimum {
            return Err(io::Error::other("Invalid Markov name length interval"));
        }
        for _ in 0..128 {
            if let Some(word) = self.attempt(random, maximum) {
                if word.chars().count() >= minimum {
                    return Ok(word);
                }
            }
        }
        Err(io::Error::other(
            "Markov model could not finish a name in the requested length interval",
        ))
    }

    /// Interpolate multiple same-order Markov models by first normalizing every state's
    /// transition row to probabilities (`sum = 1.0`), then weighting by `models`. Corpus
    /// size never biases the blended transition probabilities.
    pub fn blend(models: &[(&Self, f64)]) -> io::Result<Self> {
        let valid: Vec<(&Self, f64)> = models
            .iter()
            .copied()
            .filter(|(_, w)| w.is_finite() && *w > 0.0)
            .collect();
        if valid.is_empty() {
            return Err(io::Error::other(
                "Markov blend needs at least one positive weight",
            ));
        }
        let order = valid[0].0.order;
        if valid.iter().any(|(m, _)| m.order != order) {
            return Err(io::Error::other(
                "Markov blend requires identical model orders",
            ));
        }
        let total_w: f64 = valid.iter().map(|(_, w)| *w).sum();
        let mut transitions: BTreeMap<String, Vec<(char, f64)>> = BTreeMap::new();
        for (model, weight) in valid {
            let norm_w = weight / total_w;
            for (state, row) in &model.transitions {
                let row_sum: f64 = row.iter().map(|(_, c)| *c).sum();
                if row_sum <= 0.0 {
                    continue;
                }
                let entry = transitions.entry(state.clone()).or_default();
                for &(ch, count) in row {
                    let contrib = (count / row_sum) * norm_w;
                    match entry.iter_mut().find(|(held, _)| *held == ch) {
                        Some((_, w)) => *w += contrib,
                        None => entry.push((ch, contrib)),
                    }
                }
            }
        }
        Ok(Self { order, transitions })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finished_names_are_not_truncated() {
        let model = Model::train("Ashford", 3).unwrap();
        let mut random = Random::new("complete-name");
        assert_eq!(model.generate(&mut random, 7, 7).unwrap(), "ashford");
        assert!(model.generate(&mut random, 4, 6).is_err());
        assert!(Model::train("", 3).is_err());
        assert!(Model::train("Ashford", 0).is_err());
    }
}
