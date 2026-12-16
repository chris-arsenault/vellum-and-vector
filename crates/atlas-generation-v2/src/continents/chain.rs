pub use atlas_chance::forms::chain::{raise, rim, Measure, Plan, Raised, Site};
#[cfg(test)]
mod tests {
    use super::super::chain_form::ChainForm;
    use super::*;
    use crate::spatial::Point;
    use atlas_catalogue::Closed;
    use atlas_chance::chance::Chance;
    use atlas_chance::profile::{describe_chain, outline, ChainDescription};

    const KM: f64 = 1_000.;

    /// A straight shore along the x axis with the sea to the south.
    fn shore(length: f64) -> Site {
        Site::Offset(
            (0..=200)
                .map(|i| ([length * f64::from(i) / 200., 0.], [0., -1.]))
                .collect(),
        )
    }

    fn raised(form: ChainForm, site: &Site, size: f64) -> Vec<Raised> {
        (1..=6)
            .filter_map(|seed| {
                raise(
                    site,
                    &form.item().plan(1.),
                    Measure {
                        size,
                        length: 11. * size,
                        finest: 200.,
                    },
                    Chance::named(seed, "chain.test"),
                )
            })
            .collect()
    }

    fn measured(form: ChainForm, site: &Site, size: f64) -> Vec<ChainDescription> {
        raised(form, site, size)
            .iter()
            .map(|r| {
                let rings: Vec<_> = r.bodies.iter().map(|b| outline(b, 200.)).collect();
                describe_chain(&rings)
            })
            .filter(|d| d.count >= 3)
            .collect()
    }

    /// The course's greatest distance from the chord between its ends, over the chord.
    fn sagitta(course: &[Point]) -> f64 {
        let (a, b) = (course[0], course[course.len() - 1]);
        let chord = [b[0] - a[0], b[1] - a[1]];
        let length = chord[0].hypot(chord[1]).max(1e-9);
        course
            .iter()
            .map(|p| ((p[0] - a[0]) * chord[1] - (p[1] - a[1]) * chord[0]).abs() / length)
            .fold(0., f64::max)
            / length
    }

    fn mean(d: &[ChainDescription], f: impl Fn(&ChainDescription) -> f64) -> f64 {
        d.iter().map(f).sum::<f64>() / d.len().max(1) as f64
    }

    #[test]
    fn a_hotspot_track_is_straighter_and_more_tapered_than_an_arc() {
        let plume = Site::Radial {
            head: [0., 0.],
            heading: 0.3,
        };
        // A plate carries its track straight off the plume; an arc bows out to sea.
        let bows = |r: Vec<Raised>| {
            r.iter().map(|r| sagitta(&r.course)).sum::<f64>() / r.len().max(1) as f64
        };
        let tb = bows(raised(ChainForm::HotspotTrack, &plume, 120. * KM));
        let ab = bows(raised(ChainForm::VolcanicArc, &shore(800. * KM), 120. * KM));
        assert!(ab > 2. * tb, "bow: arc {ab:.3}, track {tb:.3}");
        let track = measured(ChainForm::HotspotTrack, &plume, 120. * KM);
        let arc = measured(ChainForm::VolcanicArc, &shore(800. * KM), 120. * KM);
        assert!(track.len() >= 4 && arc.len() >= 4);
        let (tt, at) = (mean(&track, |d| d.taper), mean(&arc, |d| d.taper));
        assert!(tt > at + 1.5, "taper: track {tt:.2}, arc {at:.2}");
        // An arc's islands stand more evenly than a drowned coast's crowd.
        let drowned = measured(ChainForm::DrownedArchipelago, &shore(800. * KM), 120. * KM);
        let (ar, dr) = (
            mean(&arc, |d| d.regularity),
            mean(&drowned, |d| d.regularity),
        );
        assert!(ar > dr + 0.2, "regularity: arc {ar:.2}, drowned {dr:.2}");
    }

    #[test]
    fn barriers_are_long_islands_end_to_end_and_drowned_coasts_crowd() {
        let site = shore(300. * KM);
        let barrier = measured(ChainForm::BarrierChain, &site, 40. * KM);
        let drowned = measured(ChainForm::DrownedArchipelago, &site, 40. * KM);
        let arc = measured(ChainForm::VolcanicArc, &site, 40. * KM);
        let (be, de) = (
            mean(&barrier, |d| d.elongation),
            mean(&drowned, |d| d.elongation),
        );
        assert!(be > 2. * de, "elongation: barrier {be:.1}, drowned {de:.1}");
        // Barrier islands stand end to end with narrow gaps; an arc's stand well apart.
        let (bs, as_) = (mean(&barrier, |d| d.spacing), mean(&arc, |d| d.spacing));
        assert!(bs < 0.6 * as_, "spacing: barrier {bs:.2}, arc {as_:.2}");
        let count = |d: &[ChainDescription]| mean(d, |x| x.count as f64);
        assert!(count(&drowned) > 2. * count(&arc));
        assert!(mean(&drowned, |d| d.width) > 2. * mean(&barrier, |d| d.width));
    }

    #[test]
    fn an_atoll_is_a_ring_of_islets_and_one_form_reads_alike_at_two_sizes() {
        let plume = Site::Radial {
            head: [0., 0.],
            heading: 0.,
        };
        let atoll = measured(ChainForm::AtollRing, &plume, 50. * KM);
        let track = measured(ChainForm::HotspotTrack, &plume, 50. * KM);
        let (ar, tr) = (mean(&atoll, |d| d.ring), mean(&track, |d| d.ring));
        assert!(
            ar > 0.75 && ar > tr + 0.2,
            "ring: atoll {ar:.2}, track {tr:.2}"
        );
        // Size changes, the form's arrangement does not: a barrier chain at a tenth of the
        // size keeps its long islands and narrow gaps.
        let large = measured(ChainForm::BarrierChain, &shore(300. * KM), 40. * KM);
        let small = measured(ChainForm::BarrierChain, &shore(30. * KM), 4. * KM);
        let (le, se) = (
            mean(&large, |d| d.elongation),
            mean(&small, |d| d.elongation),
        );
        assert!(
            se > 2.5 && le > 2.5,
            "elongation large {le:.1}, small {se:.1}"
        );
        let (ls, ss) = (mean(&large, |d| d.spacing), mean(&small, |d| d.spacing));
        assert!(
            (ls / ss).ln().abs() < 0.5,
            "spacing large {ls:.2}, small {ss:.2}"
        );
        assert!(ChainForm::ALL.iter().all(|f| f.item().course.head > 0.));
    }
}
