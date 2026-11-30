//! Dataset-conditioned dyadic multiplicative cascades.
use super::{mix_bits, Field};
use crate::chance::Chance;

pub struct LognormalCascade;
impl LognormalCascade {
    /// One field-valued loading per level. Each child multiplies its parent's density
    /// by exp(s Z - s²/2), with a fresh standard normal Z keyed to its level and cell.
    /// Sample the loading at the child centre. For exogenous finite controls the
    /// expected multiplier is one. The mean field is evaluated at the output point.
    pub fn field<'a>(
        chance: Chance,
        origin: [f64; 2],
        first_cell_span: f64,
        mean: Field<'a>,
        loadings: impl IntoIterator<Item = Field<'a>>,
    ) -> Result<Field<'a>, &'static str> {
        if !first_cell_span.is_finite()
            || first_cell_span <= 0.
            || !origin.iter().all(|x| x.is_finite())
        {
            return Err("Cascade needs a finite origin and a positive first cell span");
        }
        let mut levels = Vec::new();
        let mut span = first_cell_span;
        for (level, loading) in loadings.into_iter().enumerate() {
            if span == 0. {
                return Err("Cascade subdivision underflows map coordinates");
            }
            levels.push((chance.nth(level as i32), span, loading));
            span *= 0.5;
        }
        Ok(Field::new(move |point| {
            let mut log_gain = 0.;
            for (seed, width, loading) in &levels {
                let xy =
                    std::array::from_fn::<_, 2, _>(|k| ((point[k] - origin[k]) / width).floor());
                if !xy.iter().all(|x| x.abs() < 2f64.powi(52)) {
                    return f64::NAN;
                }
                let center = std::array::from_fn(|k| origin[k] + (xy[k] + 0.5) * width);
                let s = loading.sample(center);
                let key = mix_bits(xy[0] as i64 as u64) ^ (xy[1] as i64 as u64);
                let z = seed.stream(key).normal_pair()[0];
                log_gain += s * (z - 0.5 * s);
            }
            mean.sample(point) * log_gain.exp()
        }))
    }
}
