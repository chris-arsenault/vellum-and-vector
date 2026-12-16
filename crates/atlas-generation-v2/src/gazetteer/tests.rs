use super::*;
use atlas_map::regions::rectangle;
use atlas_spatial::geometry::NativeGeos;

fn offer(n: u8, layer: &str, kind: &str, area: Bounds) -> Offer {
    Offer {
        id: Id::v5(Id::NIL, &[n]),
        layer: layer.into(),
        kind: kind.into(),
        geometry: rectangle(area),
        owner: "test".into(),
        attributes: json!({}),
        subject: Default::default(),
    }
}
fn place(o: &Offer) -> Option<&str> {
    o.attributes.get("place").and_then(Value::as_str)
}

/// Reference records are left out, mapped records shown as they are, and standalone
/// places marked; land is a continent or an island by its size.
#[test]
fn publication_hides_reference_maps_the_rest_and_marks_places() {
    let k = NativeGeos::new(0.01).unwrap();
    let shown = compose(
        &k,
        vec![
            offer(
                1,
                "magic",
                "aurora:deposition-potential",
                Bounds(0., 0., 1., 1.),
            ),
            offer(2, "surface-cover", "stand", Bounds(0., 0., 1., 1.)),
            offer(6, "rivers", "stream", Bounds(0., 0., 1., 1.)),
            offer(7, "coastlines", "coastline", Bounds(0., 0., 1., 1.)),
            offer(3, "lakes", "lake", Bounds(0., 0., 1_000., 1_000.)),
            offer(4, "landmasses", "landmass", Bounds(0., 0., 2.0e6, 1.0e6)),
            offer(
                5,
                "landmasses",
                "landmass",
                Bounds(0., 0., 10_000., 10_000.),
            ),
        ],
    )
    .unwrap();
    let ids: Vec<Id> = shown.iter().map(|o| o.id).collect();
    for reference in [1, 2, 6] {
        assert!(
            !ids.contains(&Id::v5(Id::NIL, &[reference])),
            "reference record {reference} was shown"
        );
    }
    let coast = shown.iter().find(|o| o.kind == "coastline").unwrap();
    assert_eq!(place(coast), None);
    let lake = shown.iter().find(|o| o.kind == "lake").unwrap();
    assert_eq!(place(lake), Some("lake"));
    let lands: Vec<_> = shown
        .iter()
        .filter(|o| o.kind == "landmass")
        .map(place)
        .collect();
    assert!(lands.contains(&Some("continent")) && lands.contains(&Some("island")));
}

/// Forest patches near each other join into one named forest, a distant patch into
/// another; each patch stays on the biome map too.
#[test]
fn nearby_forest_patches_join_into_one_place() {
    let k = NativeGeos::new(0.01).unwrap();
    let shown = compose(
        &k,
        vec![
            offer(
                1,
                "biomes",
                "seasonal-forest",
                Bounds(0., 0., 50_000., 50_000.),
            ),
            offer(
                2,
                "biomes",
                "rain-forest",
                Bounds(60_000., 0., 90_000., 40_000.),
            ),
            offer(
                3,
                "biomes",
                "needleleaf-forest",
                Bounds(500_000., 0., 550_000., 50_000.),
            ),
        ],
    )
    .unwrap();
    let forests: Vec<_> = shown
        .iter()
        .filter(|o| place(o) == Some("forest"))
        .collect();
    assert_eq!(forests.len(), 2, "two forests, the near patches joined");
    let joined = forests
        .iter()
        .find(|o| o.attributes.get("members").is_some())
        .expect("the near patches form one forest");
    assert_eq!(
        joined.attributes["members"].as_array().map(Vec::len),
        Some(2)
    );
    // The far patch is a forest by itself: it keeps its identity as the place.
    assert!(forests.iter().any(|o| o.id == Id::v5(Id::NIL, &[3])));
    assert_eq!(
        shown
            .iter()
            .filter(|o| o.layer == "biomes" && o.attributes.get("members").is_none())
            .count(),
        3
    );
}
/// A finer map that finds small woods beside a forest still shows the same forest: the
/// joined place is the one its largest patch is, whichever patches join it.
#[test]
fn a_joined_place_is_the_place_its_largest_record_is() {
    let k = NativeGeos::new(0.01).unwrap();
    let great = |n| {
        let area = Bounds(0., 0., 80_000., 80_000.);
        offer(n, "biomes", "seasonal-forest", area)
    };
    let small = |n, x: f64| {
        let area = Bounds(x, 0., x + 5_000., 5_000.);
        offer(n, "biomes", "rain-forest", area)
    };
    for n in 1..8 {
        let forest = great(n);
        let shown = compose(&k, vec![small(20, 90_000.), forest, small(21, 85_000.)]).unwrap();
        let joined = shown
            .iter()
            .find(|o| o.attributes.get("members").is_some())
            .expect("the woods join the forest");
        assert_eq!(joined.subject.place_id, Some(great(n).id));
    }
}
/// An individual is shown on the instance it was raised from and never on its own;
/// every shown record carries its tier.
#[test]
fn individuals_are_shown_on_their_instances() {
    let k = NativeGeos::new(0.01).unwrap();
    let summit = offer(1, "geology", "summit", Bounds(0., 0., 10., 10.));
    let mut individual = offer(2, "notables", "individual", Bounds(0., 0., 10., 10.));
    individual.attributes = json!({"instance": summit.id, "salience": 5_900.});
    let shown = compose(&k, vec![individual, summit.clone()]).unwrap();
    assert_eq!(shown.len(), 1);
    let peak = &shown[0];
    assert_eq!(peak.id, summit.id);
    assert_eq!(peak.attributes["individual"]["salience"], 5_900.);
    assert_eq!(peak.attributes["tier"], "everyday");
    assert_eq!(place(peak), Some("peak"));
}
/// A biome region shows the living things its community record lists, a place joined
/// from regions lists those of them all, the community record itself stays out, and a
/// lair is a place of its own.
#[test]
fn biome_places_list_their_living_things_and_lairs_are_places() {
    let k = NativeGeos::new(0.01).unwrap();
    let a = offer(
        1,
        "biomes",
        "seasonal-forest",
        Bounds(0., 0., 10_000., 10_000.),
    );
    let b = offer(
        2,
        "biomes",
        "seasonal-forest",
        Bounds(12_000., 0., 20_000., 10_000.),
    );
    let community = |n: u8, region: &Offer, species: &str| {
        let mut c = offer(n, "wildlife", "community", Bounds(0., 0., 1., 1.));
        c.attributes = json!({"region": region.id, "species": [{"id": species}]});
        c
    };
    let shown = compose(
        &k,
        vec![
            community(3, &a, "oak"),
            community(4, &b, "elm"),
            a.clone(),
            b.clone(),
            offer(5, "wildlife", "lair", Bounds(50_000., 0., 60_000., 10_000.)),
        ],
    )
    .unwrap();
    assert!(!shown.iter().any(|o| o.kind == "community"));
    let listed = |o: &Offer| -> Vec<String> {
        o.attributes["species"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|s| s["id"].as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    let first = shown.iter().find(|o| o.id == a.id).unwrap();
    assert_eq!(listed(first), ["oak"]);
    let joined = shown
        .iter()
        .find(|o| o.attributes.get("members").is_some())
        .unwrap();
    assert_eq!(listed(joined), ["oak", "elm"]);
    let lair = shown.iter().find(|o| o.kind == "lair").unwrap();
    assert_eq!(place(lair), Some("lair"));
}
