//! Native V2 geology harness. All generation actions use the same host entry point as the editor.
mod client;
mod compare;
mod picture;
mod report;

use atlas_map::MapRef;
use client::Server;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub struct Harness {
    pub server: Server,
    /// The one atlas every worktree shares, in the main checkout.
    pub home: PathBuf,
    pub reports: PathBuf,
}
impl Harness {
    fn new() -> io::Result<Self> {
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()?;
        let common = Command::new("git")
            .arg("-C")
            .arg(&checkout)
            .args(["rev-parse", "--git-common-dir"])
            .output()?;
        let common = String::from_utf8_lossy(&common.stdout).trim().to_owned();
        let main = checkout.join(common).join("..").canonicalize()?;
        let home = env::var_os("ATLAS_LOCAL_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| main.join(".artifacts/local-atlas"));
        let port = env::var("ATLAS_LOCAL_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(44138);
        // The launcher names the address it bound: loopback, or a development node's LAN.
        let host = env::var("ATLAS_LOCAL_HOST").unwrap_or_else(|_| "127.0.0.1".into());
        Ok(Self {
            server: Server::new(&host, port),
            reports: checkout.join(".artifacts/local-atlas"),
            home,
        })
    }
    fn world_file(&self) -> PathBuf {
        self.home.join("world-v2.json")
    }
    fn map_folder(&self, name: &str) -> io::Result<PathBuf> {
        let folder = slug(name, &['.', '-']);
        if matches!(folder.as_str(), "" | "." | "..") || name.contains(['/', '\\']) {
            return Err(io::Error::other(
                "Choose a map name within the atlas folder",
            ));
        }
        Ok(self.reports.join("maps").join(folder))
    }
    fn reference(&self, name: Option<&str>) -> io::Result<MapRef> {
        let path = match name {
            Some(n) => {
                let folder = self.map_folder(n)?;
                let local = folder.join("map.json");
                if local.try_exists()? {
                    local
                } else {
                    self.home
                        .join("maps")
                        .join(folder.file_name().unwrap())
                        .join("map.json")
                }
            }
            None => self.world_file(),
        };
        let kept: Kept = read_json(&path).map_err(|e| {
            io::Error::other(format!(
                "{}: {e}. Run world to keep a V2 world.",
                path.display()
            ))
        })?;
        let mut reference = kept.reference;
        if let Ok(Some(saved)) = self.server.call::<Option<Value>>(
            "maps/library",
            &json!({"method": "find", "args": [reference.map_id]}),
        ) {
            if let Ok(latest) = serde_json::from_value::<MapRef>(saved["reference"].clone()) {
                if latest.map_id == reference.map_id {
                    reference = latest;
                }
            }
        }
        if !self.geology::<bool>(&json!({"action":"available","map":reference}))? {
            return Err(io::Error::other("This map has no V2 geology checkpoint"));
        }
        Ok(reference)
    }
    fn geology<T: DeserializeOwned>(&self, action: &Value) -> io::Result<T> {
        self.server
            .call("maps/editing", &json!({"method":"geology","args":[action]}))
    }
    fn open(&self, reference: &MapRef) -> io::Result<Value> {
        self.server
            .call("maps/read", &json!({"method": "open", "args": [reference]}))
    }
}

/// Text with each run of other characters replaced by one `-`; letters, digits, `_` and
/// the `keep` characters stay.
pub fn slug(text: &str, keep: &[char]) -> String {
    let mut out = String::new();
    let mut joined = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || keep.contains(&c) {
            out.push(c);
            joined = false;
        } else if !joined {
            out.push('-');
            joined = true;
        }
    }
    out
}
pub fn read_json<T: DeserializeOwned>(path: &Path) -> io::Result<T> {
    serde_json::from_slice(&fs::read(path)?).map_err(io::Error::other)
}
pub fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    fs::write(path, serde_json::to_vec_pretty(value)?)
}

#[derive(Serialize, Deserialize)]
struct Kept {
    reference: MapRef,
}

/// Options after the command: `--name value` pairs and the flags that take no value.
struct Options {
    positionals: Vec<String>,
    // hpc-exempt: command-line options by name.
    values: BTreeMap<String, String>,
}
const FLAGS: [&str; 3] = ["fresh", "outline", "reroll"];
impl Options {
    fn parse(arguments: impl Iterator<Item = String>) -> io::Result<Self> {
        let mut positionals = Vec::new();
        let mut values = BTreeMap::new();
        let mut arguments = arguments.peekable();
        while let Some(argument) = arguments.next() {
            match argument.strip_prefix("--") {
                Some(flag) if FLAGS.contains(&flag) => {
                    values.insert(flag.to_owned(), "true".to_owned());
                }
                Some(name) => {
                    let value = arguments
                        .next()
                        .ok_or_else(|| io::Error::other(format!("--{name} needs a value")))?;
                    values.insert(name.to_owned(), value);
                }
                None => positionals.push(argument),
            }
        }
        Ok(Self {
            positionals,
            values,
        })
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }
    fn flag(&self, name: &str) -> bool {
        self.values.contains_key(name)
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
const USAGE: &str = "Local atlas · Generation V2
  world [--quality draft|standard|fine] [--adaptive 1|2|4|8|16|32] [--fresh] [--name NAME] [--seed INTEGER] [--width METRES] [--height METRES] [--through STAGE]
  region --at X,Y (--width METRES [--height METRES] | --outline --choice N)
         --name NAME [--parent MAP_FOLDER] [--seed INTEGER] [--fresh]
         [--level region|city|street|ground] [--hex-size SIZE] [--quality draft|standard|fine] [--adaptive 1|2|4|8|16|32] [--through STAGE]
  rerun MAP_FOLDER --from STAGE_OR_PROCESS [--name NAME] [--parent MAP_FOLDER] [--through STAGE] [--reroll]
  geology '<action JSON>'
  summary|history MAP_FOLDER
  raster MAP_FOLDER LAYER...
  compare FIRST_FOLDER SECOND_FOLDER
Run scripts/local-atlas.sh up to build and start the native host.";

fn run() -> io::Result<()> {
    let mut arguments = env::args().skip(1);
    let Some(command) = arguments.next() else {
        println!("{USAGE}");
        return Ok(());
    };
    match command.as_str() {
        "--help" | "-h" | "help" => {
            println!("{USAGE}");
            return Ok(());
        }
        "--version" => {
            println!("local_atlas V2");
            return Ok(());
        }
        "world" | "region" | "rerun" | "geology" | "summary" | "compare" | "history" | "raster"
        | "check-map" => {}
        _ => {
            return Err(io::Error::other(format!(
                "Unsupported V2 harness command '{command}'.\n{USAGE}"
            )))
        }
    }
    let options = Options::parse(arguments)?;
    let args = &options.positionals;
    let permits: &[&str] = match command.as_str() {
        "world" => &[
            "fresh", "name", "seed", "width", "height", "quality", "adaptive", "through",
        ],
        "region" => &[
            "at", "width", "height", "outline", "choice", "name", "parent", "seed", "fresh",
            "level", "hex-size", "quality", "adaptive", "through",
        ],
        "rerun" => &["from", "name", "parent", "through", "reroll"],
        _ => &[],
    };
    for flag in options.values.keys() {
        if !permits.contains(&flag.as_str()) {
            return Err(io::Error::other(format!(
                "Unsupported V2 {command} option --{flag}"
            )));
        }
    }
    let h = Harness::new()?;
    match (command.as_str(), args.as_slice()) {
        ("world", []) => world(&h, &options),
        ("region", []) => region(&h, &options),
        ("rerun", [source]) => rerun(&h, source, &options),
        ("geology", [action]) => {
            let action: Value = serde_json::from_str(action)?;
            if action["action"] == "accept" {
                let name = action["name"]
                    .as_str()
                    .ok_or_else(|| io::Error::other("Accept requires a map name"))?;
                let dir = h.map_folder(name)?;
                let reference: MapRef = h.geology(&action)?;
                save(&h, &reference)?;
                fs::create_dir_all(&dir)?;
                write_json(&dir.join("map.json"), &h.open(&reference)?)?;
                println!("{}", serde_json::to_string(&reference)?);
            } else {
                let reply: Value = h.geology(&action)?;
                println!("{}", serde_json::to_string(&reply)?);
            }
            Ok(())
        }
        ("compare", [a, b]) => {
            let first = h.reference(Some(a))?;
            let second = h.reference(Some(b))?;
            compare::compare(&h.server, [(a, &first), (b, &second)])
        }
        ("summary", [name]) => {
            report::report(&h.server, &h.reference(Some(name))?, &h.map_folder(name)?)
        }
        ("check-map", [name]) => h.reference(Some(name)).map(drop),
        ("history", [name]) => {
            let entries: Value = h.server.call(
                "maps/read",
                &json!({"method":"history","args":[h.reference(Some(name))?,null]}),
            )?;
            let dir = h.map_folder(name)?;
            fs::create_dir_all(&dir)?;
            write_json(&dir.join("history.json"), &entries)?;
            println!("{}", dir.join("history.json").display());
            Ok(())
        }
        ("raster", [name, layers @ ..]) if !layers.is_empty() => {
            let r = h.reference(Some(name))?;
            raster(&h, name, &r, layers)
        }
        _ => Err(io::Error::other(USAGE)),
    }
}
fn positive(options: &Options, key: &str, default: f64) -> io::Result<f64> {
    let n = options
        .get(key)
        .map(str::parse::<f64>)
        .transpose()
        .map_err(io::Error::other)?
        .unwrap_or(default);
    if n.is_finite() && n > 0. {
        Ok(n)
    } else {
        Err(io::Error::other(format!(
            "--{key} needs a positive finite distance"
        )))
    }
}
fn adaptive_opt(options: &Options) -> io::Result<Option<u8>> {
    options
        .get("adaptive")
        .map(str::parse::<u8>)
        .transpose()
        .map_err(io::Error::other)
}
fn seed(options: &Options) -> io::Result<Option<i32>> {
    options
        .get("seed")
        .map(str::parse::<i32>)
        .transpose()
        .map_err(io::Error::other)
}
/// Generate a map from `action` and accept it as `name`; with `through`, the candidate
/// advances a stage at a time until that stage has run.
fn generate(h: &Harness, name: &str, action: Value, through: Option<&str>) -> io::Result<MapRef> {
    let dir = h.map_folder(name)?;
    let mut preview: Value = h.geology(&action)?;
    if let Some(stage) = through {
        let token_eq = |a: &str, b: &str| {
            let norm = |s: &str| {
                s.bytes()
                    .filter(|c| !matches!(c, b'-' | b'_' | b' '))
                    .map(|c| c.to_ascii_lowercase())
                    .collect::<Vec<_>>()
            };
            norm(a) == norm(b)
        };
        let stage_matches = |s: &Value| {
            let name = s["name"].as_str().unwrap_or("");
            token_eq(name, stage)
                || (token_eq(stage, "geology")
                    && matches!(name, "Continental geology" | "Local geology"))
        };
        let ran = |p: &Value| {
            p["stages"]
                .as_array()
                .is_some_and(|s| s.iter().any(|s| stage_matches(s) && s["run"] == true))
        };
        let known = preview["stages"]
            .as_array()
            .is_some_and(|s| s.iter().any(stage_matches));
        if !known {
            let names: Vec<&str> = preview["stages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["name"].as_str())
                .collect();
            return Err(io::Error::other(format!(
                "No stage named '{stage}'. Available stages: {}",
                names.join(", ")
            )));
        }
        while !ran(&preview) {
            preview = h.geology(
                &json!({"action":"vary","candidate":preview["candidate"],"change":{"kind":"advance"}}),
            )?;
        }
    }
    let candidate = &preview["candidate"];
    let reference: MapRef =
        match h.geology(&json!({"action":"accept","candidate":candidate,"name":name})) {
            Ok(r) => r,
            Err(e) => {
                let _ = h.geology::<Value>(&json!({"action":"discard","candidates":[candidate]}));
                return Err(e);
            }
        };
    save(h, &reference)?;
    report::report(&h.server, &reference, &dir)?;
    Ok(reference)
}
fn world(h: &Harness, options: &Options) -> io::Result<()> {
    if options.values.is_empty() && h.world_file().try_exists()? {
        let kept = h.reference(None)?;
        println!("Kept V2 world {}", serde_json::to_string(&kept)?);
        return Ok(());
    }
    let name = options.get("name").unwrap_or("V2 world");
    let frame = [
        0.,
        0.,
        positive(options, "width", 6_000_000.)?,
        positive(options, "height", 3_000_000.)?,
    ];
    // A world generated only through one stage stops there, so the stages before a
    // later one can be judged on their own.
    let through = options.get("through");
    let reference = generate(
        h,
        name,
        json!({"action":"start","allStages":through.is_none(),"quality":options.get("quality"),"adaptive":adaptive_opt(options)?,"frame":frame,"seed":seed(options)?}),
        through,
    )?;
    if options.get("name").is_none() {
        write_json(&h.world_file(), &Kept { reference })?;
    }
    Ok(())
}
fn latest_parent_ref(
    h: &Harness,
    source_ref: &MapRef,
    explicit: Option<&str>,
) -> io::Result<Option<MapRef>> {
    if let Some(folder) = explicit {
        return Ok(Some(h.reference(Some(folder))?));
    }
    let map = h.open(source_ref)?;
    let Ok(pinned) = serde_json::from_value::<MapRef>(map["parent"].clone()) else {
        return Ok(None);
    };
    let saved: Option<Value> = h.server.call(
        "maps/library",
        &json!({"method": "find", "args": [pinned.map_id]}),
    )?;
    let Some(saved) = saved else {
        return Ok(None);
    };
    let Ok(latest) = serde_json::from_value::<MapRef>(saved["reference"].clone()) else {
        return Ok(None);
    };
    if latest.map_id == pinned.map_id && latest.revision != pinned.revision {
        println!(
            "Refreshing parent {} from revision {} to {}",
            pinned.map_id, pinned.revision, latest.revision
        );
        return Ok(Some(latest));
    }
    Ok(None)
}

fn rerun(h: &Harness, source: &str, o: &Options) -> io::Result<()> {
    let from = o
        .get("from")
        .ok_or_else(|| io::Error::other("Rerun requires --from STAGE_OR_PROCESS"))?;
    let name = o.get("name").unwrap_or(source);
    let copy = name != source;
    let source_ref = h.reference(Some(source))?;
    let refreshed_parent = latest_parent_ref(h, &source_ref, o.get("parent"))?;
    let started = std::time::Instant::now();
    let mut start_action = json!({
        "action": "start",
        "map": source_ref,
        "copy": copy,
        "allStages": false,
    });
    if let Some(parent_ref) = refreshed_parent {
        start_action["parent"] = json!(parent_ref);
    }
    let opened: Value = h.geology(&start_action)?;
    let open_s = started.elapsed().as_secs_f64();
    let candidate = opened["candidate"].clone();
    let t_vary = std::time::Instant::now();
    let varied: Value = match h.geology(&json!({
        "action": "vary",
        "candidate": candidate,
        "change": {
            "kind": "rerun",
            "from": from,
            "reroll": o.flag("reroll"),
            "through": o.get("through"),
        },
    })) {
        Ok(v) => v,
        Err(e) => {
            let _ = h.geology::<Value>(&json!({"action": "discard", "candidates": [candidate]}));
            return Err(e);
        }
    };
    let vary_s = t_vary.elapsed().as_secs_f64();
    let next_candidate = &varied["candidate"];
    let t_accept = std::time::Instant::now();
    let reference: MapRef = match h.geology(&json!({
        "action": "accept",
        "candidate": next_candidate,
        "name": name,
    })) {
        Ok(r) => r,
        Err(e) => {
            let _ =
                h.geology::<Value>(&json!({"action": "discard", "candidates": [next_candidate]}));
            return Err(e);
        }
    };
    let accept_s = t_accept.elapsed().as_secs_f64();
    let t_report = std::time::Instant::now();
    let dir = h.map_folder(name)?;
    save(h, &reference)?;
    report::report(&h.server, &reference, &dir)?;
    let report_s = t_report.elapsed().as_secs_f64();
    println!(
        "Reran {source} from '{from}' -> {name} in {:.1}s (open {open_s:.1}s, compute {vary_s:.1}s, publish {accept_s:.1}s, report {report_s:.1}s)",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
fn region(h: &Harness, o: &Options) -> io::Result<()> {
    let name = o
        .get("name")
        .ok_or_else(|| io::Error::other("Region requires --name"))?;
    if !o.flag("fresh") && h.reference(Some(name)).is_ok() {
        return Err(io::Error::other(format!(
            "Map '{name}' already exists; use 'scripts/local-atlas.sh rerun {name} --from <stage>' to update it in place without regenerating Geology, or pass --fresh to create a new map."
        )));
    }
    let at = o
        .get("at")
        .and_then(|s| s.split_once(','))
        .ok_or_else(|| io::Error::other("--at requires X,Y in metres"))?;
    let (x, y) = (
        at.0.parse::<f64>().map_err(io::Error::other)?,
        at.1.parse::<f64>().map_err(io::Error::other)?,
    );
    if !x.is_finite() || !y.is_finite() {
        return Err(io::Error::other("Coordinates must be finite"));
    }
    if o.flag("outline") == o.get("width").is_some()
        || (o.flag("outline") && o.get("height").is_some())
        || (!o.flag("outline") && o.get("choice").is_some())
    {
        return Err(io::Error::other(
            "Choose --width (and optional --height) or --outline (and optional --choice)",
        ));
    }
    let roll = seed(o)?;
    let parent = h.reference(o.get("parent"))?;
    let map = h.open(&parent)?;
    let space = &map["primarySpaceId"];
    let (geometry, path) = if o.flag("outline") {
        let choice = o
            .get("choice")
            .map(str::parse)
            .transpose()
            .map_err(io::Error::other)?;
        let (region, _) = region_at(h, &parent, space.clone(), [x, y], choice)?;
        (region["geometry"].clone(), json!([region]))
    } else {
        let w = positive(o, "width", 1.)? / 2.;
        let d = positive(o, "height", 1.5 * w)? / 2.;
        (
            json!({"type":"Polygon","coordinates":[[[x-w,y-d],[x+w,y-d],[x+w,y+d],[x-w,y+d],[x-w,y-d]]]}),
            json!([]),
        )
    };
    let local = match (o.get("level").unwrap_or("region"), o.get("hex-size")) {
        ("region", None) => Value::Null,
        ("city", None) => json!({"kind":"city"}),
        (level @ ("ground" | "street"), hex) => {
            let size: atlas_publication::profile::HexSize =
                serde_json::from_value(json!(hex.unwrap_or("3m")))?;
            json!({"kind":level,"hexSize":size})
        }
        _ => return Err(io::Error::other(
            "Choose --level region, city, street or ground. Street and ground accept --hex-size.",
        )),
    };
    let through = o.get("through");
    generate(
        h,
        name,
        json!({"action":"start","allStages":through.is_none(),"quality":o.get("quality"),"adaptive":adaptive_opt(o)?,"local":local,"seed":roll,"selection":{"parent":parent,"spaceId":space,"geometry":geometry,"featureIds":[],"regionPath":path}}),
        through,
    )
    .map(drop)
}
/// Keeps the map in the server library, as Save map does.
fn save(harness: &Harness, reference: &MapRef) -> io::Result<()> {
    let saved: Option<Value> = harness.server.call(
        "maps/library",
        &json!({"method": "find", "args": [reference.map_id]}),
    )?;
    let saved = saved.unwrap_or(Value::Null);
    if saved["reference"]["revision"] == json!(reference.revision) {
        return Ok(());
    }
    let or = |value: &Value, default: Value| {
        if value.is_null() {
            default
        } else {
            value.clone()
        }
    };
    harness.server.call::<Value>(
        "maps/library",
        &json!({"method": "save", "args": [{
            "reference": reference,
            "expectedVersion": saved["version"],
            "navigation": or(&saved["navigation"], json!({"version": 0, "regions": [], "views": []})),
            "settings": or(&saved["settings"], json!({})),
        }]}),
    )?;
    Ok(())
}

fn region_at(
    harness: &Harness,
    reference: &MapRef,
    space: Value,
    [x, y]: [f64; 2],
    choice: Option<usize>,
) -> io::Result<(Value, [f64; 4])> {
    let map = harness.open(reference)?;
    let choices: Value = harness.server.call(
        "maps/navigation",
        &json!({"method": "choices", "args": [
            reference,
            {"version": 0, "regions": [], "views": []},
            {"spaceId": space, "parentId": null, "editingId": null, "position": [x, y],
             "viewport": map["bounds"], "cuts": []},
        ]}),
    )?;
    let candidates = choices["candidates"]
        .as_array()
        .filter(|all| !all.is_empty())
        .ok_or_else(|| io::Error::other("The parent map offers no region at that point"))?;
    fn visit(value: &Value, bounds: &mut [f64; 4]) {
        match value.as_array() {
            Some(pair) if pair.len() >= 2 && pair[0].is_number() => {
                let (x, y) = (pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap());
                *bounds = [
                    bounds[0].min(x),
                    bounds[1].min(y),
                    bounds[2].max(x),
                    bounds[3].max(y),
                ];
            }
            Some(items) => items.iter().for_each(|item| visit(item, bounds)),
            None => {}
        }
    }
    let extent = |candidate: &Value| {
        let mut bounds = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        visit(&candidate["geometry"]["coordinates"], &mut bounds);
        bounds
    };
    for (index, candidate) in candidates.iter().enumerate() {
        let b = extent(candidate);
        println!(
            "  choice {index}: {} ({:.0} × {:.0} m)",
            candidate["name"].as_str().unwrap_or("unnamed"),
            b[2] - b[0],
            b[3] - b[1]
        );
    }
    let Some(index) = choice.filter(|&n| n < candidates.len()) else {
        return Err(io::Error::other(
            "Choose one of these regions with --choice n",
        ));
    };
    let candidate = &candidates[index];
    let bounds = extent(candidate);
    println!(
        "Refining choice {index}, {}",
        candidate["name"].as_str().unwrap_or("unnamed")
    );
    let region = json!({
        "id": uuid::Uuid::new_v4().to_string(), "name": candidate["name"], "spaceId": space,
        "parentId": null, "geometry": candidate["geometry"], "child": null,
    });
    Ok((region, bounds))
}
/// Saves raster layers of a kept map as GeoTIFFs beside its report.
fn raster(harness: &Harness, name: &str, reference: &MapRef, layers: &[String]) -> io::Result<()> {
    let directory = harness.map_folder(name)?;
    fs::create_dir_all(&directory)?;
    let map = harness.open(reference)?;
    let rasters: Vec<&Value> = map["layers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|layer| layer["source"]["kind"] == "raster")
        .collect();
    for query in layers {
        let find_by = |pred: &dyn Fn(&Value) -> bool| rasters.iter().copied().find(|l| pred(l));
        let layer = find_by(&|l| l["id"].as_str() == Some(query.as_str()))
            .or_else(|| {
                find_by(&|l| {
                    l["id"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(query))
                })
            })
            .or_else(|| {
                find_by(&|l| {
                    l["name"]
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(query))
                })
            })
            .or_else(|| {
                find_by(&|l| {
                    l["id"]
                        .as_str()
                        .and_then(|s| s.rsplit_once(':').map(|(_, tail)| tail))
                        .is_some_and(|tail| tail.eq_ignore_ascii_case(query))
                })
            })
            .ok_or_else(|| {
                let available: Vec<String> = rasters
                    .iter()
                    .map(|l| {
                        format!(
                            "{} ({})",
                            l["id"].as_str().unwrap_or("?"),
                            l["name"].as_str().unwrap_or("?")
                        )
                    })
                    .collect();
                io::Error::other(format!(
                    "No raster layer '{query}'. Available: {}",
                    available.join(", ")
                ))
            })?;
        let canonical_id = layer["id"].as_str().unwrap_or(query.as_str());
        let asset = layer["source"]["data"]["assetId"]
            .as_str()
            .unwrap_or_default();
        let bytes = harness.server.get(&format!(
            "/api/maps/{}/{}/assets/{asset}",
            reference.map_id, reference.revision
        ))?;
        let file = directory.join(format!("{}.tif", slug(canonical_id, &['.', '-'])));
        fs::write(&file, bytes)?;
        println!("{}", file.display());
    }
    Ok(())
}
