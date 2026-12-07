//! Homeland domestication: each language family in [`Cultures::languages`] tames wild
//! everyday species from [`Biota`] suited to its homeland climate and its peoples' livings.
use super::*;
use crate::civilization::catalogues::GroundReader;
use crate::civilization::catalogues::Living;
use crate::civilization::peoples::FolkRank;
use crate::civilization::settlements::dist_m;
use crate::ecology::{Form, Kingdom, Role, Species};

/// Distance (m) over which wild species proximity decays exponentially during domestication.
const DOMESTICATE_RANGE_M: f64 = 2_500_000.;
/// Minimum species abundance for everyday domestication.
const MIN_WILD_ABUNDANCE: f64 = 0.3;

pub(super) fn domesticate(
    inputs: &WorkingLandInputs<'_>,
    ground: &GroundReader<'_>,
    draw: Chance,
) -> Result<Vec<Domesticate>, String> {
    let Some(biota) = inputs.biota else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    for lang in &inputs.cultures.languages {
        let peoples: Vec<&super::peoples::Folk> = inputs
            .cultures
            .folk
            .iter()
            .filter(|f| f.rank == FolkRank::People && f.family == lang.id)
            .collect();
        if peoples.is_empty() {
            continue;
        }
        let (winter_c, summer_c) = homeland_temperatures(ground, lang)?;
        let leans = |l: Living| peoples.iter().map(|p| p.ways.living(l)).fold(0., f64::max);
        let wanted = [
            (Domestic::Grain, leans(Living::Cultivation)),
            (Domestic::Pulse, leans(Living::Cultivation)),
            (Domestic::Fruit, leans(Living::Cultivation) * 0.8),
            (Domestic::Cap, leans(Living::Fungal)),
            (Domestic::Herd, leans(Living::Herding).max(0.1)),
            (
                Domestic::Draught,
                leans(Living::Cultivation).max(leans(Living::Herding)),
            ),
            (Domestic::Fowl, 0.3),
        ];
        for (n, (kind, need)) in wanted.into_iter().enumerate() {
            if need < 0.05 {
                continue;
            }
            if let Some(wild) = pick_species(
                biota,
                kind,
                lang.homeland,
                winter_c,
                summer_c,
                inputs.wrap,
                draw.about(&lang.id.to_bytes()).unit([n as f64, 0.]),
            ) {
                out.push(Domesticate {
                    id: child(lang.id, &format!("{kind:?} domesticate")),
                    wild,
                    kind,
                    family: lang.id,
                });
            }
        }
    }
    Ok(out)
}

fn homeland_temperatures(
    ground: &GroundReader<'_>,
    lang: &crate::languages::Family,
) -> Result<(f64, f64), String> {
    if let Some(g) = ground.at(lang.homeland)? {
        let summer = 2. * g.mean_c - g.winter_c;
        return Ok((g.winter_c, summer));
    }
    let mean = lang.homeground.temperature_c;
    Ok((mean - 8., mean + 8.))
}

#[allow(clippy::too_many_arguments)]
fn pick_species(
    biota: &Biota,
    kind: Domestic,
    homeland: Point,
    winter_c: f64,
    summer_c: f64,
    wrap: Option<f64>,
    u: f64,
) -> Option<Id> {
    let candidates: Vec<(Id, f64)> = biota
        .species
        .iter()
        .filter(|s| s.counted.is_none() && s.abundance >= MIN_WILD_ABUNDANCE && fits(s, kind))
        .filter(|s| {
            let t = &s.tolerance;
            winter_c >= t.winter_min_c - 6. && summer_c <= t.summer_max_c + 4.
        })
        .map(|s| {
            let d = dist_m(s.origin, homeland, wrap);
            (s.id, s.abundance * (-d / DOMESTICATE_RANGE_M).exp())
        })
        .collect();
    let weights: Vec<f64> = candidates.iter().map(|v| v.1).collect();
    crate::chance::ticket(u, &weights).map(|k| candidates[k].0)
}

fn fits(s: &Species, kind: Domestic) -> bool {
    match kind {
        Domestic::Grain => s.kingdom == Kingdom::Plant && s.form == Form::Grass,
        Domestic::Pulse => s.kingdom == Kingdom::Plant && s.form == Form::Herb,
        Domestic::Fruit => {
            s.kingdom == Kingdom::Plant && matches!(s.form, Form::Canopy | Form::Shrub)
        }
        Domestic::Cap => s.kingdom == Kingdom::Fungus && s.form == Form::Stalk,
        Domestic::Herd => {
            s.kingdom == Kingdom::Animal
                && s.form == Form::Walker
                && matches!(s.role, Role::Grazer | Role::Browser)
                && (0.6..3.5).contains(&s.size_m)
        }
        Domestic::Draught => {
            s.kingdom == Kingdom::Animal
                && s.form == Form::Walker
                && matches!(s.role, Role::Grazer | Role::Browser)
                && s.size_m >= 1.5
        }
        Domestic::Fowl => {
            s.kingdom == Kingdom::Animal
                && matches!(s.form, Form::Flyer | Form::Wader | Form::Walker)
                && s.size_m < 0.7
                && s.role != Role::Predator
        }
    }
}
