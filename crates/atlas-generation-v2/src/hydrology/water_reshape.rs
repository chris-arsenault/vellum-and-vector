//! How running and standing water, and the weather, reshaped the ground over the ages:
//! what they wore from each station, and where the drainage laid it.
use super::*;
use crate::hydrology::work::{Carrier, Ledger};

/// Metres running water wears from ground of unit erodibility, per square root of its
/// discharge in cubic metres a second, per unit of slope, before the incision control.
const STREAM_WEAR_M: f64 = 3000.;
/// Deepest running water wears a station, in metres.
const STREAM_WEAR_LIMIT_M: f64 = 1500.;
/// Share of a crest's height above its neighbours that weathering wears away in the
/// warmest, wettest climate, and that frost wears away in the coldest.
const WEATHERING: f64 = 0.35;
const FROST: f64 = 0.2;
/// Metres solution lowers soluble rock in the wettest climate, and the relief its pits
/// and hollows leave.
const SOLUTION_M: f64 = 40.;
const KARST_RELIEF_M: f64 = 60.;
/// Volume the flow at a station can carry on, in cubic metres per square metre of
/// station, per square root of discharge, at the slope of `SLOPE_FOR_CARRY`.
const CARRY_M: f64 = 400.;
const SLOPE_FOR_CARRY: f64 = 0.001;

/// What water and weather wore from every station and where the drainage laid it.
pub(super) fn reshape(
    net: &Drainage<'_, '_>,
    c: &WaterControls,
    water: &Runoff,
    seed: u64,
) -> Result<(Reshaping, Vec<HydroFeature>), String> {
    let Drainage { d, m, f, .. } = net;
    let d = *d;
    let n = m.points.len();
    let mut ledger = Ledger::new(n);
    let width = d.bounds.2 - d.bounds.0;
    let distance = |i: usize, j: usize| {
        let mut dx = m.points[j][0] - m.points[i][0];
        if m.wrap {
            dx -= (dx / width).round() * width;
        }
        dx.hypot(m.points[j][1] - m.points[i][1]).max(1.)
    };
    let slope = |i: usize| {
        f.toward[i].map_or(0., |j| {
            ((m.sites[i].height - m.sites[j].height) / distance(i, j)).max(0.)
        })
    };
    let land = |i: usize| m.active.has(i) && m.sites[i].coast >= 0.;
    let mut carried = vec![0.; n];
    for i in (0..n).filter(|&i| land(i)) {
        let s = m.sites[i];
        let t = s.climate;
        let erodible = 0.3 + 0.7 * s.permeability;
        // Running water: by discharge and slope.
        let stream = (STREAM_WEAR_M
            * (0.5 + c.incision)
            * erodible
            * water.runoff[i].max(0.).sqrt()
            * slope(i))
        .min(STREAM_WEAR_LIMIT_M);
        if stream > 5. {
            ledger.texture(i, (0.6 * stream).min(400.), Texture::Dissection);
        }
        // Weather wears crests toward the ground around them: deeply where warm and wet,
        // and by frost where cold.
        let around: Vec<f64> = m.neighbors(i).map(|j| m.sites[j].height).collect();
        let crest = if around.is_empty() {
            0.
        } else {
            (s.height - around.iter().sum::<f64>() / around.len() as f64).max(0.)
        };
        let warm_wet = ((t.temperature_c + 5.) / 30.).clamp(0., 1.2)
            * (t.rainfall_mm_year / 1500.).clamp(0., 1.3);
        let cold = ((2. - t.temperature_c) / 15.).clamp(0., 1.);
        let weathered = crest * erodible * (WEATHERING * warm_wet + FROST * cold);
        // Solution: soluble rock in a wet climate is lowered and pitted; what it loses
        // leaves dissolved.
        let wet = ((t.rainfall_mm_year - 600.) / 1000.).clamp(0., 1.);
        let solution = if s.permeability > 0.75 {
            SOLUTION_M * wet
        } else {
            0.
        };
        if solution > 0. {
            ledger.texture(i, KARST_RELIEF_M * wet, Texture::Karst);
        }
        ledger.worn[i] = stream + weathered + solution;
        carried[i] = stream + weathered;
        ledger.exported += solution * m.area();
    }
    let upstream_slope = {
        let mut steepest = vec![0f64; n];
        for &i in &water.order {
            if let Some(j) = f.toward[i] {
                steepest[j] = steepest[j].max(slope(i));
            }
        }
        steepest
    };
    let toward = |i: usize| f.toward[i];
    let capacity = |i: usize| {
        m.area() * CARRY_M * water.runoff[i].max(0.).sqrt() * (slope(i) / SLOPE_FOR_CARRY).min(10.)
    };
    // A hollow fills flat to the level it spills at; plains build only a little.
    let hollow = |i: usize| f.spill[i] - m.sites[i].height;
    let room = |i: usize| if hollow(i) > 1. { hollow(i) } else { 30. };
    let kind = |i: usize| {
        if hollow(i) > 1.
            || f.toward[i].is_none()
                && f.drains[i]
                    .as_ref()
                    .is_some_and(|dr| matches!(dr.outlet.kind, OutletKind::ClosedBasin))
        {
            Deposit::LakeBed
        } else if upstream_slope[i] > 0.005 && slope(i) < 0.3 * upstream_slope[i] {
            Deposit::Fan
        } else {
            Deposit::Alluvium
        }
    };
    Carrier {
        order: &water.order,
        toward: &toward,
        capacity: &capacity,
        room: &room,
        kind: &kind,
    }
    .route(m, &carried, &mut ledger);
    let cause = d.id("water work", 0);
    let mut forms = ledger.landforms(d, m, cause)?;
    forms.extend(deltas(d, c, m, f, water, &ledger, seed)?);
    Ok((ledger.into_reshaping(d, m, seed, &c.shaping), forms))
}
/// Metres of water a delta builds through before it stands as land.
const SHELF_DEPTH_M: f64 = 40.;
/// The land rivers built into the sea from the sediment they carried off the land: a
/// lobe at each mouth as large as the share of the load the coast kept, more in
/// sheltered seas and for rivers that tend to build deltas, never more than a small
/// share of the catchment.
#[expect(
    clippy::too_many_arguments,
    reason = "A delta is built from the map, its controls, stations, drainage, discharge and what left the land, drawn with the map's chance"
)]
fn deltas(
    d: &Domain<'_>,
    c: &WaterControls,
    m: &Mesh,
    f: &Watershed,
    water: &Runoff,
    ledger: &Ledger,
    seed: u64,
) -> Result<Vec<HydroFeature>, String> {
    let draw = crate::chance::Chance::for_seed(seed, "delta lobes");
    let mut out = vec![];
    for i in 0..m.points.len() {
        let Some(drain) = f.drains[i].as_ref() else {
            continue;
        };
        // Continuous physical catchment requirement (never drops to 0 below 1 km spacing).
        let min_basin = m.area() * 12.;
        if ledger.left[i] <= 0.
            || water.area[i] < min_basin
            || m.sites[i].coast < 0.
            || m.sites[i].height <= 0.
            || !matches!(drain.outlet.kind, OutletKind::Ocean | OutletKind::InlandSea)
        {
            continue;
        }
        let exposure = m.sites[i].climate.marine_exposure.clamp(0., 1.);
        let kept = ledger.left[i] * (0.01 + 0.03 * c.deltas) * (1. - 0.7 * exposure);
        let area = (kept / SHELF_DEPTH_M)
            .min(0.02 * water.area[i])
            .min((2. * d.spacing).powi(2));
        let radius = (area / std::f64::consts::PI).sqrt();
        if radius < d.spacing * 0.1 {
            continue;
        }
        let p = m.points[i];
        let q = drain.contact;
        let len = (q[0] - p[0]).hypot(q[1] - p[1]).max(1.);
        let seaward = [(q[0] - p[0]) / len, (q[1] - p[1]) / len];
        let centre = [
            q[0] + seaward[0] * radius * 0.5,
            q[1] + seaward[1] * radius * 0.5,
        ];
        let lobe = draw.about(&(i as u64).to_be_bytes());
        let ring: Vec<Point> = (0..=24)
            .map(|k| {
                let a = std::f64::consts::TAU * f64::from(k % 24) / 24.;
                let r = radius * (1. + 0.3 * lobe.signed([f64::from(k % 24), 0.]));
                [centre[0] + a.cos() * r, centre[1] + a.sin() * r]
            })
            .collect();
        let shape = Geometry::Polygon {
            coordinates: vec![ring.into_iter().map(Position::XY).collect()],
        };
        if let Some(g) = d.clip(&shape)? {
            let id = d.id("delta lobe", i);
            out.push(HydroFeature::new(
                id,
                "geology",
                "emergent-shore",
                g,
                drain.outlet.id,
            ));
        }
    }
    Ok(out)
}
