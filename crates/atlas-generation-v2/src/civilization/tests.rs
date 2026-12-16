use super::*;
use atlas_spatial::geometry::NativeGeos;
mod places;
mod works;

fn domain<'a>(
    k: &'a dyn SpatialKernel,
    inputs: &'a CivilInputs<'a>,
    frame: Bounds,
    detail: Detail,
) -> Domain<'a> {
    let outline = rectangle(frame);
    Domain {
        kernel: k,
        frame,
        detail,
        lineage: Lineage::of_world(42),
        scale: crate::scale::ScaleContext::of(
            frame,
            Default::default(),
            None,
            detail != Detail::World,
            None,
        ),
        inputs,
        land: Some(k.prepare_area(&outline).unwrap()),
        outline,
        water: k
            .index(
                &inputs
                    .rivers
                    .iter()
                    .map(|r| r.geometry.clone())
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
        height: Box::new(|_| Ok(100.)),
        wrap: None,
    }
}
/// Four towns of a region, each with a small built ground.
fn small_network() -> Settlements {
    let town = |name: &str, p: Point| Settlement {
        name: Some(name.into()),
        census: Some(4_000),
        ..Settlement::new(
            Id::from_name(name),
            p,
            rectangle(Bounds(p[0] - 60., p[1] - 60., p[0] + 60., p[1] + 60.)),
        )
    };
    Settlements::of(vec![
        town("Estuary", [2000., 4200.]),
        town("Mines", [7600., 3800.]),
        town("Fields", [4500., 8000.]),
        town("Landing", [8500., 8500.]),
    ])
}
