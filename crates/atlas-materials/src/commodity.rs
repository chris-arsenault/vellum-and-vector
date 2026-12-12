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
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Share};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a mineral or material resource yields.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum Setting {
    VolcanicArc,
    FoldBelt,
    FaultCorridor,
    ShieldCore,
    MetamorphicCore,
    SedimentaryBasin,
    ClosedBasin,
    ActiveVolcano,
    CraftLandscape,
}
/// One setting of [`SETTINGS`].
#[derive(Debug, Serialize, JsonSchema)]
pub struct SettingFacts {
    #[serde(flatten)]
    pub entry: Entry<Setting>,
}
const fn setting(setting: Setting, name: &'static str, about: &'static str) -> SettingFacts {
    SettingFacts {
        entry: Entry::new(setting, name).about(about),
    }
}
pub static SETTINGS: Catalogue<SettingFacts> = Catalogue {
    id: "mineral-setting",
    name: "Mineral settings",
    about: "The kinds of place an earlier process made where mineral systems form.",
    items: &[
        setting(
            Setting::VolcanicArc,
            "Volcanic arc",
            "Above a subducting plate: magma and its fluids rise through the arc's crust.",
        ),
        setting(
            Setting::FoldBelt,
            "Fold belt",
            "A belt the crust folded and thrust: fluids driven out along its shear zones.",
        ),
        setting(
            Setting::FaultCorridor,
            "Fault corridor",
            "A province's fault corridors: fractured rock that let fluids through.",
        ),
        setting(
            Setting::ShieldCore,
            "Shield core",
            "The old core of a shield, where the oldest sea floors and pipes lie.",
        ),
        setting(
            Setting::MetamorphicCore,
            "Metamorphic core",
            "Rock cooked and pressed deep in a range's roots.",
        ),
        setting(
            Setting::SedimentaryBasin,
            "Sedimentary basin",
            "A basin that filled with sediment and the swamps on it.",
        ),
        setting(
            Setting::ClosedBasin,
            "Closed basin",
            "A dry basin no river leaves, where water dried and left its salt.",
        ),
        setting(
            Setting::ActiveVolcano,
            "Active volcano",
            "A volcano that still stirs.",
        ),
        setting(
            Setting::CraftLandscape,
            "Craft landscape",
            "A craft's landscape, where a magic is strong in the ground.",
        ),
    ],
};
/// The shape a district of a commodity takes in its setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum District {
    /// Along the structure that carried its fluids: a belt about the arc, fold or fault.
    Belt,
    /// About the heart of its setting: a field round a core or a volcano.
    Field,
    /// Over its setting's floor: a basin's coal, a pan's salt.
    Floor,
}
/// One commodity of [`COMMODITIES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommodityFacts {
    #[serde(flatten)]
    pub entry: Entry<Commodity>,
    /// The settings its systems form in, each with the share of that setting's systems
    /// that carry it.
    pub settings: &'static [Share<Setting>],
    pub district: District,
    /// Kilometres its grains travel down a river before most have settled, where they are
    /// heavy and hard enough to survive it; none where they are not.
    pub placer_km: Option<f64>,
    /// Metres below the surface it lies where it lies deepest.
    pub depth_m: f64,
    /// Whether its worth per load pays long-distance freight beyond one local hinterland.
    pub far_carried: bool,
}
const fn yields(commodity: Commodity, name: &'static str) -> CommodityFacts {
    CommodityFacts {
        entry: Entry::new(commodity, name),
        settings: &[],
        district: District::Field,
        placer_km: None,
        depth_m: 0.,
        far_carried: false,
    }
}
impl CommodityFacts {
    const fn forms(self, settings: &'static [Share<Setting>], district: District) -> Self {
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
pub static COMMODITIES: Catalogue<CommodityFacts> = Catalogue {
    id: "commodity",
    name: "Commodities",
    about: "What the ground yields: the settings each forms in, the district it takes, \
            how far its placers travel and how deep it lies.",
    items: &FACTS,
};
const FACTS: [CommodityFacts; 13] = [
    // Gold and silver: veins in fold-belt shear zones, epithermal lodes above arcs, and
    // fault corridors; dense and hard, they settle in placers a few reaches down.
    yields(PreciousMetal, "Gold and silver")
        .forms(
            &[
                Share::new(FoldBelt, 0.35),
                Share::new(VolcanicArc, 0.3),
                Share::new(FaultCorridor, 0.2),
            ],
            District::Belt,
        )
        .placers(60.)
        .deep(125.)
        .carried_far(),
    // Copper, lead and zinc: porphyries above arcs, veins in faults, ores in cooked rock.
    yields(BaseMetal, "Copper, lead and zinc")
        .forms(
            &[
                Share::new(VolcanicArc, 0.5),
                Share::new(FaultCorridor, 0.3),
                Share::new(MetamorphicCore, 0.3),
            ],
            District::Belt,
        )
        .deep(125.)
        .carried_far(),
    // Iron: the banded ores of a shield's oldest sea floors, and ironstones in basins.
    yields(Iron, "Iron")
        .forms(
            &[
                Share::new(ShieldCore, 0.6),
                Share::new(SedimentaryBasin, 0.2),
            ],
            District::Field,
        )
        .deep(30.)
        .carried_far(),
    // Gems: grown in cooked rock and carried up a shield's pipes; the hardest of all,
    // they travel furthest down rivers.
    yields(Gems, "Gems")
        .forms(
            &[
                Share::new(MetamorphicCore, 0.4),
                Share::new(ShieldCore, 0.1),
            ],
            District::Field,
        )
        .placers(120.)
        .deep(60.)
        .carried_far(),
    // Coal: the buried swamps of a sedimentary basin's floor.
    yields(Coal, "Coal")
        .forms(&[Share::new(SedimentaryBasin, 0.5)], District::Floor)
        .deep(80.),
    // Sulphur: crusts and vents about a stirring volcano.
    yields(Sulphur, "Sulphur")
        .forms(&[Share::new(ActiveVolcano, 0.6)], District::Field)
        .deep(5.),
    // Stone, clay, sand and gravel, peat: everyday ground the soils hold everywhere.
    yields(BuildingStone, "Building stone"),
    yields(Clay, "Clay"),
    yields(SandGravel, "Sand and gravel"),
    // Salt: the floor of a dry basin no river leaves.
    yields(Salt, "Salt")
        .forms(&[Share::new(ClosedBasin, 1.)], District::Floor)
        .deep(2.)
        .carried_far(),
    yields(Peat, "Peat"),
    // Heat: the ground about a stirring volcano.
    yields(Heat, "Heat").forms(&[Share::new(ActiveVolcano, 1.)], District::Field),
    // Arcane matter: where a magic is strong in the ground.
    yields(Arcane, "Arcane matter")
        .forms(&[Share::new(CraftLandscape, 1.)], District::Field)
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
}
impl CatalogueKey for Commodity {
    type Item = CommodityFacts;
    fn catalogue() -> &'static Catalogue<CommodityFacts> {
        &COMMODITIES
    }
}
impl Closed for Commodity {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for CommodityFacts {
    type Key = Commodity;
    fn entry(&self) -> &Entry<Commodity> {
        &self.entry
    }
}
impl CommodityFacts {
    /// The share of `setting`'s systems that carry this commodity; nought where it never
    /// forms there.
    pub fn share_in(&self, setting: Setting) -> f64 {
        self.settings
            .iter()
            .find(|s| s.key == setting)
            .map_or(0., |s| s.share)
    }
}
impl Setting {
    pub const ALL: [Self; 9] = [
        VolcanicArc,
        FoldBelt,
        FaultCorridor,
        ShieldCore,
        MetamorphicCore,
        SedimentaryBasin,
        ClosedBasin,
        ActiveVolcano,
        CraftLandscape,
    ];
    /// The commodities a system in this setting may carry, each with its share, in the
    /// catalogue's order: what a draw among them picks from.
    pub fn carries(self) -> Vec<(Commodity, f64)> {
        COMMODITIES
            .iter()
            .map(|c| (c.key(), c.share_in(self)))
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
impl CatalogueKey for Setting {
    type Item = SettingFacts;
    fn catalogue() -> &'static Catalogue<SettingFacts> {
        &SETTINGS
    }
}
impl Closed for Setting {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for SettingFacts {
    type Key = Setting;
    fn entry(&self) -> &Entry<Setting> {
        &self.entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_commodity_finds_its_facts_and_settings_carry_what_lists_them() {
        assert_eq!(atlas_catalogue::check_closed::<Commodity>(), Ok(()));
        assert_eq!(atlas_catalogue::check_closed::<Setting>(), Ok(()));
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
        assert!(PreciousMetal.item().placer_km.is_some() && Coal.item().placer_km.is_none());
        let far = |c: Commodity| c.item().far_carried;
        assert!(far(PreciousMetal) && far(Salt) && far(Iron));
        assert!(!far(SandGravel) && !far(Clay) && !far(BuildingStone));
    }
}
