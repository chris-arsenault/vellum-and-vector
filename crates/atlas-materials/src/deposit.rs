//! What water, ice, wind and the sea laid over the rock.
use crate::soil::SoilKind;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Deposit {
    /// River-laid silt and sand of floodplains and plains.
    Alluvium,
    /// Coarse gravel of fans at mountain fronts.
    Fan,
    /// Fine lake and playa clay of filled basins.
    LakeBed,
    /// Ice-laid till of moraines and till plains.
    Till,
    /// Meltwater gravel spread beyond an ice margin.
    Outwash,
    /// Sand and shingle the sea threw up along its shore.
    Shore,
    /// Silt the wind lifted from outwash and dry ground and laid downwind.
    Loess,
}
pub struct DepositFacts {
    pub deposit: Deposit,
    pub id: &'static str,
    pub name: &'static str,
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
    id: &'static str,
    name: &'static str,
    soil: SoilKind,
) -> DepositFacts {
    DepositFacts {
        deposit,
        id,
        name,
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
const FACTS: [DepositFacts; 7] = [
    laid(Alluvium, "alluvium", "Alluvium", SoilKind::Alluvial)
        .grain(0.42, 0.85)
        .by_river()
        .dust(0.3),
    laid(Fan, "fan", "Fan gravel", SoilKind::Alluvial)
        .grain(0.8, 0.5)
        .by_river()
        .dust(0.2),
    laid(LakeBed, "lakeBed", "Lake clay", SoilKind::Clay)
        .grain(0.08, 0.75)
        .dust(0.8),
    laid(Till, "till", "Till", SoilKind::Till)
        .grain(0.5, 0.55)
        .by_ice()
        .blanket()
        .dust(0.1),
    laid(Outwash, "outwash", "Outwash gravel", SoilKind::Sand)
        .grain(0.88, 0.3)
        .by_ice()
        .dust(1.),
    laid(Shore, "shore", "Shore sand", SoilKind::Sand)
        .grain(0.95, 0.2)
        .dust(0.3),
    laid(Loess, "loess", "Loess", SoilKind::Loess)
        .grain(0.35, 0.9)
        .blanket()
        .dust(0.2),
];
impl Deposit {
    pub const ALL: [Self; 7] = [Alluvium, Fan, LakeBed, Till, Outwash, Shore, Loess];
    pub fn facts(self) -> &'static DepositFacts {
        &FACTS[self as usize]
    }
    pub fn name(self) -> &'static str {
        self.facts().name
    }
    /// Texture where the deposit lies `above_m` over its river: a floodplain's own
    /// floods leave finer silt than the terraces above them.
    pub fn texture(self, above_m: f64, flood_stage_m: f64) -> f64 {
        let f = self.facts();
        if f.by_river && f.texture < 0.6 && above_m < flood_stage_m {
            f.texture - 0.12
        } else {
            f.texture
        }
    }
    /// How much silt the wind lifts from it where the air is `dryness` dry, nought to
    /// one: ice-laid ground blew in the ice's own winds, the rest only where it is dry.
    pub fn dust(self, dryness: f64) -> f64 {
        let f = self.facts();
        f.dust * if f.by_ice { 1. } else { dryness.clamp(0., 1.) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_follows_the_order_of_its_kinds() {
        for (i, d) in Deposit::ALL.into_iter().enumerate() {
            assert_eq!(FACTS[i].deposit, d);
        }
        assert!(Loess.facts().bases > Outwash.facts().bases);
        assert!(Alluvium.texture(1., 3.) < Alluvium.texture(10., 3.));
        // Outwash blows in any climate; a lake bed only where it lies dry.
        assert!(Outwash.dust(0.) > 0.9 && LakeBed.dust(0.) == 0.);
        assert!(LakeBed.dust(1.) > Alluvium.dust(1.));
    }
}
