use super::coast_form::*;
use crate::past::{GreatCold, PastControls};
use atlas_catalogue::{Closed, Weighed};

#[test]
fn a_severer_great_cold_carves_fjords_nearer_the_equator() {
    let fjord = |glaciation: f64, latitude: f64| {
        let cold = GreatCold {
            past: PastControls {
                glaciation,
                ..Default::default()
            },
            ..Default::default()
        };
        CoastForm::Fjord.item().weight(&CoastGround {
            cold_c: Some(cold.air_c(latitude)),
            relief_m: Some(900.),
            concordance: None,
            margin: Margin::Continental,
            parent: None,
            wonders: Wonders::default(),
        })
    };
    assert!(fjord(0.8, 35.) > 0.5, "{}", fjord(0.8, 35.));
    assert_eq!(fjord(0.35, 35.), 0.);
    assert_eq!(fjord(0., 55.), 0.);
    assert!(
        fjord(0., 75.) > 0.5,
        "polar ice carves fjords without a great cold"
    );
}

#[test]
fn coast_forms_keep_the_catalogue_contract() {
    assert_eq!(atlas_catalogue::check_closed::<CoastForm>(), Ok(()));
}

#[test]
fn cold_high_ground_favours_fjords_and_warm_low_ground_barriers() {
    let odds = |latitude: f64, relief_m: f64| {
        let ground = CoastGround {
            cold_c: Some(GreatCold::default().air_c(latitude)),
            relief_m: Some(relief_m),
            concordance: None,
            margin: Margin::Rifted,
            parent: None,
            wonders: Wonders::default(),
        };
        let odds = COAST_FORMS.odds(&ground);
        let share = |form| {
            odds.iter()
                .filter(|(i, _)| i.entry.key == form)
                .map(|(_, s)| *s)
                .sum::<f64>()
        };
        (share(CoastForm::Fjord), share(CoastForm::BarrierAndLagoon))
    };
    let (fjord, barrier) = odds(62., 900.);
    assert!(fjord > 0.5 && barrier < 0.05, "{fjord} {barrier}");
    let (fjord, barrier) = odds(30., 20.);
    assert!(fjord == 0. && barrier > 0.5, "{fjord} {barrier}");
}

#[test]
fn ridges_along_the_shore_drown_into_a_dalmatian_coast_and_across_it_into_rias() {
    let share = |concordance: f64, form| {
        let ground = CoastGround {
            cold_c: Some(GreatCold::default().air_c(40.)),
            relief_m: Some(500.),
            concordance: Some(concordance),
            margin: Margin::Continental,
            parent: None,
            wonders: Wonders::default(),
        };
        COAST_FORMS
            .odds(&ground)
            .iter()
            .filter(|(i, _)| i.entry.key == form)
            .map(|(_, s)| *s)
            .sum::<f64>()
    };
    let (along, across) = (0.95, 0.1);
    assert!(share(along, CoastForm::Dalmatian) > 0.2);
    assert_eq!(share(across, CoastForm::Dalmatian), 0.);
    assert!(
        share(across, CoastForm::Ria) > share(along, CoastForm::Ria) + 0.1,
        "{} {}",
        share(across, CoastForm::Ria),
        share(along, CoastForm::Ria)
    );
}

#[test]
fn a_wonder_remakes_a_coast_whatever_form_it_had() {
    let share = |steam: f64, form| {
        let ground = CoastGround {
            cold_c: Some(GreatCold::default().air_c(65.)),
            relief_m: Some(1_000.),
            concordance: None,
            margin: Margin::Continental,
            parent: Some(CoastForm::Fjord),
            wonders: Wonders {
                steam,
                ..Wonders::default()
            },
        };
        COAST_FORMS
            .odds(&ground)
            .iter()
            .filter(|(i, _)| i.entry.key == form)
            .map(|(_, s)| *s)
            .sum::<f64>()
    };
    assert_eq!(share(0., CoastForm::SteamFractured), 0.);
    assert!(share(0.5, CoastForm::SteamFractured) > 0.3);
    assert_eq!(share(1., CoastForm::SteamFractured), 1.);
    assert_eq!(share(0., CoastForm::Breached), 0.);
}

#[test]
fn a_parent_reach_limits_its_sub_reaches_to_its_children() {
    let ground = CoastGround {
        cold_c: Some(GreatCold::default().air_c(65.)),
        relief_m: Some(1_000.),
        concordance: None,
        margin: Margin::Continental,
        parent: Some(CoastForm::BarrierAndLagoon),
        wonders: Wonders::default(),
    };
    assert_eq!(CoastForm::Fjord.item().weight(&ground), 0.);
    assert!(CoastForm::HeadlandAndBay.item().weight(&ground) > 0.);
}
