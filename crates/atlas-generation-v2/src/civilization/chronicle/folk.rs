//! Adapter connecting `world-chronicle` to the unified [`crate::civilization::catalogues::folk::FolkKind`]
//! catalogue. Zero duplicated affinity tables live here.
use super::*;
use crate::civilization::catalogues::folk::FolkKind;
use crate::ecology::NaturalRegion;

/// Chronicle view over one [`FolkKind`] row.
#[derive(Clone, Debug)]
pub struct FolkProfile {
    pub kind: FolkKind,
    pub ancestry: Ancestry,
    pub presence: f64,
    pub openness: f64,
    pub urbanism: f64,
    pub governance: Governance,
}

impl FolkProfile {
    pub fn all() -> Vec<Self> {
        FolkKind::catalog()
            .into_iter()
            .map(Self::from_kind)
            .collect()
    }

    pub fn from_kind(kind: FolkKind) -> Self {
        let ancestry = kind.legacy_ancestry();
        let presence = kind.presence;
        let openness = kind.openness;
        let urbanism = kind.urbanism;
        let governance = kind.default_governance;
        Self {
            kind,
            ancestry,
            presence,
            openness,
            urbanism,
            governance,
        }
    }

    pub fn of(ancestry: Ancestry) -> Self {
        Self::from_kind(FolkKind::of_ancestry(ancestry))
    }

    pub fn region_affinity(&self, r: &NaturalRegion) -> f64 {
        self.kind.region_affinity(r)
    }

    pub fn locus_affinity(&self, locus: &CandidateLocus, region: Option<&NaturalRegion>) -> f64 {
        self.kind.locus_affinity(locus, region)
    }
}
