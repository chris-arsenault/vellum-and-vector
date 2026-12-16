//! Batch access to the shared calibrated form catalogues. Callers supply
//! physical settings, stable draw keys and the band of lengths to shape.
use crate::{science::records, vector};
use atlas_catalogue::Closed;
use atlas_chance::{
    chance::Chance,
    figures::Figured,
    forms::{
        body_form::{ContinentGround, CONTINENT_PLANS},
        chain::{raise, Measure, Site},
        chain_form::{ChainForm, ChainGround, ChainSetting, CHAIN_FORMS},
        coast_form::{CoastForm, CoastGround, Margin, Wonders, COAST_FORMS},
        island_form::{IslandSetting, ISLAND_FORMS},
    },
    profile::{shape, Course, Fence, Realization, Setting, Stretch},
};
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

#[pyfunction]
fn continental_forms() -> String {
    serde_json::json!({
        "plans": CONTINENT_PLANS.items,
        "chains": CHAIN_FORMS.items.iter().map(|f|f.entry.key).collect::<Vec<_>>(),
        "coasts": COAST_FORMS.items.iter().map(|f|f.entry.key).collect::<Vec<_>>(),
        "lowland": COAST_FORMS.items.iter().map(|f| f.lowland).collect::<Vec<_>>(),
        "islands": ISLAND_FORMS.items,
    })
    .to_string()
}

#[pyfunction]
fn continental_plans(py: Python<'_>, seed: u64, ground: PyBuffer<f64>) -> PyResult<Vec<usize>> {
    let data = vector(py, ground)?;
    let rows = records::<3>(&data)?;
    let draw = Chance::for_seed(seed, "continent.plan");
    Ok(py.detach(|| {
        rows.iter()
            .enumerate()
            .map(|(i, &[area_share, fragmentation, poleward_share])| {
                draw.item(
                    &CONTINENT_PLANS,
                    [i as f64, 0.],
                    &ContinentGround {
                        area_share,
                        fragmentation,
                        poleward_share,
                    },
                )
                .map_or(
                    atlas_chance::forms::body_form::ContinentPlan::PeninsularSea.ordinal(),
                    |f| f.entry.key.ordinal(),
                )
            })
            .collect()
    }))
}

#[pyfunction]
fn island_forms(py: Python<'_>, seed: u64, ground: PyBuffer<f64>) -> PyResult<Vec<usize>> {
    let data = vector(py, ground)?;
    let rows = records::<7>(&data)?;
    let draw = Chance::for_seed(seed, "island.form");
    Ok(py.detach(|| rows.iter().map(|&[key,ruggedness,offshore_share,volcanic_track,warmth,great,cape_curvature]| {
        draw.item(&ISLAND_FORMS,[key,0.],&IslandSetting{ruggedness,offshore_share,volcanic_track,warmth,great,cape_curvature})
        .map_or(atlas_chance::forms::island_form::IslandForm::OuterIslet.ordinal(),|f|f.entry.key.ordinal())
    }).collect()))
}

fn invalid() -> PyErr {
    PyValueError::new_err("Invalid form, course or physical band")
}
type Ground = (
    u64,
    Option<f64>,
    Option<f64>,
    Option<f64>,
    usize,
    Option<usize>,
    [f64; 3],
);
#[pyfunction]
fn coast_forms(py: Python<'_>, seed: u64, causes: Vec<Ground>) -> PyResult<Vec<Option<usize>>> {
    let margins = [
        Margin::Continental,
        Margin::Rifted,
        Margin::ShelfChain,
        Margin::OceanicIsland,
    ];
    let draw = Chance::for_seed(seed, "coast.reach");
    py.detach(|| {
        causes
            .into_iter()
            .map(
                |(key, cold_c, relief_m, concordance, margin, parent, [steam, breach, crystal])| {
                    let ground = CoastGround {
                        cold_c,
                        relief_m,
                        concordance,
                        margin: *margins.get(margin).ok_or_else(invalid)?,
                        parent: parent
                            .map(|i| CoastForm::ALL.get(i).copied().ok_or_else(invalid))
                            .transpose()?,
                        wonders: Wonders {
                            steam,
                            breach,
                            crystal,
                        },
                    };
                    Ok(draw
                        .about(&key.to_le_bytes())
                        .item(&COAST_FORMS, [0., 0.], &ground)
                        .map(|f| f.entry.key.ordinal()))
                },
            )
            .collect()
    })
}

type Buffer<'a> = Bound<'a, PyBytes>;
type Reach = (f64, f64, usize, u64, Option<f64>);
type CourseInput = (PyBuffer<f64>, bool, Vec<Reach>);
type Shores<'py> = (Vec<Buffer<'py>>, Vec<(usize, Buffer<'py>)>);
fn points(py: Python<'_>, buf: PyBuffer<f64>) -> PyResult<Vec<[f64; 2]>> {
    let data = vector(py, buf)?;
    let rows = records::<2>(&data)?;
    if rows.len() < 2 {
        return Err(invalid());
    }
    Ok(rows.to_vec())
}

#[pyfunction]
fn shape_shores<'py>(
    py: Python<'py>,
    seed: u64,
    strength: f64,
    bands: Vec<(usize, f64, f64)>,
    lines: Vec<CourseInput>,
    fixed: Vec<(PyBuffer<f64>, bool)>,
) -> PyResult<Shores<'py>> {
    if !strength.is_finite()
        || strength < 0.
        || bands
            .iter()
            .any(|(_, lo, hi)| !lo.is_finite() || !hi.is_finite() || *lo <= 0. || hi < lo)
    {
        return Err(invalid());
    }
    if bands
        .iter()
        .try_fold(0usize, |n, (count, _, _)| n.checked_add(*count))
        != Some(lines.len())
    {
        return Err(invalid());
    }
    let characters: Vec<_> = CoastForm::ALL
        .iter()
        .map(|key| key.item().character(strength))
        .collect();
    let draw = Chance::for_seed(seed, "coast.reach.character");
    let mut courses = Vec::new();
    for (buf, closed, runs) in lines {
        let mut stretches = Vec::new();
        for (from, to, form, key, grain) in runs {
            if !from.is_finite() || !to.is_finite() || to <= from {
                return Err(invalid());
            }
            stretches.push(Stretch {
                from,
                to,
                grain,
                character: characters.get(form).ok_or_else(invalid)?,
                realization: Realization::new(draw.about(&key.to_le_bytes())),
            });
        }
        courses.push(Course {
            points: points(py, buf)?,
            closed,
            stretches,
        });
    }
    let mut fences = Vec::new();
    for (buf, closed) in fixed {
        fences.push(Fence {
            points: points(py, buf)?,
            closed,
        });
    }
    let (lines, bodies) = py.detach(|| {
        let mut lines = Vec::new();
        let mut bodies = Vec::new();
        for (count, finest, coarsest) in bands {
            let offset = lines.len();
            let setting = Setting {
                finest,
                coarsest,
                blend: coarsest,
                field: Chance::for_seed(seed, "coast.regional.field"),
            };
            let result = shape(&courses[offset..offset + count], &fences, &setting);
            lines.extend(result.courses);
            bodies.extend(
                result
                    .bodies
                    .into_iter()
                    .map(|b| (b.course + offset, b.ring)),
            );
        }
        (lines, bodies)
    });
    let pack = |line: &[[f64; 2]]| PyBytes::new(py, bytemuck::cast_slice(line));
    Ok((
        lines.iter().map(|l| pack(l)).collect(),
        bodies.iter().map(|(i, ring)| (*i, pack(ring))).collect(),
    ))
}

type ChainInput = (
    u64,
    usize,
    Option<f64>,
    [f64; 3],
    Option<usize>,
    PyBuffer<f64>,
);
type ChainOutput<'py> = Option<(usize, Buffer<'py>, Buffer<'py>, Vec<Buffer<'py>>)>;
#[pyfunction]
fn raise_chains_batch<'py>(
    py: Python<'py>,
    seed: u64,
    strength: f64,
    specs: Vec<ChainInput>,
) -> PyResult<Vec<ChainOutput<'py>>> {
    let mut batch = Vec::new();
    for (key, kind, cold_c, [size, length, finest], forced, buf) in specs {
        if ![size, length, finest]
            .iter()
            .all(|x| x.is_finite() && *x > 0.)
            || !strength.is_finite()
            || strength < 0.
        {
            return Err(invalid());
        }
        let data = vector(py, buf)?;
        let (setting, site) = match kind {
            0 | 1 => (
                if kind == 0 {
                    ChainSetting::ContinentalShelf
                } else {
                    ChainSetting::RiftedShelf
                },
                Site::Offshore(
                    records::<4>(&data)?
                        .iter()
                        .map(|&[x, y, a, b]| ([x, y], [a, b]))
                        .collect(),
                ),
            ),
            2 if data.len() == 3 => (
                ChainSetting::OpenOcean,
                Site::Plume {
                    head: [data[0], data[1]],
                    heading: data[2],
                },
            ),
            _ => return Err(invalid()),
        };
        let draw = Chance::for_seed(seed, "offshore island systems").about(&key.to_le_bytes());
        let ground = ChainGround {
            setting,
            cold_c,
            size_m: size,
            finest_m: finest,
        };
        let facts = match forced {
            Some(i) => Some(ChainForm::ALL.get(i).ok_or_else(invalid)?.item()),
            None => draw.item(&CHAIN_FORMS, [0., 0.], &ground),
        };
        batch.push((
            facts,
            site,
            Measure {
                size,
                length,
                finest,
            },
            draw,
        ));
    }
    let results = py.detach(|| {
        batch
            .into_iter()
            .map(|(facts, site, measure, draw)| {
                let form = facts?;
                let result = raise(&site, &form.plan(strength), measure, draw)?;
                let outlines: Vec<_> = result
                    .islands
                    .iter()
                    .map(|b| atlas_chance::profile::outline(b, measure.finest / 2.))
                    .collect();
                let bodies: Vec<[f64; 5]> = result
                    .islands
                    .into_iter()
                    .map(|b| [b.centre[0], b.centre[1], b.long, b.wide, b.bearing])
                    .collect();
                Some((form.entry.key.ordinal(), result.course, bodies, outlines))
            })
            .collect::<Vec<_>>()
    });
    Ok(results
        .into_iter()
        .map(|r| {
            r.map(|(i, line, bodies, outlines)| {
                (
                    i,
                    PyBytes::new(py, bytemuck::cast_slice(&line)),
                    PyBytes::new(py, bytemuck::cast_slice(&bodies)),
                    outlines
                        .iter()
                        .map(|ring| PyBytes::new(py, bytemuck::cast_slice(ring)))
                        .collect(),
                )
            })
        })
        .collect())
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(continental_forms, m)?)?;
    m.add_function(wrap_pyfunction!(island_outlines, m)?)?;
    m.add_function(wrap_pyfunction!(continental_body, m)?)?;
    m.add_function(wrap_pyfunction!(continental_plans, m)?)?;
    m.add_function(wrap_pyfunction!(island_forms, m)?)?;
    m.add_function(wrap_pyfunction!(coast_forms, m)?)?;
    m.add_function(wrap_pyfunction!(shape_shores, m)?)?;
    m.add_function(wrap_pyfunction!(raise_chains_batch, m)?)?;
    Ok(())
}

#[derive(Clone, Copy)]
struct Surface {
    left: f64,
    period: Option<f64>,
}
impl atlas_chance::forms::body::Surface for Surface {
    fn dx(&self, x: f64) -> f64 {
        self.period.map_or(x, |w| x - (x / w).round() * w)
    }
    fn sample(&self, [x, y]: [f64; 2], f: impl Fn([f64; 2]) -> f64) -> f64 {
        let Some(w) = self.period else {
            return f([x, y]);
        };
        let t = (x - self.left).rem_euclid(w) / w;
        let p = self.left + t * w;
        let a = f([p, y]);
        a + (f([p - w, y]) - a) * t * t * (3. - 2. * t)
    }
}

/// Evaluate a single calibrated plan over a caller-owned lattice. Negative
/// clearance masks unavailable cells. All form walks read this array locally.
#[pyfunction]
fn continental_body<'py>(
    py: Python<'py>,
    spec: (u64, usize, [f64; 2], f64),
    grid: ([f64; 4], usize, bool),
    sites: PyBuffer<f64>,
    clearance: PyBuffer<f64>,
) -> PyResult<(Buffer<'py>, Buffer<'py>, Buffer<'py>)> {
    use atlas_chance::forms::{body, body_form::ContinentPlan};
    let (seed, plan, core, area) = spec;
    let facts = ContinentPlan::ALL.get(plan).ok_or_else(invalid)?.item();
    let ([x, y, dx, dy], cols, wrap) = grid;
    let room = vector(py, clearance)?;
    let coords = points(py, sites)?;
    if cols == 0
        || room.len() != coords.len()
        || !room.len().is_multiple_of(cols)
        || ![area, dx, dy].iter().all(|v| v.is_finite() && *v > 0.)
        || ![x, y, core[0], core[1]].iter().all(|v| v.is_finite())
    {
        return Err(invalid());
    }
    let surface = Surface {
        left: x,
        period: wrap.then_some(cols as f64 * dx),
    };
    let (scores, reach, limbs) = py.detach(|| {
        let body = body::plan_for(
            facts,
            core,
            area,
            Chance::for_seed(seed, "continent.body"),
            (dx * dy).sqrt(),
            |[a, b]| {
                let u = ((a - x) / dx).floor();
                let col = if wrap { u.rem_euclid(cols as f64) } else { u };
                let row = ((b - y) / dy).floor();
                if !(0. ..cols as f64).contains(&col)
                    || !(0. ..(room.len() / cols) as f64).contains(&row)
                {
                    return None;
                }
                let r = room[row as usize * cols + col as usize];
                (r >= 0.).then_some(r)
            },
        );
        let scores: Vec<_> = coords
            .iter()
            .map(|&p| body.score(surface, core, p))
            .collect();
        let reach: Vec<_> = coords
            .iter()
            .map(|&p| body.reach(surface, core, p))
            .collect();
        let limbs: Vec<_> = body
            .limbs
            .iter()
            .map(|l| [l.a[0], l.a[1], l.b[0], l.b[1], l.wa, l.wb])
            .collect();
        (scores, reach, limbs)
    });
    Ok((
        PyBytes::new(py, bytemuck::cast_slice(&scores)),
        PyBytes::new(py, bytemuck::cast_slice(&reach)),
        PyBytes::new(py, bytemuck::cast_slice(&limbs)),
    ))
}

type IslandSpec = (usize, u64, [f64; 2], [f64; 2], f64, [f64; 3]);

#[pyfunction]
fn island_outlines<'py>(
    py: Python<'py>,
    specs: Vec<IslandSpec>,
) -> PyResult<Vec<Vec<Buffer<'py>>>> {
    use atlas_chance::forms::{island::Outline, island_form::IslandForm};
    let rings = py.detach(|| {
        specs
            .into_iter()
            .map(
                |(form, key, centre, [rx, ry], bearing, [step, warmth, ruggedness])| {
                    if ![rx, ry, step].iter().all(|v| v.is_finite() && *v > 0.)
                        || ![centre[0], centre[1], bearing, warmth, ruggedness]
                            .iter()
                            .all(|v| v.is_finite())
                    {
                        return Err(invalid());
                    }
                    let form = IslandForm::ALL.get(form).ok_or_else(invalid)?;
                    let spec = Outline {
                        centre,
                        radii: (rx, ry),
                        bearing,
                        step,
                        warmth,
                        ruggedness,
                    };
                    Ok(form.outline(spec, Chance::for_seed(key, "island.articulate")))
                },
            )
            .collect::<PyResult<Vec<_>>>()
    })?;
    Ok(rings
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|r| PyBytes::new(py, bytemuck::cast_slice(r)))
                .collect()
        })
        .collect())
}
