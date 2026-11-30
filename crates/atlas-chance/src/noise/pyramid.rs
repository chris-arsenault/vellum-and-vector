//! Conditional sampling of coarse structure followed by local residual texture.
use super::PatchPrior;
use crate::chance::Chance;

pub struct PatchPyramid {
    bands: Vec<PatchPrior>,
}

/// Average pixels in each disjoint 2×2 block. An observed average is known
/// only if every contributing pixel is known, including at odd-sized edges.
fn reduce(values: &[Option<f64>], width: usize) -> Vec<Option<f64>> {
    let height = values.len() / width;
    let mut coarse = Vec::with_capacity(width.div_ceil(2) * height.div_ceil(2));
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let (rows, cols) = ((height - y).min(2), (width - x).min(2));
            let mut sum = Some(0.);
            for j in 0..rows {
                for i in 0..cols {
                    sum = sum
                        .zip(values[(y + j) * width + x + i])
                        .map(|(a, b)| a + b / (rows * cols) as f64);
                }
            }
            coarse.push(sum);
        }
    }
    coarse
}

/// Linearly interpolate between actual block centres. The last block of an
/// odd-sized axis can be just one pixel wide.
fn axis(i: usize, fine: usize) -> (usize, usize, f64) {
    let last = fine.div_ceil(2) - 1;
    let left = i.saturating_sub(1) / 2;
    let right = (left + 1).min(last);
    let centre = |j: usize| (2 * j) as f64 + if 2 * j + 1 < fine { 0.5 } else { 0. };
    let t = if left == right {
        0.
    } else {
        ((i as f64 - centre(left)) / (centre(right) - centre(left))).clamp(0., 1.)
    };
    (left, right, t)
}
fn expand(values: &[f64], width: usize, height: usize) -> Vec<f64> {
    let stride = width.div_ceil(2);
    let mut fine = Vec::with_capacity(width * height);
    for y in 0..height {
        let (a, b, t) = axis(y, height);
        for x in 0..width {
            let (i, j, u) = axis(x, width);
            let row = |k: usize| (1. - u) * values[k * stride + i] + u * values[k * stride + j];
            fine.push((1. - t) * row(a) + t * row(b));
        }
    }
    fine
}

impl PatchPyramid {
    /// Learn patch dictionaries for the coarsest signal and each finer residual.
    /// Each additional level doubles a patch's linear support in original pixels.
    pub fn from_exemplar(
        data: &[f64],
        mut width: usize,
        side: usize,
        mut stride: usize,
        levels: usize,
    ) -> Result<Self, &'static str> {
        if levels == 0
            || side < 2
            || stride == 0
            || width == 0
            || !data.len().is_multiple_of(width)
            || data.iter().any(|x| !x.is_finite())
        {
            return Err("Use a finite raster, positive levels and stride, and patches at least two pixels wide");
        }
        let mut fine = data.to_vec();
        let mut bands = Vec::new();
        for level in 0..levels {
            let height = fine.len() / width;
            if width < side || height < side {
                return Err("The coarsest exemplar must contain a whole patch");
            }
            if level + 1 == levels {
                bands.push(PatchPrior::from_exemplar(&fine, width, side, stride)?);
                break;
            }
            let observed: Vec<_> = fine.iter().copied().map(Some).collect();
            let coarse: Vec<_> = reduce(&observed, width).into_iter().flatten().collect();
            let baseline = expand(&coarse, width, height);
            for (v, b) in fine.iter_mut().zip(baseline) {
                *v -= b;
            }
            bands.push(PatchPrior::from_exemplar(&fine, width, side, stride)?);
            fine = coarse;
            width = width.div_ceil(2);
            stride = stride.div_ceil(2);
        }
        Ok(Self { bands })
    }

    /// Sample coarse observations first. At finer scales condition residuals
    /// on the difference between each hard observation and its coarse prediction.
    /// Sigma is in input value units at every level.
    pub fn inpaint(
        &self,
        roll: Chance,
        width: usize,
        known: &[Option<f64>],
        sigmas: &[f64],
        sweeps: usize,
    ) -> Result<Vec<f64>, &'static str> {
        if width == 0 || known.is_empty() || !known.len().is_multiple_of(width) {
            return Err("Invalid target shape");
        }
        let mut observations = vec![(width, known.to_vec())];
        while observations.len() < self.bands.len() {
            let (w, values) = observations.last().unwrap();
            observations.push((w.div_ceil(2), reduce(values, *w)));
        }
        let mut output = Vec::new();
        for (index, (w, pins)) in observations.into_iter().enumerate().rev() {
            let baseline = if output.is_empty() {
                vec![0.; pins.len()]
            } else {
                expand(&output, w, pins.len() / w)
            };
            let conditioned: Vec<_> = pins
                .iter()
                .zip(&baseline)
                .map(|(v, b)| v.map(|v| v - b))
                .collect();
            let residual = self.bands[index].inpaint(
                roll.nth(index as i32),
                w,
                &conditioned,
                sigmas,
                sweeps,
            )?;
            output = residual
                .into_iter()
                .zip(baseline)
                .zip(pins)
                .map(|((r, b), fixed)| fixed.unwrap_or(r + b))
                .collect();
        }
        Ok(output)
    }
}
