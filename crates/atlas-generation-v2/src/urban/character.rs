use super::*;
use crate::civilization::{OpportunityKind, SettlementRole, Trade};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EconomicRole {
    #[serde(rename = "economic.market-exchange")]
    Market,
    #[serde(rename = "economic.craft-workshops")]
    Workshops,
    #[serde(rename = "economic.freight-hub")]
    Freight,
    #[serde(rename = "economic.food-provision")]
    Provision,
    #[serde(rename = "economic.household-services")]
    Households,
    #[serde(rename = "economic.learned-services")]
    Learned,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SocialCharacter {
    #[serde(rename = "social.crowded-tenements")]
    Tenements,
    #[serde(rename = "social.patrician-estates")]
    Estates,
    #[serde(rename = "social.guild-commons")]
    Guild,
    #[serde(rename = "social.newcomer-quarter")]
    Newcomers,
    #[serde(rename = "social.free-commons")]
    FreeCommons,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DistrictTrait {
    #[serde(rename = "trait.ordinary")]
    Ordinary,
    #[serde(rename = "trait.veil-discontinuity")]
    Veil,
    #[serde(rename = "trait.greenwood-encroachment")]
    Greenwood,
    #[serde(rename = "trait.salt-ossuary")]
    Ossuary,
    #[serde(rename = "trait.flood-exposure")]
    Flood,
    #[serde(rename = "trait.reliable-spring")]
    Spring,
    #[serde(rename = "trait.ancient-ruins")]
    Ruins,
    #[serde(rename = "trait.outgrown-wall")]
    OldWall,
    #[serde(rename = "trait.notable-resident")]
    Resident,
    #[serde(rename = "trait.creature-rookery")]
    Rookery,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TraitEvidence {
    pub kind: DistrictTrait,
    pub source: Id,
    pub geometry: Geometry,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SupportedTrait {
    pub kind: DistrictTrait,
    pub source: Option<Id>,
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Demand {
    pub housing: f64,
    pub work: f64,
    pub trade: f64,
    pub civic: f64,
    pub green: f64,
    pub access: f64,
    pub density: f64,
    pub permeability: f64,
}
impl Demand {
    pub(super) fn ground_use(&self) -> &'static str {
        [
            (self.housing, "Crowded housing"),
            (self.work, "Working ground"),
            (self.trade, "Trade frontage"),
            (self.civic, "Civic precinct"),
            (self.green, "Common ground"),
        ]
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap()
        .1
    }
    /// Strengths at the actual site. Higher grades and flooding disfavor building,
    /// accessible frontage supports business and open land can support a common.
    pub fn at_site(self, frontage: f64, built: f64, wet: f64, grade: f64) -> Self {
        let dry = (1. - wet.clamp(0., 1.)) / (1. + 3. * grade.abs());
        let access = 0.2 + 0.8 * frontage.clamp(0., 1.);
        Self {
            housing: self.housing * dry * (0.4 + 0.6 * built),
            work: self.work * dry * access,
            trade: self.trade * access,
            civic: self.civic * (0.4 + 0.6 * access) * dry,
            green: self.green * (1. - 0.7 * built) / (1. + grade.abs()),
            ..self
        }
    }
    pub(crate) fn compose(
        role: EconomicRole,
        social: SocialCharacter,
        traits: &[SupportedTrait],
        density: f64,
        use_mix: f64,
    ) -> Self {
        // A role supplies primary uses. Tenure and physical evidence add demands
        // to those uses and change the land or access needed to sustain them.
        let mut d = Self {
            housing: 0.25 + 0.25 * use_mix,
            work: 0.1 * use_mix,
            trade: 0.1 * use_mix,
            civic: 0.08,
            green: 0.1,
            access: 0.35,
            density,
            permeability: 0.55,
        };
        match role {
            EconomicRole::Market => {
                d.trade += 0.85;
                d.access += 0.6;
                d.civic += 0.25;
            }
            EconomicRole::Workshops => {
                d.work += 0.9;
                d.access += 0.35;
            }
            EconomicRole::Freight => {
                d.access += 0.65;
                d.trade += 0.5;
                d.work += 0.55;
            }
            EconomicRole::Provision => {
                d.work += 0.65;
                d.green += 0.25;
                d.access += 0.4;
            }
            EconomicRole::Households => {
                d.housing += 0.45;
                d.trade += 0.45;
                d.access += 0.25;
            }
            EconomicRole::Learned => {
                d.civic += 0.8;
                d.green += 0.35;
                d.housing += 0.2;
            }
        }
        match social {
            SocialCharacter::Tenements => {
                d.housing += 0.65;
                d.density += 0.3;
                d.permeability -= 0.2;
            }
            SocialCharacter::Estates => {
                d.green += 0.55;
                d.density -= 0.3;
                d.permeability -= 0.32;
            }
            SocialCharacter::Guild => {
                d.civic += 0.48;
                d.work += 0.35;
                d.permeability += 0.13;
            }
            SocialCharacter::Newcomers => {
                d.housing += 0.45;
                d.trade += 0.25;
                d.civic += 0.15;
            }
            SocialCharacter::FreeCommons => {
                d.green += 0.4;
                d.civic += 0.4;
                d.permeability += 0.3;
            }
        }
        for t in traits {
            match t.kind {
                DistrictTrait::Veil | DistrictTrait::Ruins => {
                    d.permeability -= 0.18;
                    d.civic += 0.14;
                }
                DistrictTrait::Greenwood | DistrictTrait::Flood | DistrictTrait::Rookery => {
                    d.green += 0.26;
                    d.permeability -= 0.12;
                }
                DistrictTrait::Spring | DistrictTrait::Ossuary => {
                    d.green += 0.15;
                    d.civic += 0.22;
                }
                DistrictTrait::OldWall => {
                    d.permeability -= 0.15;
                    d.green += 0.15;
                }
                DistrictTrait::Resident => {
                    d.trade += 0.2;
                    d.access += 0.12;
                }
                DistrictTrait::Ordinary => (),
            }
        }
        d.density = d.density.clamp(0.08, 1.);
        d.permeability = d.permeability.clamp(0.05, 1.);
        d
    }
}

pub(super) fn character(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    p: Point,
    c: &ProgramControls,
    previous: &[DistrictProgram],
    draw: Chance,
) -> Result<(EconomicRole, SocialCharacter, Vec<SupportedTrait>), String> {
    let reach = c.catchment_m;
    let livelihood = input
        .economy
        .livelihoods
        .iter()
        .find(|e| e.settlement == s.id);
    let wealth = livelihood.map_or(s.development, |e| e.prosperity);
    let trade = livelihood.map(|e| e.trade);
    let industrial = matches!(trade, Some(Trade::Craft | Trade::Ore | Trade::Timber)) as u8 as f64;
    let food = matches!(trade, Some(Trade::Fish | Trade::Grain | Trade::Livestock)) as u8 as f64;
    let mut arrivals = 0_f64;
    for way in &input.ways.segments {
        let d = input.kernel.distance(&point(p), &way.geometry)?;
        arrivals = arrivals.max(1. / (1. + (d / reach).powi(2)));
    }
    let contact = input
        .cultures
        .communities
        .iter()
        .filter(|a| a.settlement == s.id)
        .map(|a| 1. - a.members.iter().map(|(_, share)| *share).fold(0., f64::max))
        .fold(0., f64::max);
    let penalty = |n: usize| 1. + n as f64 * (0.4 + 5. * c.diversity);
    use EconomicRole::*;
    let roles = [
        (Market, 0.7 + 2. * arrivals),
        (Workshops, 0.6 + 2. * industrial),
        (
            Freight,
            0.2 + 2.5 * arrivals + (s.role == SettlementRole::Port) as u8 as f64,
        ),
        (Provision, 0.5 + 1.8 * food),
        (Households, 0.6 + s.development),
        (Learned, 0.3 + 1.5 * wealth),
    ];
    let role = draw
        .weighted(
            roles,
            |(r, _)| [*r as u8 as f64, 1.],
            |(r, w)| {
                w / penalty(
                    previous
                        .iter()
                        .filter(|d| d.settlement == s.id && d.role == *r)
                        .count(),
                )
            },
        )
        .unwrap()
        .0;
    use SocialCharacter::*;
    let societies = [
        (Tenements, 0.35 + c.density + 1. - wealth),
        (Estates, 0.2 + wealth * c.civic_order * 2.),
        (Guild, 0.4 + industrial + wealth),
        (Newcomers, 0.2 + contact * 4. + arrivals),
        (FreeCommons, 0.35 + food + 1. - c.civic_order),
    ];
    let social = draw
        .weighted(
            societies,
            |(r, _)| [*r as u8 as f64, 2.],
            |(r, w)| {
                w / penalty(
                    previous
                        .iter()
                        .filter(|d| d.settlement == s.id && d.social == *r)
                        .count(),
                )
            },
        )
        .unwrap()
        .0;
    let traits = traits(input, s, p, c, previous, draw)?;
    Ok((role, social, traits))
}
fn traits(
    input: &UrbanInputs<'_>,
    s: &Settlement,
    p: Point,
    c: &ProgramControls,
    previous: &[DistrictProgram],
    draw: Chance,
) -> Result<Vec<SupportedTrait>, String> {
    let reach = c.catchment_m;
    let penalty = |n: usize| 1. + n as f64 * (0.4 + 5. * c.diversity);
    let mut evidence = Vec::new();
    let mut add = |kind, id, g: &Geometry, strength: f64| -> Result<(), String> {
        let d = input.kernel.distance(&point(p), g)?;
        if d < reach && strength > 0. {
            evidence.push((kind, id, strength * (1. - d / reach)));
        }
        Ok(())
    };
    for e in input.opportunities {
        let kind = match e.kind {
            OpportunityKind::Veil => DistrictTrait::Veil,
            OpportunityKind::Greenwood => DistrictTrait::Greenwood,
            OpportunityKind::Salt => DistrictTrait::Ossuary,
            _ => continue,
        };
        add(kind, e.id, &e.geometry, e.strength)?;
    }
    for e in &c.trait_evidence {
        add(e.kind, e.source, &e.geometry, 1.)?;
    }
    for f in &input.water.landforms {
        let kind = match f.kind.as_str() {
            "floodplain" | "delta" => DistrictTrait::Flood,
            "spring" => DistrictTrait::Spring,
            _ => continue,
        };
        add(kind, f.id, &f.geometry, 1.)?;
    }
    evidence.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.cmp(&b.1)));
    let mut traits = Vec::new();
    for (kind, source, strength) in evidence {
        let n = previous
            .iter()
            .filter(|d| d.settlement == s.id && d.traits.iter().any(|t| t.kind == kind))
            .count();
        if kind != DistrictTrait::Ordinary
            && !traits.iter().any(|t: &SupportedTrait| t.kind == kind)
            && draw.about(&source.to_bytes()).unit(p)
                < strength * c.trait_prevalence / penalty(n).sqrt()
        {
            traits.push(SupportedTrait {
                kind,
                source: Some(source),
            });
        }
    }
    if traits.is_empty() {
        traits.push(SupportedTrait {
            kind: DistrictTrait::Ordinary,
            source: None,
        });
    }
    Ok(traits)
}
