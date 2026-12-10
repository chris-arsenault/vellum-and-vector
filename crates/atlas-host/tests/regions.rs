#![cfg(not(target_arch = "wasm32"))]
use atlas_gis::geometry::NativeGeos;
use atlas_map::regions::{change_navigation, draw_region, region_choices, RegionInput};
use atlas_map::spatial::{Overlay, Predicate, SpatialKernel};
use atlas_map::{
    Bounds, Geometry, Id, MapNavigationState, MapRef, MapRegion, MapView, NavigationChange,
    Position, RegionCandidate, RegionDrawing, RegionGeometry, RegionQuery,
};
use serde_json::json;

fn id(name: &str) -> Id {
    Id::from_name(name)
}

fn rectangle(w: f64, s: f64, e: f64, n: f64) -> Geometry {
    Geometry::Polygon {
        coordinates: vec![vec![
            Position::xy(w, s),
            Position::xy(e, s),
            Position::xy(e, n),
            Position::xy(w, n),
            Position::xy(w, s),
        ]],
    }
}
fn region(shape: Geometry) -> RegionGeometry {
    serde_json::from_value(serde_json::to_value(shape).unwrap()).unwrap()
}

#[test]
fn parent_accepts_a_district_edge_rounded_to_map_precision() {
    use atlas_map::regions::contains_outline;
    let kernel = NativeGeos::new(1.).unwrap();
    let triangle = |a, b, c| Geometry::Polygon {
        coordinates: vec![vec![a, b, c, a]],
    };
    let origin = Position::xy(0., 0.);
    let east = Position::xy(12., 0.);
    let parent = triangle(origin, east, Position::xy(12., 5.));
    let district = |y| triangle(origin, east, Position::xy(4., y));
    assert!(!kernel
        .relation(&parent, &district(2.), Predicate::Covers)
        .unwrap());
    assert!(contains_outline(&parent, &district(2.), &kernel).unwrap());
    assert!(!contains_outline(&parent, &district(3.), &kernel).unwrap());
}
fn shape(region: &RegionGeometry) -> Geometry {
    serde_json::from_value(serde_json::to_value(region).unwrap()).unwrap()
}
fn supplied() -> (RegionInput, RegionQuery, NativeGeos) {
    let map = serde_json::from_value(json!({
        "reference":{"mapId":id("island"),"revision":id("one")},"worldId":id("world"),"name":"Island",
        "primarySpaceId":id("surface"),"profile":"world",
        "footprint":rectangle(0.0,0.0,100.0,100.0),"bounds":[0,0,100,100],"parent":null,"state":"complete","layers":[],
        "regionScale":{"level":0,"nextArea":400,"subdivision":7,"minimumWidth":0.1,"enabled":true},
        "spaces":[{"id":id("surface"),"parentSpaceId":null,"bounds":[0,0,100,100],"metresPerUnit":1,"precision":0.000001,"periodicWidth":null,
            "frame":{"origin":[0,0,0],"rotation":0,"floor":null}}]
    })).unwrap();
    (
        RegionInput {
            map,
            navigation: MapNavigationState::default(),
            sources: vec![RegionCandidate {
                name: "Island".into(),
                geometry: region(rectangle(10.0, 10.0, 30.0, 30.0)),
            }],
            anchors: vec![],
            ocean: None,
            breaks: vec![],
        },
        RegionQuery {
            space_id: id("surface"),
            parent_id: None,
            editing_id: None,
            position: Some(Position::xy(20.0, 20.0)),
            viewport: Bounds(0.0, 0.0, 100.0, 100.0),
            cuts: vec![],
        },
        NativeGeos::new(1e-6).unwrap(),
    )
}
fn kept(name: &str, bounds: Bounds) -> MapRegion {
    MapRegion {
        id: name.into(),
        name: name.into(),
        space_id: id("surface"),
        parent_id: None,
        geometry: region(rectangle(bounds.0, bounds.1, bounds.2, bounds.3)),
        child: None,
    }
}
#[test]
fn interior_holes_are_filled_on_region_selection_and_drawing() {
    let (mut input, query, kernel) = supplied();
    let island = kernel
        .overlay(
            &rectangle(10.0, 10.0, 30.0, 30.0),
            &rectangle(22.0, 22.0, 25.0, 25.0),
            Overlay::Difference,
        )
        .unwrap()
        .unwrap();
    input.sources[0].geometry = region(island.clone());
    let result = region_choices(&input, &query, &kernel).unwrap();
    assert!(!result.candidates.is_empty());
    let selected = shape(&result.candidates[0].geometry);
    assert!(kernel
        .relation(&selected, &island, Predicate::Covers)
        .unwrap());
    // Interior holes are never preserved on refined child selections.
    assert!(kernel
        .relation(
            &selected,
            &rectangle(23.0, 23.0, 24.0, 24.0),
            Predicate::Covers
        )
        .unwrap());

    let drawn = draw_region(
        &input,
        &RegionDrawing {
            query,
            geometry: island,
            tolerance: 0.0,
        },
        &kernel,
    )
    .unwrap()
    .candidate
    .unwrap();
    assert!(kernel
        .relation(
            &shape(&drawn.geometry),
            &rectangle(23.0, 23.0, 24.0, 24.0),
            Predicate::Covers
        )
        .unwrap());
}

#[test]
fn coastal_region_includes_adjacent_ocean_instead_of_clipping_at_shoreline() {
    let (mut input, query, kernel) = supplied();
    // Ocean covers everything west of x=10 and south of y=10 (plus a coastal bay into the region).
    let west_sea = rectangle(0.0, 0.0, 10.0, 100.0);
    let south_sea = rectangle(0.0, 0.0, 100.0, 10.0);
    let bay = rectangle(10.0, 15.0, 16.0, 25.0);
    input.ocean = Some(
        kernel
            .union_all(&[west_sea, south_sea, bay])
            .unwrap()
            .unwrap(),
    );
    input.sources[0].name = "Coastal Reach".into();
    input.sources[0].geometry = region(
        kernel
            .overlay(
                &rectangle(10.0, 10.0, 30.0, 30.0),
                &rectangle(10.0, 15.0, 16.0, 25.0),
                Overlay::Difference,
            )
            .unwrap()
            .unwrap(),
    );
    let result = region_choices(&input, &query, &kernel).unwrap();
    let best = shape(&result.candidates[0].geometry);
    // Framed coastal selection includes the bay AND offshore sea west of x=10.
    assert!(
        kernel
            .relation(
                &best,
                &Geometry::Point {
                    coordinates: Position::xy(13.0, 20.0)
                },
                Predicate::Covers
            )
            .unwrap(),
        "coastal bay water should be included in framed region"
    );
    assert!(
        kernel
            .relation(
                &best,
                &Geometry::Point {
                    coordinates: Position::xy(7.0, 20.0)
                },
                Predicate::Covers
            )
            .unwrap(),
        "adjacent offshore ocean should be included instead of clipping flush at coastline"
    );
}

#[test]
fn inland_region_frames_to_nearby_natural_breaks_and_offers_sheet_option() {
    let (mut input, query, kernel) = supplied();
    input.sources[0].name = "Highland Realm".into();
    input.sources[0].geometry = region(rectangle(30.0, 30.0, 50.0, 50.0));
    // Adjacent small valley to the east (fits inside framing ceiling) and huge distant plain.
    let east_valley = rectangle(50.0, 32.0, 56.0, 48.0);
    let huge_plain = rectangle(0.0, 0.0, 30.0, 100.0);
    input.breaks = vec![region(east_valley), region(huge_plain)];
    let query = RegionQuery {
        position: Some(Position::xy(40.0, 40.0)),
        ..query
    };
    let result = region_choices(&input, &query, &kernel).unwrap();
    assert!(
        result.candidates.len() >= 2,
        "expected both natural feature-broken frame and rectangular sheet option, got {}",
        result.candidates.len()
    );
    // Top candidate uses the neighboring natural break (east_valley) without swallowing the whole map.
    let natural = shape(&result.candidates[0].geometry);
    assert!(
        kernel
            .relation(
                &natural,
                &Geometry::Point {
                    coordinates: Position::xy(54.0, 40.0)
                },
                Predicate::Covers
            )
            .unwrap(),
        "natural frame should include adjacent bordering feature break"
    );
    assert!(
        result.candidates.iter().any(|c| c.name.contains("sheet")),
        "rectangular sheet alternative should also be offered"
    );
}
#[test]
fn oversized_landmasses_offer_local_districts_and_the_whole_shape() {
    let (mut input, query, kernel) = supplied();
    input.sources[0].geometry = region(rectangle(5.0, 5.0, 95.0, 95.0));
    input.anchors.push(Position::xy(18.0, 18.0));
    let result = region_choices(&input, &query, &kernel).unwrap();
    assert!(result
        .candidates
        .iter()
        .any(|candidate| candidate.name.contains('·')));
    assert!(result
        .candidates
        .iter()
        .any(|candidate| candidate.name == "Island"));
    assert!(kernel.area(&shape(&result.candidates[0].geometry)).unwrap() < 2000.0);
}
#[test]
fn dividing_lines_snap_to_existing_edges_and_pick_the_clicked_side() {
    let (input, query, kernel) = supplied();
    let drawn = draw_region(
        &input,
        &RegionDrawing {
            query: query.clone(),
            geometry: Geometry::LineString {
                coordinates: vec![Position::xy(20.0, 10.2), Position::xy(20.0, 29.8)],
            },
            tolerance: 0.5,
        },
        &kernel,
    )
    .unwrap();
    let query = RegionQuery {
        position: Some(Position::xy(15.0, 20.0)),
        cuts: drawn.cuts,
        ..query
    };
    let result = region_choices(&input, &query, &kernel).unwrap();
    let selected = shape(&result.candidates[0].geometry);
    assert!(kernel
        .relation(
            &selected,
            &Geometry::Point {
                coordinates: Position::xy(15.0, 20.0)
            },
            Predicate::Covers
        )
        .unwrap());
    assert!(!kernel
        .relation(
            &selected,
            &Geometry::Point {
                coordinates: Position::xy(25.0, 20.0)
            },
            Predicate::Covers
        )
        .unwrap());
}
#[test]
fn saved_regions_can_be_selected_and_do_not_cut_holes_in_temporary_selections() {
    let (mut input, query, kernel) = supplied();
    input
        .navigation
        .regions
        .push(kept("kept", Bounds(10.0, 10.0, 20.0, 30.0)));
    let click = RegionQuery {
        position: Some(Position::xy(15.0, 20.0)),
        ..query.clone()
    };
    assert_eq!(
        region_choices(&input, &click, &kernel)
            .unwrap()
            .child_id
            .as_deref(),
        Some("kept")
    );
    let drawing = RegionDrawing {
        query,
        geometry: rectangle(10.0, 10.0, 30.0, 30.0),
        tolerance: 0.0,
    };
    let drawn = draw_region(&input, &drawing, &kernel)
        .unwrap()
        .candidate
        .unwrap();
    assert!(kernel
        .relation(
            &shape(&drawn.geometry),
            &rectangle(11.0, 11.0, 19.0, 29.0),
            Predicate::Covers
        )
        .unwrap());
    assert!(change_navigation(
        &input.map,
        &input.navigation,
        NavigationChange::PutRegion(kept("overlapping", Bounds(10.0, 10.0, 30.0, 30.0))),
        &kernel,
    )
    .is_err());
}
#[test]
fn saved_views_and_refined_children_retain_region_identity_and_outline() {
    let (mut input, _, kernel) = supplied();
    let parent = kept("parent", Bounds(10.0, 10.0, 30.0, 30.0));
    let state = change_navigation(
        &input.map,
        &input.navigation,
        NavigationChange::PutRegion(parent.clone()),
        &kernel,
    )
    .unwrap();
    let view = MapView {
        id: "view".into(),
        name: "View".into(),
        region_id: Some(parent.id.clone()),
        settings: Default::default(),
    };
    let state =
        change_navigation(&input.map, &state, NavigationChange::PutView(view), &kernel).unwrap();
    assert!(change_navigation(
        &input.map,
        &state,
        NavigationChange::RemoveRegion(parent.id.clone()),
        &kernel
    )
    .is_err());
    input.navigation = change_navigation(
        &input.map,
        &state,
        NavigationChange::AttachChild {
            region_id: parent.id.clone(),
            child: MapRef {
                map_id: id("child"),
                revision: id("captured"),
            },
        },
        &kernel,
    )
    .unwrap();
    let refined = MapRef {
        map_id: id("child"),
        revision: id("refined"),
    };
    input.navigation = change_navigation(
        &input.map,
        &input.navigation,
        NavigationChange::AttachChild {
            region_id: parent.id.clone(),
            child: refined.clone(),
        },
        &kernel,
    )
    .unwrap();
    assert_eq!(input.navigation.regions[0].child, Some(refined));
    assert!(change_navigation(
        &input.map,
        &input.navigation,
        NavigationChange::AttachChild {
            region_id: parent.id.clone(),
            child: MapRef {
                map_id: id("other"),
                revision: id("captured"),
            },
        },
        &kernel,
    )
    .is_err());
    let mut changed = input.navigation.regions[0].clone();
    changed.geometry = region(rectangle(10.0, 10.0, 25.0, 30.0));
    assert!(change_navigation(
        &input.map,
        &input.navigation,
        NavigationChange::PutRegion(changed),
        &kernel
    )
    .is_err());
    let mut renamed = input.navigation.regions[0].clone();
    renamed.name = "New name".into();
    assert!(change_navigation(
        &input.map,
        &input.navigation,
        NavigationChange::PutRegion(renamed),
        &kernel
    )
    .is_ok());
}
#[test]
fn cylindrical_seam_fragments_form_one_selected_island() {
    let (mut input, mut query, kernel) = supplied();
    input.map.spaces[0].periodic_width = Some(100.0);
    input.sources[0].geometry = region(
        kernel
            .union_all(&[
                rectangle(0.0, 10.0, 10.0, 30.0),
                rectangle(90.0, 10.0, 100.0, 30.0),
            ])
            .unwrap()
            .unwrap(),
    );
    query.position = Some(Position::xy(5.0, 20.0));
    let result = region_choices(&input, &query, &kernel).unwrap();
    assert_eq!(result.candidates.len(), 1);
    let selected = shape(&result.candidates[0].geometry);
    assert!(kernel
        .relation(
            &selected,
            &Geometry::Point {
                coordinates: Position::xy(95.0, 20.0)
            },
            Predicate::Covers
        )
        .unwrap());
}

#[test]
fn surveyed_dry_land_can_be_divided_without_named_polygons() {
    let (mut input, query, kernel) = supplied();
    input.sources.clear();
    assert!(region_choices(&input, &query, &kernel)
        .unwrap()
        .candidates
        .is_empty());
    input.ocean = Some(Geometry::GeometryCollection { geometries: vec![] });
    let result = region_choices(&input, &query, &kernel).unwrap();
    assert!(!result.candidates.is_empty());
    for candidate in result.candidates {
        let selected = shape(&candidate.geometry);
        assert!(candidate.name.starts_with("Landmass"));
        assert!(kernel.area(&selected).unwrap() < 10000.0);
        assert!(kernel
            .relation(
                &selected,
                &Geometry::Point {
                    coordinates: query.position.unwrap()
                },
                Predicate::Covers
            )
            .unwrap());
    }
}
