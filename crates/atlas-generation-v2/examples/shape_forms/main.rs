//! Look at and fit the shape forms of the catalogues that write a character (ADR 0032):
//! the coast forms of `continents/coast_form.rs` and the rim forms of
//! `landforms/rim_form.rs`.
//!
//! `gallery OUT_DIR [form ...]` shapes each form on a region-like and a world-like
//! stretch of line across seeds, at half and one and a half strength, with its grain
//! across the line instead of along it, and blended into a neighbouring form, and writes
//! each panel as a shore for `scripts/coast-gallery.py shores`.
//!
//! `fit TEACHER_DIR [form ...]` measures the same shapes with the descriptors the
//! teachers in TEACHER_DIR were measured with (`coast_descriptors`), for each form with a
//! teacher there. Each of the form's inlet, cape, roughness and body curves is multiplied
//! by `exp(level + slope · log₂ length)`, with one level and slope up to 16 km, where the
//! regional teachers are compared, and another above it, where the whole-line teachers
//! are. The levels and slopes are found by coordinate descent on the squared log ratio of
//! generated to taught inlets and capes per km, dimension above one, and bodies per km.
//! The written curves keep their shape; the fit sets their size and tilt. The fitted
//! knots are printed for the catalogue with the final comparison.
//!
//! `reroll REACHES.json FINEST COARSEST` reads a map's published coast reaches (a JSON list
//! of `{"form", "course"}` with each course the line as given) and times shaping every
//! reach against re-shaping the longest alone, its course's ends held and the other
//! reaches fencing it, under another form, another seed and a blend into another form.
//!
//! `teach OUT_DIR [form ...]` writes the synthetic teachers of the forms no earthly line
//! was read for, for `coast_descriptors` to measure (see `teach.rs`).
//!
//! `chains fit TEACHER_DIR [form ...]` and `chains gallery OUT_DIR TEACHER_DIR [form ...]`
//! fit and draw the island chain forms of `continents/chain_form.rs` (see `chain.rs`).
//! Coasts and rims are measured at a region's and a world's extent. The brinks and gorge
//! walls of the cascade forms of `hydrology/cascade_form.rs` live below a river's width,
//! so they are measured on one line of a few kilometres, at rulers from 8 m to 1 km:
//! their teachers are measured with `coast_descriptors -- 8 1024` into
//! `falls-descriptors.jsonl`.
//!
//! cargo run --release -p atlas-generation-v2 --example shape_forms -- \
//!     fit .artifacts/coast-teachers [form ...]
mod chain;
mod teach;

use atlas_catalogue::Closed;
use atlas_chance::chance::Chance;
use atlas_chance::profile::{
    describe, dyadic_rulers, shape, Character, Course, Description, Fence, Realization, ScaleCurve,
    Setting, Shore, Stretch,
};
use atlas_generation_v2::continents::coast_form::CoastForm;
use atlas_generation_v2::figures::Figured;
use atlas_generation_v2::hydrology::cascade_form::CascadeForm;
use atlas_generation_v2::landforms::crater_form::CraterForm;
use atlas_generation_v2::landforms::edifice_form::EdificeForm;
use atlas_generation_v2::landforms::mountain_form::MountainForm;
use atlas_generation_v2::landforms::rim_form::RimForm;
use serde_json::Value;
use std::f64::consts::TAU;

/// The name each coast form's teacher was written under.
fn coast_name(form: CoastForm) -> &'static str {
    match form {
        CoastForm::Fjord => "fjord",
        CoastForm::SkerryStrandflat => "skerry",
        CoastForm::Ria => "ria",
        CoastForm::Dalmatian => "dalmatian",
        CoastForm::HeadlandAndBay => "headland",
        CoastForm::Cliffed => "cliffed",
        CoastForm::BarrierAndLagoon => "barrier",
        CoastForm::ReefFringed => "reef",
        CoastForm::SteamFractured => "steam",
        CoastForm::Breached => "breach",
        CoastForm::Crystalline => "crystal",
    }
}

/// The name each rim form's teacher was written under.
fn rim_name(form: RimForm) -> &'static str {
    match form {
        RimForm::CanyonCut => "canyon",
        RimForm::MesaAndButte => "mesa",
        RimForm::LobateFlowFront => "lobate",
        RimForm::SagRim => "sag",
    }
}

/// The name each edifice form's teacher was written under.
fn edifice_name(form: EdificeForm) -> &'static str {
    match form {
        EdificeForm::LobateShield => "shield",
        EdificeForm::GulliedCone => "gullied",
        EdificeForm::CollapseScalloped => "collapse",
        EdificeForm::FissureRow => "fissure",
        EdificeForm::ScoriaCone => "scoria",
    }
}

/// The name each mountain form's teacher was written under.
fn mountain_name(form: MountainForm) -> &'static str {
    match form {
        MountainForm::AlpineGlaciated => "alpine",
        MountainForm::CordilleranDissected => "cordillera",
        MountainForm::FaultBlockFront => "fault-block",
        MountainForm::FoldThrustBelt => "fold-belt",
        MountainForm::WornMassif => "massif",
        MountainForm::SpreadingRidge => "spreading-ridge",
        MountainForm::SubductionTrench => "trench",
    }
}

/// The name each crater form's teacher was written under.
fn crater_name(form: CraterForm) -> &'static str {
    match form {
        CraterForm::FreshEjecta => "fresh-crater",
        CraterForm::TerracedComplex => "complex-crater",
        CraterForm::ErodedAstrobleme => "astrobleme",
        CraterForm::PeakRingBasin => "peak-ring-basin",
    }
}

/// One form of a catalogue: its teacher's name, its key in the catalogue, its character at
/// half, one and one and a half strength, and a neighbouring form to blend into.
struct Form {
    name: &'static str,
    key: String,
    at: [Character; 3],
    neighbour: (&'static str, Character),
}

fn forms() -> Vec<Form> {
    let strengths = |f: &dyn Figured| [0.5, 1., 1.5].map(|s| f.character(s));
    let mut out = Vec::new();
    for form in CoastForm::ALL {
        let facts = form.item();
        let next = facts
            .children
            .iter()
            .find(|s| s.form != form)
            .map_or(form, |s| s.form);
        out.push(Form {
            name: coast_name(form),
            key: format!("CoastForm::{form:?}"),
            at: strengths(facts),
            neighbour: (coast_name(next), next.item().character(1.)),
        });
    }
    for (i, form) in RimForm::ALL.into_iter().enumerate() {
        let next = RimForm::ALL[(i + 1) % RimForm::ALL.len()];
        out.push(Form {
            name: rim_name(form),
            key: format!("RimForm::{form:?}"),
            at: strengths(form.item()),
            neighbour: (rim_name(next), next.item().character(1.)),
        });
    }
    for (i, form) in EdificeForm::ALL.into_iter().enumerate() {
        let next = EdificeForm::ALL[(i + 1) % EdificeForm::ALL.len()];
        out.push(Form {
            name: edifice_name(form),
            key: format!("EdificeForm::{form:?}"),
            at: strengths(form.item()),
            neighbour: (edifice_name(next), next.item().character(1.)),
        });
    }
    for (i, form) in MountainForm::ALL.into_iter().enumerate() {
        let next = MountainForm::ALL[(i + 1) % MountainForm::ALL.len()];
        out.push(Form {
            name: mountain_name(form),
            key: format!("MountainForm::{form:?}"),
            at: strengths(form.item()),
            neighbour: (mountain_name(next), next.item().character(1.)),
        });
    }
    for (i, form) in CraterForm::ALL.into_iter().enumerate() {
        let next = CraterForm::ALL[(i + 1) % CraterForm::ALL.len()];
        out.push(Form {
            name: crater_name(form),
            key: format!("CraterForm::{form:?}"),
            at: strengths(form.item()),
            neighbour: (crater_name(next), next.item().character(1.)),
        });
    }
    out
}

/// The name each cascade form's teachers were written under, before `-brink` or `-gorge`.
fn cascade_names(form: CascadeForm) -> [&'static str; 2] {
    match form {
        CascadeForm::Horseshoe => ["horseshoe-brink", "horseshoe-gorge"],
        CascadeForm::Curtain => ["curtain-brink", "curtain-gorge"],
        CascadeForm::SteppedCataract => ["cataract-brink", "cataract-gorge"],
        CascadeForm::LedgeRapids => ["rapids-brink", "rapids-gorge"],
    }
}

/// The two lines of each cascade form, each blending into the same line of the next form.
fn falls_forms() -> Vec<Form> {
    let strengths = |f: &dyn Figured| [0.5, 1., 1.5].map(|s| f.character(s));
    let mut out = Vec::new();
    for (i, form) in CascadeForm::ALL.into_iter().enumerate() {
        let next = CascadeForm::ALL[(i + 1) % CascadeForm::ALL.len()];
        let (facts, other) = (form.item(), next.item());
        let (names, others) = (cascade_names(form), cascade_names(next));
        for (line, (mine, theirs)) in [(&facts.brink, &other.brink), (&facts.gorge, &other.gorge)]
            .into_iter()
            .enumerate()
        {
            out.push(Form {
                name: names[line],
                key: format!("CascadeForm::{form:?} {}", ["brink", "gorge"][line]),
                at: strengths(mine),
                neighbour: (others[line], theirs.character(1.)),
            });
        }
    }
    out
}

/// The scales a family of forms is shaped and measured at.
type Family = fn() -> Scales;

/// Every form with the scales it is shaped and measured at.
fn catalogue_forms() -> Vec<(Form, Family)> {
    let shores = forms().into_iter().map(|f| (f, shore_scales as Family));
    let falls = falls_forms()
        .into_iter()
        .map(|f| (f, falls_scales as Family));
    shores.chain(falls).collect()
}

/// One extent a form is shaped and measured at.
struct Extent {
    name: &'static str,
    anchor: Vec<[f64; 2]>,
    finest: f64,
    coarsest: f64,
    rulers: Vec<f64>,
    /// Bodies per km below which a difference in bodies is not counted.
    bodies_floor: f64,
}

/// The extents a family of forms is measured at, and how its fit is written.
struct Scales {
    extents: Vec<Extent>,
    /// The length dividing the first pair of fitted levels and slopes from the second;
    /// infinite where one pair covers every length.
    split: f64,
    /// The lengths each pair's slope turns about.
    about: [f64; 2],
    /// The lengths fitted curves are written at.
    knots: Vec<f64>,
    /// The lengths fitted curves are printed at.
    shown: Vec<f64>,
}

fn curve(length: f64, bend: f64) -> Vec<[f64; 2]> {
    (0..=120)
        .map(|i| {
            let x = length * f64::from(i) / 120.;
            [x, bend * (x / length * TAU * 0.7).sin()]
        })
        .collect()
}

fn shore_scales() -> Scales {
    Scales {
        extents: vec![
            Extent {
                name: "region",
                anchor: curve(60_000., 3_000.),
                finest: 100.,
                coarsest: 32_000.,
                rulers: dyadic_rulers(125., 16_000.),
                bodies_floor: 0.02,
            },
            Extent {
                name: "world",
                anchor: curve(800_000., 60_000.),
                finest: 1_000.,
                coarsest: 512_000.,
                // Regional teachers set every length up to 16 km.
                rulers: dyadic_rulers(32_000., 256_000.),
                bodies_floor: 0.002,
            },
        ],
        split: 16_000.,
        about: [1_000., 64_000.],
        knots: dyadic_rulers(62.5, 512_000.),
        shown: vec![
            125., 500., 2_000., 8_000., 16_000., 32_000., 128_000., 256_000.,
        ],
    }
}

/// A cascade's brink spans a river and its gorge walls are shaped below twice the
/// gorge's width, so both live between a few metres and a kilometre or two: one line of
/// four kilometres holds every length they are shaped at.
fn falls_scales() -> Scales {
    Scales {
        extents: vec![Extent {
            name: "falls",
            anchor: curve(4_096., 100.),
            finest: 4.,
            coarsest: 2_048.,
            rulers: dyadic_rulers(8., 1_024.),
            bodies_floor: 0.25,
        }],
        split: f64::INFINITY,
        about: [64., 64.],
        knots: dyadic_rulers(2., 16_384.),
        shown: vec![8., 32., 128., 512., 1_024., 2_048.],
    }
}

/// Level and slope multipliers of the inlet, cape, roughness and island curves, one pair
/// for the lengths up to the scales' split and one for the longer lengths.
#[derive(Clone, Copy, Default)]
struct Tilt([f64; 16]);
impl Tilt {
    fn factor(&self, figure: usize, length: f64, scales: &Scales) -> f64 {
        let (pair, about) = if length <= scales.split {
            (4 * figure, scales.about[0])
        } else {
            (4 * figure + 2, scales.about[1])
        };
        (self.0[pair] + self.0[pair + 1] * (length / about).log2()).exp()
    }
    fn curve(&self, base: &ScaleCurve, figure: usize, scales: &Scales) -> ScaleCurve {
        ScaleCurve::new(
            &scales
                .knots
                .iter()
                .map(|&l| (l, base.at(l) * self.factor(figure, l, scales)))
                .collect::<Vec<_>>(),
        )
    }
    fn onto(&self, c: &Character, scales: &Scales) -> Character {
        let mut out = c.clone();
        out.inlets.rate = self.curve(&c.inlets.rate, 0, scales);
        out.capes.rate = self.curve(&c.capes.rate, 1, scales);
        out.roughness.amplitude = self.curve(&c.roughness.amplitude, 2, scales);
        out.detached.rate = self.curve(&c.detached.rate, 3, scales);
        out
    }
}

/// One stretch of a course: its character, from where along the anchor, across which
/// bearing its grain runs.
struct Part<'a> {
    character: &'a Character,
    from: f64,
    grain: f64,
}

/// The extent's anchor shaped by its parts, as one shore.
fn shaped(parts: &[Part], e: &Extent, seed: i32) -> Shore {
    let stretches = parts
        .iter()
        .enumerate()
        .map(|(i, p)| Stretch {
            from: if i == 0 { f64::MIN } else { p.from },
            to: parts.get(i + 1).map_or(f64::MAX, |n| n.from),
            character: p.character,
            realization: Realization::new(
                Chance::named(seed, "coast-forms").about(&[u8::try_from(i).unwrap_or(0)]),
            ),
            grain: Some(p.grain),
        })
        .collect();
    let course = Course {
        points: e.anchor.clone(),
        closed: false,
        stretches,
    };
    let setting = Setting {
        finest: e.finest,
        coarsest: e.coarsest,
        blend: e.coarsest / 4.,
        field: Chance::named(seed, "coast-forms.field"),
    };
    let shaped = shape(&[course], &[], &setting);
    Shore {
        courses: shaped.courses,
        rings: shaped.bodies.into_iter().map(|b| b.ring).collect(),
    }
}

/// A form's shapes on an extent's anchor, measured, one per seed.
fn measure(character: &Character, e: &Extent, seeds: i32) -> Vec<Description> {
    let whole = [Part {
        character,
        from: 0.,
        grain: 0.,
    }];
    (1..=seeds)
        .map(|seed| describe(&shaped(&whole, e, seed), &e.rulers))
        .collect()
}

/// What is compared per band: inlets and capes per km, and dimension above one.
fn per_band(d: &[Description]) -> Vec<[f64; 3]> {
    let n = d.len() as f64;
    (0..d[0].bands.len())
        .map(|i| {
            let mut s = [0.; 3];
            for x in d {
                let b = &x.bands[i];
                s[0] += b.inlets.per_km / n;
                s[1] += b.capes.per_km / n;
                s[2] += (b.dimension - 1.).max(0.) / n;
            }
            s
        })
        .collect()
}

/// The teacher's figures at each of `rulers`.
fn teacher_bands(v: &Value, rulers: &[f64]) -> Vec<[f64; 3]> {
    rulers
        .iter()
        .map(|&r| {
            let b = v["bands"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|b| b["ruler"].as_f64().is_some_and(|m| (m - r).abs() < 1.))
                .unwrap_or_else(|| panic!("a teacher band at {r} m"));
            [
                b["inlets"]["perKm"].as_f64().unwrap_or(0.),
                b["capes"]["perKm"].as_f64().unwrap_or(0.),
                (b["dimension"].as_f64().unwrap_or(1.) - 1.).max(0.),
            ]
        })
        .collect()
}

/// The teachers measured at `extent` in `dir`; none where it holds no measures there.
fn read_teachers(dir: &str, extent: &str) -> Vec<Value> {
    std::fs::read_to_string(format!("{dir}/{extent}-descriptors.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|l| serde_json::from_str(l).expect("a descriptor line"))
        .collect()
}

/// Squared log ratios of generated to taught figures, and the comparison rows.
fn misfit(
    character: &Character,
    extents: &[Extent],
    taught: &[&Value],
    seeds: i32,
) -> (f64, Vec<String>) {
    let mut sum = 0.;
    let mut rows = Vec::new();
    let log = |t: f64, g: f64, floor: f64| ((t + floor) / (g + floor)).ln();
    for (e, t) in extents.iter().zip(taught) {
        let measured = measure(character, e, seeds);
        let (got, want) = (per_band(&measured), teacher_bands(t, &e.rulers));
        for (i, &r) in e.rulers.iter().enumerate() {
            let floor = 0.02 * 1_000. / r;
            let terms = [
                log(want[i][0], got[i][0], floor),
                log(want[i][1], got[i][1], floor),
                log(want[i][2], got[i][2], 0.02),
            ];
            sum += terms.iter().map(|x| x * x).sum::<f64>();
            rows.push(format!(
                "{:>6} {:>7.0} m  inlets/km {:>6.3} / {:<6.3} capes/km {:>6.3} / {:<6.3} dim-1 {:>5.2} / {:<5.2}",
                e.name, r, got[i][0], want[i][0], got[i][1], want[i][1], got[i][2], want[i][2]
            ));
        }
        let bodies = measured.iter().map(|d| d.bodies.per_km).sum::<f64>() / measured.len() as f64;
        let taught_bodies = t["bodies"]["perKm"].as_f64().unwrap_or(0.);
        sum += 3. * log(taught_bodies, bodies, e.bodies_floor).powi(2);
        rows.push(format!(
            "{:>6} islands/km {bodies:.4} / {taught_bodies:.4}",
            e.name
        ));
    }
    (sum, rows)
}

fn print(key: &str, fitted: &Character, rows: &[String], shown: &[f64]) {
    let knots = |c: &ScaleCurve| {
        shown
            .iter()
            .map(|&a| format!("k({a:.0}., {:.4})", c.at(a)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    println!("{key}");
    println!("  inlets.rate: &[{}],", knots(&fitted.inlets.rate));
    println!("  capes.rate: &[{}],", knots(&fitted.capes.rate));
    println!(
        "  roughness.amplitude: &[{}],",
        knots(&fitted.roughness.amplitude)
    );
    println!("  islands.rate: &[{}],", knots(&fitted.detached.rate));
    for r in rows {
        println!("    {r}");
    }
}

fn fit(dir: &str, only: &[&str]) {
    for (form, scales) in catalogue_forms() {
        let name = form.name;
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        let scales = scales();
        let extents = &scales.extents;
        let teachers: Vec<Vec<Value>> =
            extents.iter().map(|e| read_teachers(dir, e.name)).collect();
        let base = &form.at[1];
        let found: Option<Vec<&Value>> = teachers
            .iter()
            .map(|all| all.iter().find(|v| v["profile"] == name))
            .collect();
        let Some(taught) = found else { continue };
        let mut tilt = Tilt::default();
        let mut best = misfit(&tilt.onto(base, &scales), extents, &taught, 2).0;
        eprintln!("{name} start: misfit {best:.2}");
        let mut steps = [0.8, 0.25];
        for sweep in 0..6 {
            let mut moved = false;
            for p in 0..16 {
                // With one pair for every length the second is never read.
                if !scales.split.is_finite() && p % 4 >= 2 {
                    continue;
                }
                for sign in [1., -1.] {
                    let mut trial = tilt;
                    trial.0[p] += sign * steps[p % 2];
                    let (m, _) = misfit(&trial.onto(base, &scales), extents, &taught, 2);
                    if m < best {
                        (best, tilt, moved) = (m, trial, true);
                        break;
                    }
                }
            }
            eprintln!(
                "{name} sweep {sweep}: misfit {best:.2} tilt {:?}",
                tilt.0.map(|x| (x * 100.).round() / 100.)
            );
            if !moved {
                steps = steps.map(|s| s / 2.);
            }
        }
        let fitted = tilt.onto(base, &scales);
        let (_, rows) = misfit(&fitted, extents, &taught, 3);
        print(&form.key, &fitted, &rows, &scales.shown);
    }
}

fn gallery(out: &str, only: &[&str]) {
    std::fs::create_dir_all(out).expect("an output directory");
    for (form, scales) in catalogue_forms() {
        let name = form.name;
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        let extents = scales().extents;
        let [weak, written, strong] = &form.at;
        let (neighbour, other) = &form.neighbour;
        let mut panels = Vec::new();
        for e in &extents {
            let half = e.anchor.last().map_or(0., |p| p[0]) / 2.;
            let one = |c| {
                vec![Part {
                    character: c,
                    from: 0.,
                    grain: 0.,
                }]
            };
            for seed in 1..=3 {
                panels.push((format!("s{seed}"), e, seed, one(written)));
            }
            panels.push(("strength 0.5".into(), e, 1, one(weak)));
            panels.push(("strength 1.5".into(), e, 1, one(strong)));
            panels.push((
                "grain across".into(),
                e,
                1,
                vec![Part {
                    character: written,
                    from: 0.,
                    grain: std::f64::consts::FRAC_PI_2,
                }],
            ));
            panels.push((
                format!("into {neighbour}"),
                e,
                1,
                vec![
                    Part {
                        character: written,
                        from: 0.,
                        grain: 0.,
                    },
                    Part {
                        character: other,
                        from: half,
                        grain: 0.,
                    },
                ],
            ));
        }
        for (i, (label, e, seed, parts)) in panels.iter().enumerate() {
            let started = std::time::Instant::now();
            let shore = shaped(parts, e, *seed);
            let json = serde_json::json!({
                "profile": format!("{name} {} {label}", e.name),
                "about": format!("{:.1}s", started.elapsed().as_secs_f64()),
                "courses": shore.courses,
                "rings": shore.rings.into_iter().map(|mut r| { r.push(r[0]); r }).collect::<Vec<_>>(),
            });
            let path = format!("{out}/{name}-{i:02}.json");
            std::fs::write(&path, json.to_string()).expect("a written panel");
        }
        eprintln!("{name}: {} panels", panels.len());
    }
}

/// The coast form a published reach names.
fn coast_form(name: &str) -> CoastForm {
    serde_json::from_value(Value::String(name.into())).expect("a coast form")
}

fn reroll(path: &str, finest: f64, coarsest: f64) {
    let reaches: Vec<(CoastForm, Vec<[f64; 2]>)> =
        serde_json::from_str::<Vec<Value>>(&std::fs::read_to_string(path).expect("reaches"))
            .expect("a list of reaches")
            .iter()
            .filter_map(|r| {
                let course: Vec<[f64; 2]> = serde_json::from_value(r["course"].clone()).ok()?;
                let form = coast_form(r["form"].as_str()?);
                (course.len() >= 2).then_some((form, course))
            })
            .collect();
    let characters: Vec<Character> = CoastForm::ALL
        .iter()
        .map(|f| f.item().character(1.))
        .collect();
    let setting = |seed: i32| Setting {
        finest,
        coarsest,
        blend: coarsest,
        field: Chance::named(seed, "reroll.field"),
    };
    let stretch = |character, length: f64, seed: i32| Stretch {
        from: 0.,
        to: length,
        character,
        realization: Realization::new(Chance::named(seed, "reroll")),
        grain: None,
    };
    let length = |c: &[[f64; 2]]| {
        c.windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum::<f64>()
    };
    let course = |c: &[[f64; 2]], stretches| Course {
        points: c.to_vec(),
        closed: false,
        stretches,
    };
    let started = std::time::Instant::now();
    let all: Vec<Course> = reaches
        .iter()
        .map(|(f, c)| course(c, vec![stretch(&characters[*f as usize], length(c), 1)]))
        .collect();
    let whole = shape(&all, &[], &setting(1));
    let every = started.elapsed().as_secs_f64();
    let points: usize = whole.courses.iter().map(Vec::len).sum();
    println!(
        "every reach: {} reaches, {:.0} km, {points} points shaped in {every:.2}s",
        reaches.len(),
        reaches.iter().map(|(_, c)| length(c)).sum::<f64>() / 1_000.
    );
    let Some((i, (form, chosen))) = reaches
        .iter()
        .enumerate()
        .max_by(|a, b| length(&a.1 .1).total_cmp(&length(&b.1 .1)))
    else {
        return;
    };
    // A reroll is local: only the lines that come within the coarsest length of the
    // reach's bounds can be met by its shaping, so only they fence it.
    let bounds = |c: &[[f64; 2]]| {
        c.iter().fold(
            [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            |[a, b, x, y], p| [a.min(p[0]), b.min(p[1]), x.max(p[0]), y.max(p[1])],
        )
    };
    let near = bounds(chosen);
    let fences: Vec<Fence> = reaches
        .iter()
        .enumerate()
        .filter(|&(j, (_, c))| {
            let b = bounds(c);
            j != i
                && b[0] <= near[2] + coarsest
                && b[2] >= near[0] - coarsest
                && b[1] <= near[3] + coarsest
                && b[3] >= near[1] - coarsest
        })
        .map(|(_, (_, c))| Fence {
            points: c.clone(),
            closed: false,
        })
        .collect();
    println!(
        "fenced by {} of the {} other reaches near it",
        fences.len(),
        reaches.len() - 1
    );
    let l = length(chosen);
    let other = CoastForm::ALL[(*form as usize + 1) % CoastForm::ALL.len()];
    let cases: [(String, Vec<Stretch>, i32); 3] = [
        (
            format!("another form ({other:?})"),
            vec![stretch(&characters[other as usize], l, 1)],
            1,
        ),
        (
            "another seed".into(),
            vec![stretch(&characters[*form as usize], l, 2)],
            2,
        ),
        (
            format!("a blend into {other:?}"),
            vec![
                Stretch {
                    to: l / 2.,
                    ..stretch(&characters[*form as usize], l, 1)
                },
                Stretch {
                    from: l / 2.,
                    ..stretch(&characters[other as usize], l, 1)
                },
            ],
            1,
        ),
    ];
    for (label, stretches, seed) in cases {
        let started = std::time::Instant::now();
        let one = shape(&[course(chosen, stretches)], &fences, &setting(seed));
        let took = started.elapsed().as_secs_f64();
        println!(
            "one {form:?} reach of {:.0} km under {label}: {} points in {took:.3}s ({:.1}% of every reach)",
            l / 1_000.,
            one.courses[0].len(),
            100. * took / every
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let only: Vec<&str> = args[3..].iter().map(String::as_str).collect();
    match args[1].as_str() {
        "fit" => fit(&args[2], &only),
        "gallery" => gallery(&args[2], &only),
        "teach" => teach::teach(&args[2], &only),
        "chains" => chain::run(&args[2..]),
        "reroll" => reroll(
            &args[2],
            args[3].parse().expect("the finest length"),
            args[4].parse().expect("the coarsest length"),
        ),
        other => panic!("unknown command {other}: fit, gallery, teach or reroll"),
    }
}
