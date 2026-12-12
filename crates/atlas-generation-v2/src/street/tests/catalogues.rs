//! The street catalogues are closed over their keys, and the choosers that draw from
//! them follow their ground.
use super::*;
use crate::{
    chance::Chance,
    civilization::{LandUse, Trade},
    crafts::Craft,
    street::siting::site_grade,
    urban::DistrictTrait,
};
use atlas_catalogue::check_closed;

fn neighborhood(name: &str) -> Neighborhood {
    Neighborhood {
        id: Id::from_name(name),
        district: Some(Id::from_name("district")),
        settlement: Id::from_name("town"),
        tract: None,
        geometry: rectangle(Bounds(0., 0., 200., 200.)),
        demand: Demand {
            housing: 0.6,
            work: 0.4,
            trade: 0.5,
            civic: 0.4,
            green: 0.3,
            access: 0.6,
            density: 0.6,
            permeability: 0.6,
        },
        census: Some(2_000),
        wealth: 0.5,
        culture: None,
        faith: None,
        farm: None,
        civic_order: CivicOrder::CouncilOfElders,
        posture: CivicOrder::CouncilOfElders.item().posture,
        role: None,
        social: None,
        traits: vec![],
        practised_craft: None,
        style: StreetStyle::OrganicWeb,
    }
}

#[test]
fn street_catalogues_are_closed() {
    assert_eq!(check_closed::<StreetKind>(), Ok(()));
    assert_eq!(check_closed::<StreetStyle>(), Ok(()));
    assert_eq!(check_closed::<HoldingUse>(), Ok(()));
    assert_eq!(check_closed::<TradeSpecialty>(), Ok(()));
    assert_eq!(check_closed::<PremisesKind>(), Ok(()));
    assert_eq!(check_closed::<ServiceKind>(), Ok(()));
}

#[test]
fn street_style_follows_order_craft_and_ground() {
    let c = StreetControls::default();
    let count = |area: &Neighborhood, site: SiteSignals, style: StreetStyle| {
        (0..200)
            .filter(|&seed| resolve_street_style(area, site, &c, seed) == style)
            .count()
    };
    let flat = SiteSignals::default();

    let mut sacred = neighborhood("sacred");
    sacred.civic_order = CivicOrder::Theocracy;
    sacred.posture = CivicOrder::Theocracy.item().posture;
    sacred.traits = vec![DistrictTrait::HallowedGround];
    sacred.practised_craft = Some(Craft::Hallowed);
    let radial = count(&sacred, flat, StreetStyle::RadialCompass);
    assert!(
        radial > 150,
        "a hallowed theocracy rings its sanctuary: {radial}/200"
    );

    let plain = neighborhood("plain");
    let steep = SiteSignals {
        mean_slope: 0.25,
        ..flat
    };
    let terraced_flat = count(&plain, flat, StreetStyle::TerracedHillside);
    let terraced_steep = count(&plain, steep, StreetStyle::TerracedHillside);
    assert!(
        terraced_steep > 150 && terraced_flat < 20,
        "steep ground terraces: {terraced_steep} steep, {terraced_flat} flat"
    );

    let mut farm = neighborhood("farm");
    farm.farm = Some(LandUse::Arable);
    assert_eq!(count(&farm, steep, StreetStyle::OrganicWeb), 200);
}

#[test]
fn holding_use_follows_frontage_and_farm_land() {
    let c = HoldingControls::default();
    let area = neighborhood("market ward");
    let site = |street_kind, square_facing| ParcelSiteContext {
        street_kind,
        corner: false,
        square_facing,
        interior_court: false,
        local_intensity: 0.7,
        grade: 0.02,
        ground: StreetGround {
            woodland: 0.1,
            fertility: 0.4,
            hazard: 0.,
        },
    };
    let draw = Chance::for_seed(5, "holding use test");
    let trading = |s: ParcelSiteContext| {
        (0..300)
            .filter(|&n| {
                allocate_holding_use(&area, s, &c, draw, [f64::from(n), 3.]) == HoldingUse::Trading
            })
            .count()
    };
    let square = trading(site(StreetKind::Principal, true));
    let alley = trading(site(StreetKind::Alley, false));
    assert!(
        square > 3 * alley.max(10),
        "trade takes the square, not the alley: {square} vs {alley}"
    );

    let mut farm = neighborhood("farm");
    farm.farm = Some(LandUse::Pasture);
    assert_eq!(
        allocate_holding_use(&farm, site(StreetKind::Track, false), &c, draw, [1., 1.]),
        HoldingUse::Pasture
    );
    let mut estate = neighborhood("estate");
    estate.social = Some(SocialCharacter::Estates);
    let court = ParcelSiteContext {
        interior_court: true,
        ..site(StreetKind::Lane, false)
    };
    assert_eq!(
        allocate_holding_use(&estate, court, &c, draw, [1., 1.]),
        HoldingUse::Garden
    );
}

#[test]
fn signature_trades_are_distinct_and_follow_the_craft() {
    let mut forge = neighborhood("forge ward");
    forge.practised_craft = Some(Craft::Fire);
    forge.style = StreetStyle::FoundrySpines;
    let plain = neighborhood("plain ward");
    let mut with_forge = 0;
    for seed in 0..100 {
        let draw = Chance::for_seed(seed, "signature trades test");
        let trades = draw_signature_trades(&forge, Some(Trade::Ore), draw);
        assert_eq!(trades.len(), 3);
        assert!(trades
            .iter()
            .all(|t| trades.iter().filter(|u| *u == t).count() == 1));
        with_forge += usize::from(trades.contains(&TradeSpecialty::FireForge));
        let ordinary = draw_signature_trades(&plain, Some(Trade::Ore), draw);
        assert!(
            ordinary.iter().all(|t| t.item().craft.is_none()),
            "a craft trade needs its craft: {ordinary:?}"
        );
    }
    assert!(
        with_forge > 70,
        "a fire city's forge ward forges: {with_forge}/100"
    );
}

#[test]
fn a_site_across_a_slope_is_as_steep_as_one_down_it() {
    let cliff = |p: Point| Ok(0.85 * p[0] + 0.85 * p[1]);
    // A footprint whose interior lies along the contour from the entry.
    let across = rectangle(Bounds(4., -4., 8., 0.));
    let grade = site_grade(&cliff, [0., 4.], &across).unwrap();
    assert!(
        grade > 1.0,
        "the cliff reads steep across its contour: {grade}"
    );
    let flat = |_: Point| Ok(3.);
    assert_eq!(site_grade(&flat, [0., 4.], &across).unwrap(), 0.);
}
