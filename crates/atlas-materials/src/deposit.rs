//! What water, ice, wind and the sea laid over the rock.
use crate::soil::SoilKind;
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Deposit {
    Alluvium,
    Fan,
    LakeBed,
    Till,
    Outwash,
    Shore,
    Loess,
}
/// One deposit of [`DEPOSITS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DepositFacts {
    #[serde(flatten)]
    pub entry: Entry<Deposit>,
    /// Texture, nought clay to one sand and gravel.
    pub texture: f64,
    /// Nutrients the deposit brings, nought to one: fresh silt and ash carry the
    /// minerals of the ground they were torn from; washed sand and gravel little.
    pub bases: f64,
    /// Whether a river laid it, so floods still reach it.
    pub by_river: bool,
    /// Whether ice laid it, beside ice whose cold dry winds blew over it whatever the
    /// climate is now.
    pub by_ice: bool,
    /// Whether it blankets crests and slopes alike, as till, loess and ash do, rather
    /// than lying on valley floors and flats.
    pub blanket: bool,
    /// How readily the wind lifts silt from it where it lies dry and bare, nought to
    /// one: outwash gravel and dry lake beds blow most.
    pub dust: f64,
    /// The soil it makes where wet, salt or depth do not decide otherwise.
    pub soil: SoilKind,
}
const fn laid(
    deposit: Deposit,
    name: &'static str,
    about: &'static str,
    soil: SoilKind,
) -> DepositFacts {
    DepositFacts {
        entry: Entry::new(deposit, name).about(about),
        texture: 0.5,
        bases: 0.5,
        by_river: false,
        by_ice: false,
        blanket: false,
        dust: 0.,
        soil,
    }
}
impl DepositFacts {
    const fn grain(self, texture: f64, bases: f64) -> Self {
        Self {
            texture,
            bases,
            ..self
        }
    }
    const fn by_river(self) -> Self {
        Self {
            by_river: true,
            ..self
        }
    }
    const fn by_ice(self) -> Self {
        Self {
            by_ice: true,
            ..self
        }
    }
    const fn blanket(self) -> Self {
        Self {
            blanket: true,
            ..self
        }
    }
    const fn dust(self, dust: f64) -> Self {
        Self { dust, ..self }
    }
}
use Deposit::*;
pub static DEPOSITS: Catalogue<DepositFacts> = Catalogue {
    id: "deposit",
    name: "Deposits",
    about: "What water, ice, wind and the sea laid over the rock, and the soil each makes.",
    items: &FACTS,
};
const FACTS: [DepositFacts; 7] = [
    laid(
        Alluvium,
        "Alluvium",
        "River-laid silt and sand of floodplains and plains.",
        SoilKind::Alluvial,
    )
    .grain(0.42, 0.85)
    .by_river()
    .dust(0.3),
    laid(
        Fan,
        "Fan gravel",
        "Coarse gravel of fans at mountain fronts.",
        SoilKind::Alluvial,
    )
    .grain(0.8, 0.5)
    .by_river()
    .dust(0.2),
    laid(
        LakeBed,
        "Lake clay",
        "Fine lake and playa clay of filled basins.",
        SoilKind::Clay,
    )
    .grain(0.08, 0.75)
    .dust(0.8),
    laid(
        Till,
        "Till",
        "Ice-laid till of moraines and till plains.",
        SoilKind::Till,
    )
    .grain(0.5, 0.55)
    .by_ice()
    .blanket()
    .dust(0.1),
    laid(
        Outwash,
        "Outwash gravel",
        "Meltwater gravel spread beyond an ice margin.",
        SoilKind::Sand,
    )
    .grain(0.88, 0.3)
    .by_ice()
    .dust(1.),
    laid(
        Shore,
        "Shore sand",
        "Sand and shingle the sea threw up along its shore.",
        SoilKind::Sand,
    )
    .grain(0.95, 0.2)
    .dust(0.3),
    laid(
        Loess,
        "Loess",
        "Silt the wind lifted from outwash and dry ground and laid downwind.",
        SoilKind::Loess,
    )
    .grain(0.35, 0.9)
    .blanket()
    .dust(0.2),
];
impl Deposit {
    pub const ALL: [Self; 7] = [Alluvium, Fan, LakeBed, Till, Outwash, Shore, Loess];
}
impl CatalogueKey for Deposit {
    type Item = DepositFacts;
    fn catalogue() -> &'static Catalogue<DepositFacts> {
        &DEPOSITS
    }
}
impl Closed for Deposit {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl CatalogueItem for DepositFacts {
    type Key = Deposit;
    fn entry(&self) -> &Entry<Deposit> {
        &self.entry
    }
}
impl DepositFacts {
    /// Texture where the deposit lies `above_m` over its river: a floodplain's own
    /// floods leave finer silt than the terraces above them.
    pub fn texture_above(&self, above_m: f64, flood_stage_m: f64) -> f64 {
        if self.by_river && self.texture < 0.6 && above_m < flood_stage_m {
            self.texture - 0.12
        } else {
            self.texture
        }
    }
    /// How much silt the wind lifts from it where the air is `dryness` dry, nought to
    /// one: ice-laid ground blew in the ice's own winds, the rest only where it is dry.
    pub fn dust_in(&self, dryness: f64) -> f64 {
        self.dust
            * if self.by_ice {
                1.
            } else {
                dryness.clamp(0., 1.)
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deposits_lie_as_their_facts_say() {
        assert_eq!(atlas_catalogue::check_closed::<Deposit>(), Ok(()));
        let d = |deposit: Deposit| deposit.item();
        assert!(d(Loess).bases > d(Outwash).bases);
        assert!(d(Alluvium).texture_above(1., 3.) < d(Alluvium).texture_above(10., 3.));
        // Outwash blows in any climate; a lake bed only where it lies dry.
        assert!(d(Outwash).dust_in(0.) > 0.9 && d(LakeBed).dust_in(0.) == 0.);
        assert!(d(LakeBed).dust_in(1.) > d(Alluvium).dust_in(1.));
    }
}
