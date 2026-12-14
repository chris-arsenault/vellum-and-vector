//! Fit and look at the chain forms of `continents/chain_form.rs`.
//!
//! `chains fit TEACHER_DIR [form ...]` measures each teacher of a form in TEACHER_DIR
//! (`FORM-NAME.json`, as `scripts/chain-teachers.py` writes them) with `describe_chain`,
//! lays the form at each teacher's length and first island, and measures that the same
//! way. Levels of the form's figures, island rate, regularity, size spread, elongation,
//! taper, bow, cluster spread, members, parallel, offset and wander, are found by
//! coordinate descent on the summed squared misfit of count, spacing, regularity, width,
//! bow, taper, size spread, elongation, parallel and ring. The written curves keep their
//! shape; the fit sets their level. The fitted figures are printed with the comparison.
//!
//! `chains gallery OUT_DIR [form ...]` lays each form across seeds at its first teacher's
//! size and at a tenth of it, at half and one and a half strength, beside its teachers,
//! and writes each panel as a shore for `scripts/coast-gallery.py shores`.
use atlas_catalogue::{Closed, Span};
use atlas_chance::chance::Chance;
use atlas_chance::profile::{describe_chain, outline, ChainDescription, ScaleCurve};
use atlas_generation_v2::continents::chain::{raise, Measure, Plan, Raised, Site};
use atlas_generation_v2::continents::chain_form::ChainForm;
use serde_json::{json, Value};

/// The name each chain form's teachers were written under.
fn name(form: ChainForm) -> &'static str {
    match form {
        ChainForm::VolcanicArc => "arc",
        ChainForm::HotspotTrack => "hotspot",
        ChainForm::BarrierChain => "barrier",
        ChainForm::AtollRing => "atoll",
        ChainForm::DrownedArchipelago => "drowned",
    }
}

struct Teacher {
    name: String,
    about: String,
    rings: Vec<Vec<[f64; 2]>>,
    measured: ChainDescription,
    /// The shortest island the teacher's outlines show.
    least: f64,
}

fn teachers(dir: &str, form: &str) -> Vec<Teacher> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .expect("a teacher directory")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&format!("{form}-")) && n.ends_with(".json"))
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|p| {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&p).expect("a teacher"))
                .expect("teacher JSON");
            let rings: Vec<Vec<[f64; 2]>> =
                serde_json::from_value(v["rings"].clone()).expect("teacher rings");
            let measured = describe_chain(&rings);
            // The width of a round island of the smallest ring's area.
            let least = rings
                .iter()
                .map(|r| {
                    let twice: f64 = r
                        .windows(2)
                        .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                        .sum();
                    2. * (twice.abs() / 2. / std::f64::consts::PI).sqrt()
                })
                .filter(|l| *l > 0.)
                .fold(f64::INFINITY, f64::min);
            Teacher {
                name: v["name"].as_str().unwrap_or("").into(),
                about: v["about"].as_str().unwrap_or("").into(),
                rings,
                measured,
                least,
            }
        })
        .collect()
}

/// The lengths fitted curves are written at.
fn knots() -> Vec<f64> {
    atlas_chance::profile::dyadic_rulers(62.5, 512_000.)
}

/// `curve` with `f` applied to its value at every knot length.
fn mapped(curve: &ScaleCurve, f: impl Fn(f64) -> f64) -> ScaleCurve {
    ScaleCurve::new(
        &knots()
            .iter()
            .map(|&l| (l, f(curve.at(l))))
            .collect::<Vec<_>>(),
    )
}

const LEVELS: usize = 11;
const STEPS: [f64; LEVELS] = [0.4, 0.15, 0.3, 0.3, 1., 0.04, 0.4, 0.4, 0.15, 0.2, 0.4];
const NAMES: [&str; LEVELS] = [
    "rate",
    "regularity",
    "sizes",
    "elongation",
    "taper",
    "bow",
    "spread",
    "members",
    "parallel",
    "offset",
    "wander",
];

/// The levels a form's teachers cannot speak to, kept as written: a taper where the form
/// has none, for no other cause ages its islands along the chain; the bow and wander
/// of a course that follows its mainland's shore, which are the shore's, not the form's;
/// and a ring's bow.
fn frozen(plan: &Plan) -> [bool; LEVELS] {
    let mut out = [false; LEVELS];
    out[4] = plan.chain.taper == 0.;
    out[5] = plan.follow >= 0.5 || plan.closed;
    out[10] = plan.follow >= 0.5;
    out
}

/// Levels of a plan's figures: multiplicative for rates, sizes and spreads, added for
/// shares, the taper and the bow.
#[derive(Clone, Copy, Default)]
struct Tilt([f64; LEVELS]);
impl Tilt {
    fn onto(&self, p: &Plan) -> Plan {
        let t = self.0;
        let mut out = p.clone();
        let b = &mut out.chain.bodies;
        b.rate = mapped(&b.rate, |v| v * t[0].exp());
        out.chain.regularity = mapped(&out.chain.regularity, |v| (v + t[1]).clamp(0., 1.));
        out.chain.sizes = mapped(&out.chain.sizes, |v| v * t[2].exp());
        b.elongation = mapped(&b.elongation, |v| 1. + (v - 1.).max(0.) * t[3].exp());
        out.chain.taper = (p.chain.taper + t[4]).min(0.);
        out.bow = Span::new((p.bow.low + t[5]).max(0.), (p.bow.high + t[5]).max(0.));
        b.spread = mapped(&b.spread, |v| v * t[6].exp());
        b.members = mapped(&b.members, |v| 1. + (v - 1.).max(0.) * t[7].exp());
        b.parallel = mapped(&b.parallel, |v| (v + t[8]).clamp(0., 1.));
        b.offset = mapped(&b.offset, |v| (v + t[9]).max(0.));
        out.character.roughness.amplitude =
            mapped(&out.character.roughness.amplitude, |v| v * t[10].exp());
        out
    }
}

/// A form laid at a teacher's length with its first island, as the world lays it: a
/// shelf form off a straight shore, a plume form from its head.
fn laid(form: ChainForm, plan: &Plan, length: f64, head: f64, least: f64, seed: i32) -> Raised {
    let item = form.item();
    let size = head / plan.head;
    let shore_form = item.favour.setting.open_ocean == 0.;
    let site = if shore_form {
        Site::Offshore(
            (0..=256)
                .map(|i| ([length * f64::from(i) / 256., 0.], [0., -1.]))
                .collect(),
        )
    } else {
        Site::Plume {
            head: [0., 0.],
            heading: 0.,
        }
    };
    let measure = Measure {
        // A ring is as wide as the teacher.
        size: if plan.closed {
            length / plan.reach
        } else {
            size
        },
        length: length / plan.reach,
        finest: least / 2.,
    };
    let mut plan = plan.clone();
    if plan.closed {
        plan.head = head / measure.size;
    }
    raise(
        &site,
        &plan,
        measure,
        Chance::named(seed, "chain-forms").about(name(form).as_bytes()),
    )
    .unwrap_or(Raised {
        course: Vec::new(),
        closed: false,
        islands: Vec::new(),
    })
}

fn rings(r: &Raised, step: f64) -> Vec<Vec<[f64; 2]>> {
    r.islands.iter().map(|b| outline(b, step)).collect()
}

/// Mean of the generated descriptions, each figure over the descriptions that have it.
fn mean(d: &[ChainDescription]) -> ChainDescription {
    let avg = |f: &dyn Fn(&ChainDescription) -> f64| {
        let v: Vec<f64> = d.iter().map(f).filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            f64::NAN
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    ChainDescription {
        count: avg(&|x| x.count as f64).round() as usize,
        length_m: avg(&|x| x.length_m),
        head_m: avg(&|x| x.head_m),
        bow: avg(&|x| x.bow),
        width: avg(&|x| x.width),
        ring: avg(&|x| x.ring),
        taper: avg(&|x| x.taper),
        sizes: avg(&|x| x.sizes),
        spacing: avg(&|x| x.spacing),
        regularity: avg(&|x| x.regularity),
        elongation: avg(&|x| x.elongation),
        parallel: avg(&|x| x.parallel),
    }
}

/// The squared misfit of generated to taught arrangement, and its terms.
fn terms(
    t: &ChainDescription,
    g: &ChainDescription,
    own_line: bool,
) -> [(&'static str, f64, f64, f64); 10] {
    let ln = |a: f64, b: f64, floor: f64| ((a + floor) / (b + floor)).ln();
    let diff = |a: f64, b: f64, scale: f64| {
        if a.is_finite() && b.is_finite() {
            (a - b) / scale
        } else if a.is_finite() || b.is_finite() {
            1.
        } else {
            0.
        }
    };
    [
        (
            "count",
            t.count as f64,
            g.count as f64,
            ln(t.count as f64, g.count as f64, 1.),
        ),
        (
            "spacing",
            t.spacing,
            g.spacing,
            ln(t.spacing, g.spacing, 0.05),
        ),
        (
            "regularity",
            t.regularity,
            g.regularity,
            diff(t.regularity, g.regularity, 0.2),
        ),
        // The width and bow of a chain along a shore are the shore's.
        (
            "width",
            t.width,
            g.width,
            if own_line {
                ln(t.width, g.width, 0.005)
            } else {
                0.
            },
        ),
        (
            "bow",
            t.bow,
            g.bow,
            if own_line {
                diff(t.bow, g.bow, 0.05)
            } else {
                0.
            },
        ),
        ("taper", t.taper, g.taper, diff(t.taper, g.taper, 1.)),
        ("sizes", t.sizes, g.sizes, diff(t.sizes, g.sizes, 0.4)),
        (
            "elongation",
            t.elongation,
            g.elongation,
            ln(t.elongation, g.elongation, 0.),
        ),
        (
            "parallel",
            t.parallel,
            g.parallel,
            diff(t.parallel, g.parallel, 0.25),
        ),
        ("ring", t.ring, g.ring, diff(t.ring, g.ring, 0.15)),
    ]
}

fn misfit(form: ChainForm, plan: &Plan, taught: &[Teacher], seeds: i32) -> (f64, Vec<String>) {
    let mut sum = 0.;
    let mut rows = Vec::new();
    for t in taught {
        let m = &t.measured;
        let generated: Vec<ChainDescription> = (1..=seeds)
            .map(|seed| {
                let r = laid(form, plan, m.length_m, m.head_m, t.least, seed);
                describe_chain(&rings(&r, t.least / 4.))
            })
            .collect();
        let g = mean(&generated);
        let mut row = format!("    {:>16}", t.name);
        let own_line = plan.follow < 0.5;
        for (label, want, got, term) in terms(m, &g, own_line) {
            sum += term * term;
            row.push_str(&format!(" {label} {got:.2}/{want:.2}"));
        }
        rows.push(row);
    }
    (sum, rows)
}

fn print(form: ChainForm, base: &Plan, tilt: &Tilt, rows: &[String]) {
    let fitted = tilt.onto(base);
    let at = |c: &ScaleCurve| {
        [1_000., 10_000., 100_000.]
            .iter()
            .map(|&l| format!("{:.0} m {:.3}", l, c.at(l)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let b = &fitted.chain.bodies;
    println!("ChainForm::{form:?}");
    for (n, v) in NAMES.iter().zip(tilt.0) {
        print!(" {n} {v:+.2}");
    }
    println!();
    println!("  rate: {}", at(&b.rate));
    println!("  members: {}", at(&b.members));
    println!("  offset: {}", at(&b.offset));
    println!("  spread: {}", at(&b.spread));
    println!("  elongation: {}", at(&b.elongation));
    println!("  parallel: {}", at(&b.parallel));
    println!("  regularity: {}", at(&fitted.chain.regularity));
    println!("  sizes: {}", at(&fitted.chain.sizes));
    println!("  taper: {:.2}", fitted.chain.taper);
    println!("  bow: {:.3}..{:.3}", fitted.bow.low, fitted.bow.high);
    println!("  wander: {}", at(&fitted.character.roughness.amplitude));
    for r in rows {
        println!("{r}");
    }
}

fn fit(dir: &str, only: &[&str]) {
    for form in ChainForm::ALL {
        let n = name(form);
        if !only.is_empty() && !only.contains(&n) {
            continue;
        }
        let taught = teachers(dir, n);
        if taught.is_empty() {
            continue;
        }
        let base = form.item().plan(1.);
        let mut tilt = Tilt::default();
        let start = misfit(form, &tilt.onto(&base), &taught, 2).0;
        let mut best = start;
        let mut steps = STEPS;
        let frozen = frozen(&base);
        for sweep in 0..12 {
            let mut moved = false;
            for p in (0..LEVELS).filter(|&p| !frozen[p]) {
                for sign in [1., -1.] {
                    let mut trial = tilt;
                    trial.0[p] += sign * steps[p];
                    let (m, _) = misfit(form, &trial.onto(&base), &taught, 2);
                    if m < best {
                        (best, tilt, moved) = (m, trial, true);
                        break;
                    }
                }
            }
            eprintln!("{n} sweep {sweep}: misfit {best:.2} (start {start:.2})");
            if !moved {
                steps = steps.map(|s| s / 2.);
            }
        }
        let (before, rows_before) = misfit(form, &base, &taught, 3);
        let (after, rows) = misfit(form, &tilt.onto(&base), &taught, 3);
        println!("{n}: misfit {before:.2} as written, {after:.2} fitted");
        println!("  as written:");
        for r in &rows_before {
            println!("{r}");
        }
        print(form, &base, &tilt, &rows);
    }
}

fn gallery(out: &str, dir: &str, only: &[&str]) {
    std::fs::create_dir_all(out).expect("an output directory");
    for form in ChainForm::ALL {
        let n = name(form);
        if !only.is_empty() && !only.contains(&n) {
            continue;
        }
        let taught = teachers(dir, n);
        let Some(first) = taught.first() else {
            continue;
        };
        let (length, head, least) = (first.measured.length_m, first.measured.head_m, first.least);
        let item = form.item();
        let mut panels: Vec<(String, Raised)> = Vec::new();
        for (label, scale) in [("as taught", 1.), ("a tenth", 0.1)] {
            for seed in 1..=3 {
                let plan = item.plan(1.);
                panels.push((
                    format!("{label} s{seed}"),
                    laid(
                        form,
                        &plan,
                        length * scale,
                        head * scale,
                        least * scale,
                        seed,
                    ),
                ));
            }
        }
        for strength in [0.5, 1.5] {
            panels.push((
                format!("strength {strength}"),
                laid(form, &item.plan(strength), length, head, least, 1),
            ));
        }
        let mut i = 0;
        for t in &taught {
            let json = json!({
                "profile": format!("{n} teacher {}", t.name),
                "about": t.about,
                "courses": [],
                "rings": t.rings,
            });
            std::fs::write(format!("{out}/{n}-{i:02}.json"), json.to_string())
                .expect("a written panel");
            i += 1;
        }
        for (label, r) in &panels {
            let step = r
                .islands
                .iter()
                .map(|b| b.wide)
                .fold(f64::INFINITY, f64::min)
                / 4.;
            let json = json!({
                "profile": format!("{n} {label}"),
                "about": format!("{} islands", r.islands.len()),
                "courses": [r.course],
                "rings": rings(r, step.max(1.)).into_iter().map(|mut x| { x.push(x[0]); x }).collect::<Vec<_>>(),
            });
            std::fs::write(format!("{out}/{n}-{i:02}.json"), json.to_string())
                .expect("a written panel");
            i += 1;
        }
        eprintln!("{n}: {i} panels");
    }
}

/// `chains fit TEACHER_DIR [form ...]` or `chains gallery OUT_DIR TEACHER_DIR [form ...]`.
pub fn run(args: &[String]) {
    let rest = |from: usize| args[from..].iter().map(String::as_str).collect::<Vec<_>>();
    match args[0].as_str() {
        "fit" => fit(&args[1], &rest(2)),
        "gallery" => gallery(&args[1], &args[2], &rest(3)),
        other => panic!("unknown chains command {other}: fit or gallery"),
    }
}
