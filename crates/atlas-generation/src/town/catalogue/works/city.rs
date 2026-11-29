use super::WorkFamily;

/// Candidate qualities relative to the other habitable ground in this city.
#[derive(Clone, Copy, Default)]
pub(crate) struct CitySite {
    pub height: f64,
    pub slope: f64,
    pub built: f64,
    pub access: f64,
    pub woods: f64,
    pub flood: f64,
    pub salt: f64,
    pub shore: bool,
    pub lake: bool,
    pub near_door: f64,
}

impl WorkFamily {
    pub(crate) fn suitability(self, s: CitySite) -> f64 {
        let open = 1. / (1. + 4. * s.built);
        let level = 1. - s.slope;
        match self {
            Self::Observatory => open * level * (0.1 + s.height).powi(2),
            Self::RockMonument => (0.1 + s.height) * s.slope * (0.3 + s.access),
            Self::Palace => (0.4 + s.height) * (0.2 + s.access) * (0.2 + s.built),
            Self::Library => level * (0.3 + s.built) * (0.3 + s.access),
            Self::Sanctuary => (0.4 + open) * (0.2 + s.access),
            Self::Prison => (0.2 + s.height) * (0.4 + open) * (0.4 + s.access),
            Self::Shipyard => f64::from(s.shore) * (0.3 + s.woods) * (0.4 + s.access),
            Self::LakeSanctuary => f64::from(s.lake) * open,
            Self::Floodworks => s.flood * (0.4 + s.built),
            Self::SacredGrove => s.woods * open,
            Self::SoundingStation | Self::FloatingHall => f64::from(s.shore) * (0.2 + s.access),
            Self::SaltMemorial => s.salt * (0.3 + s.access),
            Self::PortalHostel => s.near_door * (0.4 + s.access),
            Self::ThermalRefuge => (0.2 + s.height) * (0.2 + s.access) * open,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steep_face_and_open_level_high_ground_offer_different_commissions() {
        let summit = CitySite {
            height: 1.,
            ..Default::default()
        };
        let face = CitySite {
            slope: 0.9,
            ..summit
        };
        assert!(
            WorkFamily::Observatory.suitability(summit) > WorkFamily::Observatory.suitability(face)
        );
        assert!(
            WorkFamily::RockMonument.suitability(face)
                > WorkFamily::RockMonument.suitability(summit)
        );
    }
}
