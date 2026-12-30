//! One edit, playback, interruption, packaging and undo comparison for both projects.
mod audit;
mod edits;
mod kits;
mod measure;
mod products;
mod recovery;
mod replay;
mod runner;
#[cfg(test)]
mod tests;

use Game::*;
use anyhow::{Context, Result, bail, ensure};
use runner::{Tools, call};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Game {
    Emberford,
    #[serde(rename = "alder-reach")]
    Alder,
}

impl Game {
    fn name(self) -> &'static str {
        match self {
            Emberford => "emberford",
            Alder => "alder-reach",
        }
    }

    fn inputs_from(self, root: &Path) -> Result<Value> {
        let (rules, view) = match self {
            Emberford => (
                "action/examples/emberford.json",
                "viewer/bellback/examples/trail.json",
            ),
            Alder => (
                "action/examples/hearthstead.json",
                "viewer/cameras/hearthstead.json",
            ),
        };
        Ok(json!({"source":load(&root.join(rules))?,"view":load(&root.join(view))?}))
    }

    fn inputs(self, tools: &Tools) -> Result<Value> {
        let mut inputs = self.inputs_from(&tools.checkout)?;
        let source = &mut inputs["source"];
        if let Alder = self {
            // Make the implicit project map explicit before taking the first revision.
            let plan = products::compose(tools, source)?;
            source["map"] = plan["map"].clone();
            ensure!(
                products::compose(tools, source)? == plan,
                "Materializing the map changed the baseline"
            );
        }
        Ok(inputs)
    }

    fn preflight(self, root: &Path, edits: &edits::Project) -> Result<()> {
        let mut base = self.inputs_from(root)?;
        if let Alder = self
            && base["source"].get("map").is_none()
        {
            base["source"]["map"] =
                load(&root.join("action/examples/alder-reach.json"))?["map"].take();
        }
        edits.apply(&base)?;
        Ok(())
    }

    fn edit(self, base: &Value, change: Change) -> Result<Value> {
        let (path, old, new) = match (self, change) {
            (Emberford, Change::Camera) => ("/view/shots/0/camera/azimuth", -95, -94),
            (Emberford, Change::Rule) => ("/source/boss/moves/1/damage", 35, 34),
            (Alder, Change::Camera) => ("/view/shots/0/fov_y", 38, 39),
            (Alder, Change::Rule) => ("/source/map/recipes/hearth/0", 1, 2),
            _ => bail!("Expected a data edit"),
        };
        let mut next = base.clone();
        let field = next
            .pointer_mut(path)
            .with_context(|| format!("Missing {path}"))?;
        ensure!(*field == old, "Unexpected baseline at {path}");
        *field = json!(new);
        Ok(next)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Base,
    Camera,
    Rule,
    Edited { source: bool, view: bool },
    Undo,
}

impl Change {
    fn source(self) -> bool {
        matches!(self, Self::Rule | Self::Edited { source: true, .. })
    }

    fn view(self) -> bool {
        matches!(self, Self::Camera | Self::Edited { view: true, .. })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Camera => "camera",
            Self::Rule => "rule",
            Self::Edited { .. } => "edited",
            Self::Undo => "undo",
        }
    }
}

fn schedule(project: Option<&edits::Project>) -> Vec<Change> {
    match project {
        Some(p) => vec![Change::Base, p.change(), Change::Undo],
        None => vec![Change::Base, Change::Camera, Change::Rule, Change::Undo],
    }
}

struct Case<'a> {
    tools: &'a Tools,
    game: Game,
    dir: PathBuf,
    inputs: Value,
    project: Option<&'a edits::Project>,
}

type Files = BTreeMap<String, String>;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn string(v: &Value) -> Result<&str> {
    v.as_str().context("Missing string")
}

fn digest(v: &Value) -> Result<&str> {
    let s = string(v)?;
    ensure!(
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "Invalid digest"
    );
    Ok(s)
}

fn save(path: &Path, value: &Value) -> Result<()> {
    let file = fs::File::create_new(path).with_context(|| format!("Create {}", path.display()))?;
    use io::Write;
    let mut writer = io::BufWriter::new(file);
    serde_json::to_writer(&mut writer, value)?;
    writer.flush()?;
    Ok(())
}

fn load(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path).with_context(|| format!("Read {}", path.display()))?)
        .map_err(Into::into)
}

fn hash(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path).with_context(|| format!("Open {}", path.display()))?;
    io::copy(&mut file, &mut hasher).with_context(|| format!("Hash {}", path.display()))?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn inventory(root: &Path) -> Result<Files> {
    collect_files(root, false)
}

fn collect_files(root: &Path, checkout: bool) -> Result<Files> {
    fn scan(root: &Path, dir: &Path, files: &mut Files, checkout: bool) -> Result<()> {
        let listing = || format!("List {}", dir.display());
        for child in fs::read_dir(dir).with_context(listing)? {
            let child = child.with_context(listing)?;
            let path = child.path();
            if checkout && (child.file_name() == ".git" || child.file_name() == "target") {
                continue;
            }
            let inspect = || format!("Inspect {}", path.display());
            let kind = child.file_type().with_context(inspect)?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                ensure!(
                    child.metadata().with_context(inspect)?.file_attributes() & 0x400 == 0,
                    "Unexpected reparse point {}",
                    path.display()
                );
            }
            let name = path
                .strip_prefix(root)?
                .to_str()
                .with_context(|| format!("Non UTF-8 name in {}", dir.display()))?
                .replace('\\', "/");
            if kind.is_dir() {
                scan(root, &path, files, checkout)?;
            } else {
                ensure!(
                    kind.is_file() && files.insert(name, hash(&path)?).is_none(),
                    "Unexpected file {}",
                    path.display()
                );
            }
        }
        Ok(())
    }
    let mut files = Files::new();
    scan(root, root, &mut files, checkout)?;
    Ok(files)
}

fn revision(inputs: &Value) -> Result<String> {
    Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(inputs)?)))
}

fn select(dir: &Path, id: &str) -> Result<Value> {
    digest(&json!(id))?;
    let bytes = fs::read(dir.join(format!("{id}.json")))?;
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == id,
        "Revision bytes changed"
    );
    let inputs = serde_json::from_slice(&bytes)?;
    ensure!(revision(&inputs)? == id, "Noncanonical revision");
    Ok(inputs)
}

fn compare(base: &Value, now: &Value, change: Change) -> Result<Value> {
    let rule = change.source();
    let camera = change.view();
    let custom = matches!(change, Change::Edited { .. });
    ensure!(
        (now["revision"] != base["revision"]) == (rule || camera)
            && (now["replay"] != base["replay"]) == rule
            && ["trace", "source_revision"]
                .iter()
                .all(|k| (now["replay"][*k] != base["replay"][*k]) == rule)
            && (now["recovery"] != base["recovery"]) == rule,
        "Revision, playback or recovery changed unexpectedly"
    );
    let mut changed = vec![];
    for (key, expected) in [("common", rule), ("display", camera)] {
        let current = &now["products"][key];
        ensure!(
            current["file"].is_string()
                && current["file"] == base["products"][key]["file"]
                && (current["blake3"] != base["products"][key]["blake3"]) == expected
                && (current != &base["products"][key]) == expected,
            "Unexpected {key} invalidation"
        );
        if expected {
            changed.push(current["file"].clone());
        }
    }
    if !custom {
        ensure!(
            (now["products"]["camera"] != base["products"]["camera"]) == camera,
            "Unexpected camera invalidation"
        );
    }
    if change == Change::Undo {
        ensure!(now == base, "Undo did not reproduce baseline");
    }
    Ok(json!(changed))
}

fn exercise(
    tools: &Tools,
    game: Game,
    root: &Path,
    kits: bool,
    project: Option<&edits::Project>,
    base: &Value,
) -> Result<(Value, Value)> {
    let home = root.join(game.name());
    fs::create_dir(&home)?;
    let original = revision(base)?;
    let mut baseline = Value::Null;
    let mut packed = Files::new();
    let mut cases = Vec::new();
    let mut costs = Vec::new();
    let mut prior = Vec::new();
    let mut request = Value::Null;
    let mut expected = Value::Null;
    let mut rule_store = None;
    let mut base_index = Value::Null;
    let mut originals = Files::new();
    for change in schedule(project) {
        let label = change.name();
        eprintln!("{} {label}", game.name());
        let dir = home.join(label);
        fs::create_dir(&dir)?;
        let id = if change == Change::Undo {
            original.clone()
        } else {
            let inputs = if change == Change::Base {
                base.clone()
            } else {
                let selected = select(&home, &original)?;
                match project {
                    Some(p) => p.apply(&selected)?,
                    None => game.edit(&selected, change)?,
                }
            };
            let id = revision(&inputs)?;
            save(&home.join(format!("{id}.json")), &inputs)?;
            id
        };
        let case = Case {
            tools,
            game,
            dir,
            inputs: select(&home, &id)?,
            project,
        };
        let start = Instant::now();
        let replay = case.check(change)?;
        let replay_ms = ms(start);
        let end = &replay["observed"];
        if change == Change::Base {
            request = case.request();
            expected = end.clone();
        }
        let diagnose = Instant::now();
        let diagnosis = case.diagnose(&request, &expected, end, change)?;
        let diagnosis_ms = ms(diagnose);
        let mut stats = measure::server(&case, &replay)?;
        let cook = Instant::now();
        let (products, barrier) = case.products(end, &diagnosis, &mut stats, change)?;
        stats["product_checks_ms"] = json!(ms(cook));
        let index = &stats["range"]["index"];
        if change == Change::Base {
            base_index = index.clone();
        }
        ensure!(
            (index["blake3"] != base_index["blake3"]) == change.source(),
            "Unexpected cooked input index change"
        );
        let timer = Instant::now();
        let recovery = case.recover(end, barrier)?;
        stats["recovery_ms"] = json!(ms(timer));
        let report = json!({"revision":id,"products":products,"recovery":recovery,"diagnosis":diagnosis,
            "replay":{"source_revision":end["revision"],"state":end["state"],"trace":end["trace"],
                "content":end["content"],"boundary":end["position"]["boundary"],"outcome":end["outcome"]}});
        if change == Change::Base {
            baseline = report.clone();
        } else if change.source() {
            rule_store = Some((case.dir.clone(), report["recovery"]["end"].clone()));
        } else if change == Change::Undo
            && let Some((path, selected)) = &rule_store
        {
            stats["rewind_refused"] = case.refuse_rewind(path, selected, end)?;
        }
        let invalidated = compare(&baseline, &report, change)?;
        if kits {
            let start = Instant::now();
            let (kit, files) = case.package(end)?;
            if change == Change::Base {
                packed = files.clone();
            }
            let diff = kits::compare(game, change, &packed, &files)?;
            stats["package"] = json!({"result":kit,"changed_files":diff,"wall_ms":ms(start)});
        }
        stats["replay_pair_ms"] = json!(replay_ms);
        stats["diagnosis_ms"] = json!(diagnosis_ms);
        stats["case_wall_ms"] = json!(ms(start));
        save(&case.dir.join("evidence.json"), &report)?;
        let files = inventory(&case.dir)?;
        if project.is_some() {
            if change == Change::Base {
                originals = files.clone();
            }
            stats["changed_files"] = edits::differences(&originals, &files, change)?;
        }
        prior.push((case.dir.clone(), files, id));
        cases.push(json!({"case":label,"changed_products":invalidated,"evidence":report}));
        costs.push(json!({"case":label,"measurements":stats}));
    }
    for (path, files, id) in prior {
        select(&home, &id)?;
        ensure!(
            inventory(&path)? == files,
            "A later selection changed {}",
            path.display()
        );
    }
    Ok((json!(cases), json!(costs)))
}

fn projects(batch: Option<&edits::Batch>) -> Vec<(Game, Option<&edits::Project>)> {
    match batch {
        Some(b) => b.projects.iter().map(|p| (p.game, Some(p))).collect(),
        None => vec![(Emberford, None), (Alder, None)],
    }
}

fn verified_kits(timings: &Value, kits: bool, batch: Option<&edits::Batch>) -> Result<usize> {
    let mut count = 0;
    for (game, project) in projects(batch) {
        let rows = timings[game.name()]
            .as_array()
            .context("Missing project results")?;
        let names = schedule(project);
        ensure!(rows.len() == names.len(), "Incomplete workflow");
        for (row, change) in rows.iter().zip(names) {
            let name = change.name();
            ensure!(row["case"] == name, "Expected {name}");
            let package = row["measurements"].get("package");
            ensure!(
                package.is_some() == kits,
                "Unexpected package scope for {name}"
            );
            if let Some(info) = package {
                ensure!(
                    info["result"]["installed_checks"] == true,
                    "Missing {name} installation"
                );
                count += 1;
            }
        }
    }
    Ok(count)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if let [mode, route, game, reference, attempt, bin] = args.as_slice()
        && mode == "audit"
    {
        let result = audit::check(
            route.to_str().context("Expected a route")?,
            game.to_str().context("Expected a game")?,
            Path::new(reference),
            Path::new(attempt),
            Path::new(bin),
        )?;
        println!("{result}");
        return Ok(());
    }
    let [mode, out, repo, launcher, root, tail @ ..] = args.as_slice() else {
        bail!(
            "Use artifacts project ROOT CHECKOUT workflow portable|kits NEW_DIRECTORY [--edits FILE] or project-workflow audit common|native GAME REFERENCE ATTEMPT TRUSTED_BIN"
        )
    };
    ensure!(
        mode == "portable" || mode == "kits",
        "Expected portable or kits"
    );
    let kits = mode == "kits";
    ensure!(
        !kits || cfg!(all(windows, target_arch = "x86_64")),
        "The kit comparison requires native Windows x64"
    );
    let checkout = Path::new(repo).canonicalize()?;
    let output = std::path::absolute(out)?;
    taktvale_check::workflow_paths(&checkout, Path::new(root), &output)?;
    let batch = match tail {
        [] => None,
        [flag, file] if flag == "--edits" => Some(edits::Batch::read(Path::new(file))?),
        _ => bail!("Expected --edits FILE"),
    };
    if let Some(spec) = &batch {
        for project in &spec.projects {
            project
                .game
                .preflight(&checkout, project)
                .with_context(|| project.game.name())?;
        }
    }
    fs::create_dir(&output).context("Expected a fresh output directory")?;
    if let Some(spec) = &batch {
        save(&output.join("edits.json"), &json!(spec))?;
    }
    let sources = collect_files(&checkout, true)?;
    let dependencies = json!(taktvale_check::locks::dependencies(&checkout)?);
    let (tools, builds) = Tools::build(checkout, launcher.into(), std::path::absolute(root)?)?;
    let mut games = json!({});
    let mut timings = json!({});
    // Check every requested field before starting any of the package builds.
    let mut ready = Vec::new();
    for (game, project) in projects(batch.as_ref()) {
        let base = game.inputs(&tools)?;
        if let Some(p) = project {
            p.apply(&base).with_context(|| game.name())?;
        }
        ready.push((game, project, base));
    }
    for (game, project, base) in ready {
        let (cases, cost) =
            exercise(&tools, game, &output, kits, project, &base).with_context(|| game.name())?;
        games[game.name()] = cases;
        timings[game.name()] = cost;
    }
    ensure!(
        collect_files(&tools.checkout, true)? == sources,
        "Checkout changed during the exercise"
    );
    ensure!(
        dependencies == json!(taktvale_check::locks::dependencies(&tools.checkout)?),
        "Production dependencies changed"
    );
    let count = verified_kits(&timings, kits, batch.as_ref())?;
    if kits {
        for (game, _) in projects(batch.as_ref()) {
            let home = output.join(game.name());
            for row in timings[game.name()].as_array().context("Missing cases")? {
                kits::retained(
                    &home.join(string(&row["case"])?),
                    &row["measurements"]["package"]["result"],
                )?;
            }
        }
    }
    let evidence = revision(&games)?;
    let mut report = json!({"version":1,"scope":mode.to_str(),"games":games,"measurements":timings,"games_sha256":evidence,
        "builds":builds,"host":env::consts::OS,"dependencies":dependencies,
        "checkout_files":sources.len(),"checkout_sha256":revision(&json!(sources))?,"checkout_changed":0,"kits_verified":count});
    if let Some(spec) = &batch {
        // User input must never qualify as the fixed eight-installation reference.
        report["version"] = json!(2);
        let key = revision(&json!(spec))?;
        ensure!(
            hash(&output.join("edits.json"))? == key,
            "Edit request changed"
        );
        report["edits_sha256"] = json!(key);
        report["summary"] = edits::summary(spec, &report, &tools.scratch)?;
    }
    save(&output.join("report.json"), &report)?;
    println!(
        "{}",
        json!({"report":output.join("report.json"),"scope":mode.to_str(),"kits_verified":report["kits_verified"]})
    );
    Ok(())
}
