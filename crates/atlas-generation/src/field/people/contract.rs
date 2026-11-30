//! What the people's processes share when they declare their algorithms.

#[cfg(test)]
use crate::atlas::resolution::{HexSize, Profile, Quality};
use crate::human::catalogue::LayerId;
use std::io;

pub use crate::processes::strategies::{
    stage, Absent, Condition, Contract, EffectTime, MapType, NoSource, Place, Resolution,
    ScaleBand, Scope, Site, Source, Strategy, Timing,
};

impl Source for LayerId {
    type Value = crate::storage::ReadBand<f64>;
}

/// A place in the people's pass. The pass opens its working set, then trade, provisioning,
/// births and deaths, movement, building and upkeep run on what the step before left, and
/// the pass closes.
pub(crate) const fn pass(order: i32) -> Place {
    Place::at(stage::SOCIETY, order)
}
pub(crate) const PASS_OPENS: i32 = 0;
pub(crate) const PASS_CLOSES: i32 = 7;

/// An algorithm of the people's pass that starts from one of the people's layers and takes
/// no boundary input.
pub(crate) const fn layer_strategy<A, B: Source>(
    name: &'static str,
    algorithm: A,
    time: EffectTime,
    runs: &'static [Scope],
    places: &'static [Place],
    layer: LayerId,
) -> Strategy<A, LayerId, B> {
    Strategy {
        name,
        algorithm,
        time,
        runs,
        places,
        initial: Condition::From {
            source: layer,
            absent: Absent::Error("Missing society layer"),
        },
        boundary: Condition::None,
    }
}

pub(crate) fn initial_layer<A, B: Source>(
    field: &crate::field::Field,
    strategy: &Strategy<A, LayerId, B>,
) -> io::Result<crate::storage::ReadBand<f64>> {
    strategy
        .initial
        .bind(|kind| {
            Ok(Some(
                field.people.view(crate::human::HumanField::Layer(kind)),
            ))
        })?
        .ok_or_else(|| io::Error::other("Society strategy requires an initial layer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_bands_include_the_constructor_endpoints() {
        for (band, lower_included) in [
            (ScaleBand::World, true),
            (ScaleBand::Regional, false),
            (ScaleBand::Street, true),
        ] {
            let (lower, upper, _) = band.endpoints();
            assert_eq!(band.contains(lower), lower_included);
            assert!(band.contains(upper));
            assert!(!band.contains(upper.next_up()));
        }
    }

    #[test]
    fn quality_constructors_select_their_scale_band() {
        for quality in [Quality::Draft, Quality::Standard, Quality::Fine] {
            assert!(ScaleBand::World.contains(quality.cell_span(Profile::World).unwrap()));
            for level in [1, 4, 7] {
                assert!(ScaleBand::Regional.contains(quality.regional_span(level).unwrap()));
            }
            for hex in HexSize::ALL {
                assert!(ScaleBand::Street.contains(quality.real_scale_span(hex)));
            }
        }
    }

    #[test]
    fn input_distinguishes_missing_evidence_from_provider_failure() {
        #[derive(Clone, Copy)]
        struct Parent;
        impl Source for Parent {
            type Value = u8;
        }
        let optional = Condition::From {
            source: Parent,
            absent: Absent::Empty,
        };
        let inactive = Condition::<Parent>::None;
        assert!(inactive
            .bind(|_| panic!("inactive input cannot call a provider"))
            .unwrap()
            .is_none());
        assert_eq!(optional.bind(|_| Ok(Some(4))).unwrap(), Some(4));
        assert_eq!(optional.bind(|_| Ok(None)).unwrap(), None);
        let err = optional
            .bind(|_| Err(io::Error::other("unreadable")))
            .unwrap_err();
        assert_eq!(err.to_string(), "unreadable");
    }
}
