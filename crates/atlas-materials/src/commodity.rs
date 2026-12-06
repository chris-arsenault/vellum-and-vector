//! What the ground yields to those who dig, quarry, gather and tap it: for each commodity,
//! the geological settings its mineral systems form in, the shape a district of it takes,
//! whether its grains survive a river to settle in placers and how far they travel, and
//! how deep it lies.
//!
//! A setting is a kind of place an earlier process made: a volcanic arc, a fold belt, a
//! province's fault corridors, a shield's old core, a metamorphic core, a sedimentary
//! basin, a closed dry basin, a volcano that still stirs, a craft's landscape. Each lists
//! the commodities it carries with the share of its systems that carry each, so a world's
//! mix of ores follows from the settings it holds.
use serde::{Deserialize, Serialize};

/// What a mineral or material resource yields.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Commodity {
    PreciousMetal,
    BaseMetal,
    Iron,
    Gems,
    Coal,
    Sulphur,
    BuildingStone,
    Clay,
    SandGravel,
    Salt,
    Peat,
    Heat,
    Arcane,
}
/// A kind of place a mineral system forms in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Setting {
    /// Above a subducting plate: magma and its fluids rise through the arc's crust.
    VolcanicArc,
    /// A belt the crust folded and thrust: fluids driven out along its shear zones.
    FoldBelt,
    /// A province's fault corridors: fractured rock that let fluids through.
    FaultCorridor,
    /// The old core of a shield, where the oldest sea floors and pipes lie.
    ShieldCore,
    /// Rock cooked and pressed deep in a range's roots.
    MetamorphicCore,
    /// A basin that filled with sediment and the swamps on it.
    SedimentaryBasin,
    /// A dry basin no river leaves, where water dried and left its salt.
    ClosedBasin,
    /// A volcano that still stirs.
    ActiveVolcano,
    /// A craft's landscape, where a magic is strong in the ground.
    CraftLandscape,
}
/// The shape a district of a commodity takes in its setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum District {
    /// Along the structure that carried its fluids: a belt about the arc, fold or fault.
    Belt,
    /// About the heart of its setting: a field round a core or a volcano.
    Field,
    /// Over its setting's floor: a basin's coal, a pan's salt.
    Floor,
}
pub struct CommodityFacts {
    pub commodity: Commodity,
    pub id: &'static str,
    pub name: &'static str,
    /// The settings its systems form in, each with the share of that setting's systems
    /// that carry it.
    pub settings: &'static [(Setting, f64)],
    pub district: District,
    /// Kilometres its grains travel down a river before most have settled, where they are
    /// heavy and hard enough to survive it; none where they are not.
    pub placer_km: Option<f64>,
    /// Metres below the surface it lies where it lies deepest.
    pub depth_m: f64,
    /// Whether its worth per load pays long-distance freight beyond one local hinterland.
    pub far_carried: bool,
}
const fn yields(commodity: Commodity, id: &'static str, name: &'static str) -> CommodityFacts {
    CommodityFacts {
        commodity,
        id,
        name,
        settings: &[],
        district: District::Field,
        placer_km: None,
        depth_m: 0.,
        far_carried: false,
    }
}
impl CommodityFacts {
    const fn forms(self, settings: &'static [(Setting, f64)], district: District) -> Self {
        Self {
            settings,
            district,
            ..self
        }
    }
    const fn placers(self, km: f64) -> Self {
        Self {
            placer_km: Some(km),
            ..self
        }
    }
    const fn deep(self, depth_m: f64) -> Self {
        Self { depth_m, ..self }
    }
    const fn carried_far(self) -> Self {
        Self {
            far_carried: true,
            ..self
        }
    }
}
use Commodity::*;
use Setting::*;
const FACTS: [CommodityFacts; 13] = [
    // Gold and silver: veins in fold-belt shear zones, epithermal lodes above arcs, and
    // fault corridors; dense and hard, they settle in placers a few reaches down.
    yields(PreciousMetal, "preciousMetal", "Gold and silver")
        .forms(
            &[(FoldBelt, 0.35), (VolcanicArc, 0.3), (FaultCorridor, 0.2)],
            District::Belt,
        )
        .placers(60.)
        .deep(125.)
        .carried_far(),
    // Copper, lead and zinc: porphyries above arcs, veins in faults, ores in cooked rock.
    yields(BaseMetal, "baseMetal", "Copper, lead and zinc")
        .forms(
            &[
                (VolcanicArc, 0.5),
                (FaultCorridor, 0.3),
                (MetamorphicCore, 0.3),
            ],
            District::Belt,
        )
        .deep(125.)
        .carried_far(),
    // Iron: the banded ores of a shield's oldest sea floors, and ironstones in basins.
    yields(Iron, "iron", "Iron")
        .forms(
            &[(ShieldCore, 0.6), (SedimentaryBasin, 0.2)],
            District::Field,
        )
        .deep(30.)
        .carried_far(),
    // Gems: grown in cooked rock and carried up a shield's pipes; the hardest of all,
    // they travel furthest down rivers.
    yields(Gems, "gems", "Gems")
        .forms(
            &[(MetamorphicCore, 0.4), (ShieldCore, 0.1)],
            District::Field,
        )
        .placers(120.)
        .deep(60.)
        .carried_far(),
    // Coal: the buried swamps of a sedimentary basin's floor.
    yields(Coal, "coal", "Coal")
        .forms(&[(SedimentaryBasin, 0.5)], District::Floor)
        .deep(80.),
    // Sulphur: crusts and vents about a stirring volcano.
    yields(Sulphur, "sulphur", "Sulphur")
        .forms(&[(ActiveVolcano, 0.6)], District::Field)
        .deep(5.),
    // Stone, clay, sand and gravel, peat: everyday ground the soils hold everywhere.
    yields(BuildingStone, "buildingStone", "Building stone"),
    yields(Clay, "clay", "Clay"),
    yields(SandGravel, "sandGravel", "Sand and gravel"),
    // Salt: the floor of a dry basin no river leaves.
    yields(Salt, "salt", "Salt")
        .forms(&[(ClosedBasin, 1.)], District::Floor)
        .deep(2.)
        .carried_far(),
    yields(Peat, "peat", "Peat"),
    // Heat: the ground about a stirring volcano.
    yields(Heat, "heat", "Heat").forms(&[(ActiveVolcano, 1.)], District::Field),
    // Arcane matter: where a magic is strong in the ground.
    yields(Arcane, "arcane", "Arcane matter")
        .forms(&[(CraftLandscape, 1.)], District::Field)
        .deep(10.)
        .carried_far(),
];
impl Commodity {
    pub const ALL: [Self; 13] = [
        PreciousMetal,
        BaseMetal,
        Iron,
        Gems,
        Coal,
        Sulphur,
        BuildingStone,
        Clay,
        SandGravel,
        Salt,
        Peat,
        Heat,
        Arcane,
    ];
    pub fn facts(self) -> &'static CommodityFacts {
        &FACTS[self as usize]
    }
    pub fn name(self) -> &'static str {
        self.facts().name
    }
    /// Whether this commodity's worth per load justifies long-distance trade beyond one
    /// local hinterland.
    pub fn far_carried(self) -> bool {
        self.facts().far_carried
    }
    /// The share of `setting`'s systems that carry this commodity; nought where it never
    /// forms there.
    pub fn share_in(self, setting: Setting) -> f64 {
        self.facts()
            .settings
            .iter()
            .find(|s| s.0 == setting)
            .map_or(0., |s| s.1)
    }
}
impl Setting {
    /// The commodities a system in this setting may carry, each with its share, in the
    /// catalogue's order: what a draw among them picks from.
    pub fn carries(self) -> Vec<(Commodity, f64)> {
        Commodity::ALL
            .into_iter()
            .map(|c| (c, c.share_in(self)))
            .filter(|c| c.1 > 0.)
            .collect()
    }
    /// The commodity a system here carries, by a draw `u` in [0, 1) over the shares of
    /// what the setting carries; none where it carries nothing or the draw falls past
    /// their sum.
    pub fn commodity(self, u: f64) -> Option<Commodity> {
        let carried = self.carries();
        let total: f64 = carried.iter().map(|c| c.1).sum();
        let mut at = u * total.max(1.);
        for (c, share) in carried {
            if at < share {
                return Some(c);
            }
            at -= share;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_commodity_finds_its_facts_and_settings_carry_what_lists_them() {
        for c in Commodity::ALL {
            assert_eq!(c.facts().commodity, c);
        }
        assert!(Setting::ClosedBasin
            .carries()
            .iter()
            .any(|(c, _)| *c == Salt));
        assert_eq!(Setting::ClosedBasin.commodity(0.5), Some(Salt));
        // An arc's systems carry base metal most, then precious metal.
        let arc = Setting::VolcanicArc.carries();
        assert_eq!(
            arc.iter().map(|c| c.0).collect::<Vec<_>>(),
            [PreciousMetal, BaseMetal]
        );
        // Shares under one leave the rest of a setting's systems barren of everything.
        assert_eq!(Setting::ShieldCore.commodity(0.95), None);
        assert!(PreciousMetal.facts().placer_km.is_some() && Coal.facts().placer_km.is_none());
        assert!(PreciousMetal.far_carried() && Salt.far_carried() && Iron.far_carried());
        assert!(!SandGravel.far_carried() && !Clay.far_carried() && !BuildingStone.far_carried());
    }
}
