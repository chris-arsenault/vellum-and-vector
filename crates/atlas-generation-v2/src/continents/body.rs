use super::body_form::ContinentPlanFacts;
use crate::chance::{Chance, Fractal, FractalShape};
#[cfg(test)]
pub use atlas_chance::forms::body::Limb;
pub use atlas_chance::forms::body::{plan_for, Body, Plan, Surface};

impl ContinentPlanFacts {
    pub fn skeleton(&self) -> Plan {
        Plan {
            blocks: self.blocks,
            secondary_share: self.secondary_share,
            apart: self.apart,
            spine: self.spine,
            arms: self.arms,
            arm_length: self.arm_length,
            arm_root: self.arm_root,
            arm_tip_share: self.arm_tip_share,
            neck_share: self.neck_share,
            bend_share: self.bend_share,
            form_wavelength_m: self.form_wavelength_m,
            form_amplitude: self.form_amplitude,
            max_extra: (self.arms.high.round() as i32 * 2).clamp(0, 8),
            target_held: if self.apart.high < 1.0 { 0.68 } else { 0.88 },
        }
    }
}
/// A rough fractal from `length` down to 250 m. Sampling at the local detail drops
/// the octaves finer than the cell.
pub fn detail(chance: Chance, length: f64) -> Fractal {
    let octaves = ((length / 250.).log2().ceil().max(0.) as usize + 1).min(16);
    Fractal::new(chance, length, octaves, 2., 0.5, FractalShape::Fbm)
        .expect("positive coast detail spectrum")
}
/// The typical spread of [`detail`] sampled at a growth cell, measured over many points.
pub const DETAIL_SPREAD: f64 = 0.08;

#[cfg(test)]
mod tests {
    use super::super::body_form::ContinentPlan;
    use super::*;
    use atlas_catalogue::Closed;

    fn radial_reach(plan: ContinentPlan) -> (f64, usize) {
        let area = 1.2e12;
        let cell = 25_000.;
        let mut max_span = 0.;
        let mut narrow_limbs = 0;
        for seed in 1..=8 {
            let body = plan_for(
                &plan.item().skeleton(),
                [0., 0.],
                area,
                Chance::for_seed(seed, "continent.plan.test"),
                cell,
                |_| Some(2_500_000.),
            );
            let span = body
                .limbs
                .iter()
                .flat_map(|l| [l.a, l.b])
                .map(|p| p[0].hypot(p[1]))
                .fold(0., f64::max);
            max_span += span;
            let widest = body.limbs.iter().map(|l| l.wa.max(l.wb)).fold(1., f64::max);
            narrow_limbs += body
                .limbs
                .iter()
                .filter(|l| (l.wa - l.wb).abs() < 1e-6 && l.wa < 0.24 * widest && l.a != l.b)
                .count();
        }
        (max_span / 8., narrow_limbs)
    }

    #[test]
    fn continent_plans_produce_distinct_reach_and_isthmus_bridges() {
        let (craton_reach, craton_bridges) = radial_reach(ContinentPlan::CompactCraton);
        let (ribbon_reach, _) = radial_reach(ContinentPlan::CordilleranRibbon);
        let (peninsular_reach, _) = radial_reach(ContinentPlan::PeninsularSea);
        let (isthmus_reach, isthmus_bridges) = radial_reach(ContinentPlan::IsthmusLinked);

        assert!(
            ribbon_reach > 1.35 * craton_reach,
            "cordilleran reach {ribbon_reach:.0} vs craton {craton_reach:.0}"
        );
        assert!(
            peninsular_reach > 1.35 * craton_reach,
            "peninsular reach {peninsular_reach:.0} vs craton {craton_reach:.0}"
        );
        assert!(
            isthmus_reach > 1.45 * craton_reach && isthmus_bridges > craton_bridges + 8,
            "isthmus reach {isthmus_reach:.0} (bridges {isthmus_bridges}) vs craton {craton_reach:.0} ({craton_bridges})"
        );
    }
}
