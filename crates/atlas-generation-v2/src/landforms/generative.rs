//! Geophysical aspect-scaling helper shared across geological landform families.
use crate::spatial::mix;

/// Geophysical sub-linear relief scaling (`height ∝ width^0.58`) calibrated across
/// five orders of magnitude: metre-scale crags and ravines sustain steep cliff aspect
/// ratios while multi-kilometre mesas, ranges, and edifices flatten naturally under
/// gravity and erosion — continuously with no hard caps or scale-band lookup tables.
pub(super) fn physical_relief(half_width: f64, wall: f64, prominence_factor: f64) -> f64 {
    let competence = mix(0.55, 1.55, wall * wall);
    1.85 * half_width.max(1.).powf(0.58) * competence * prominence_factor
}
