//! Geophysical aspect-scaling helper shared across geological landform families.
use crate::spatial::mix;

/// Continuous planetary extent modifier: continent- and planet-scale worlds (`>= 2,000 km`)
/// realize full exaggerated Earth+ relief (`~1.0`), while small pocket-island worlds taper
/// smoothly without hard thresholds.
pub(crate) fn world_relief_scale(world_bounds: atlas_map::Bounds) -> f64 {
    let span_m = (world_bounds.2 - world_bounds.0)
        .abs()
        .max((world_bounds.3 - world_bounds.1).abs())
        .max(1.0);
    (span_m / (span_m + 240_000.0)).powf(0.38)
}

/// Exaggerated Earth+ geophysical sub-linear relief scaling (`height ∝ width^0.58`) calibrated
/// across five orders of magnitude so crags, mesas, stratocones, and collisional cordilleras
/// sustain dramatic alpine relief (with planetary collision summits exceeding Mount Everest).
pub(super) fn physical_relief(half_width: f64, wall: f64, prominence_factor: f64) -> f64 {
    let competence = mix(0.62, 1.68, wall * wall);
    4.35 * half_width.max(1.).powf(0.58) * competence * prominence_factor
}
