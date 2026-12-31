mod accept;
mod audit;
mod combat;
mod io;
mod movement;
mod room;
mod toolchain;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command, time::Instant};
use taktvale_check::locks;

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

const CAT: &str = "@rattle//tests/programs/cat:cat";
const ECHO: &str = "//tests/pipe_echo:echo";
const MOTION: &str = "//tests/axis_bounds:motion";
const ROOM: &str = "//games/room:room";
const MOVEMENT: &str = "//tests/movement:movement";
const WITNESS: &str = "//tests/witness:witness";
const WORKER: &str = "//bin/worker:worker";
const DUEL: &str = "//tests/combat:duel";
const COMPLETION: &str = "//tests/completion:completion";
type Hashes = BTreeMap<String, String>;

fn hash(path: &Path) -> Result<String> {
    Ok(digest(
        &fs::read(path).with_context(|| path.display().to_string())?,
    ))
}
fn save(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, serde_json::to_string_pretty(value)? + "\n")?;
    Ok(())
}

fn snapshot(base: &Path, relative: &Path, out: &Path, hashes: &mut Hashes) -> Result<()> {
    let path = base.join(relative);
    let meta = fs::symlink_metadata(&path)?;
    if meta.is_dir() {
        fs::create_dir_all(out.join(relative))?;
        for item in fs::read_dir(&path)? {
            let name = item?.file_name();
            if name != "__pycache__" && name != "target" {
                snapshot(base, &relative.join(name), out, hashes)?;
            }
        }
    } else {
        ensure!(meta.is_file(), "Unexpected input: {}", path.display());
        let to = out.join(relative);
        fs::create_dir_all(to.parent().unwrap())?;
        fs::copy(path, &to)?;
        hashes.insert(
            relative.to_str().context("Invalid path")?.to_owned(),
            hash(&to)?,
        );
    }
    Ok(())
}

fn specialize(rattle: &Path, echo: &Path) -> Result<()> {
    for dir in ["src", "specs", "proofs"] {
        fs::create_dir_all(echo.join(dir))?;
        for item in fs::read_dir(rattle.join("tests/programs/cat").join(dir))? {
            let file = item?.path();
            let prefix = match file.extension().and_then(|s| s.to_str()) {
                Some("rt") => "//",
                Some("antt") => "--",
                _ => anyhow::bail!("Unknown template file {}", file.display()),
            };
            let text = fs::read_to_string(&file)?
                .replace("Rattle.cat.", "Rattle.echo.")
                .replace("4096", "1")
                .replace("length-replicate 1 0", "refl");
            fs::write(
                echo.join(dir).join(file.file_name().unwrap()),
                format!("{prefix} Adapted for a one-byte echo buffer and the echo crate.\n{text}"),
            )?;
        }
    }
    for name in ["LICENSE", "NOTICE"] {
        fs::copy(rattle.join(name), echo.join(name))?;
    }
    Ok(())
}

fn stage(work: &Path, root: &Path, rattle: &Path, targets: &[&str]) -> Result<Hashes> {
    fs::create_dir(work)?;
    let mut inputs = BTreeMap::new();
    for path in [
        "tools/check",
        "host/history",
        "host/room",
        "tools/phase1.sh",
        "tools/check.sh",
        "tools/contact.sh",
        "tools/movement.sh",
        "tools/room.sh",
        "toolchain.lock",
    ] {
        snapshot(root, Path::new(path), work, &mut inputs)?;
    }
    if targets.contains(&DUEL) {
        for path in ["action", "physics/compound", "rules/combat", "tests/combat"] {
            snapshot(root, Path::new(path), work, &mut inputs)?;
        }
    }
    if targets.contains(&ECHO) {
        snapshot(root, Path::new("tests/pipe_echo"), work, &mut inputs)?;
        specialize(rattle, &work.join("tests/pipe_echo"))?;
    }
    if targets.contains(&MOTION) {
        snapshot(root, Path::new("tests/axis_bounds"), work, &mut inputs)?;
    }
    if targets
        .iter()
        .any(|t| matches!(*t, ROOM | MOVEMENT | WORKER))
    {
        for path in ["core", "space2", "games"] {
            snapshot(root, Path::new(path), work, &mut inputs)?;
        }
    }
    if targets.contains(&MOVEMENT) {
        for path in ["tests/movement", "tests/witness"] {
            snapshot(root, Path::new(path), work, &mut inputs)?;
        }
    }
    if targets.contains(&WORKER) {
        for path in ["bin/worker", "formats/room_v1", "tests/completion"] {
            snapshot(root, Path::new(path), work, &mut inputs)?;
        }
    }
    fs::copy(rattle.join(".bazelversion"), work.join(".bazelversion"))?;
    fs::write(
        work.join("MODULE.bazel"),
        format!(
            "module(name = \"taktvale\")\nbazel_dep(name = \"rattle\")\nlocal_path_override(module_name = \"rattle\", path = {})\n",
            serde_json::to_string(rattle)?
        ),
    )?;
    Ok(inputs)
}

fn archive(work: &Path, dest: &Path, targets: &[&str]) -> Result<Hashes> {
    let mut hashes = Hashes::new();
    let bin = work.join("bazel-bin");
    for target in targets {
        let (pkg, name) = target.split_once(':').context("Target missing name")?;
        let src = if *target == CAT {
            let mut paths = Vec::new();
            for item in fs::read_dir(bin.join("external"))? {
                let path = item?.path().join("tests/programs/cat/cat");
                if path.is_file() {
                    paths.push(path);
                }
            }
            ensure!(paths.len() == 1, "Expected one cat executable");
            paths.pop().unwrap()
        } else {
            bin.join(pkg.trim_start_matches("//")).join(name)
        };
        ensure!(
            !src.with_extension("verdict.axioms").try_exists()?,
            "Unexpected axioms for {name}"
        );
        for ext in ["", "theorem", "verdict"] {
            let file = src.with_extension(ext);
            let target = dest.join(file.file_name().unwrap());
            ensure!(
                fs::copy(&file, &target)? > 0,
                "Empty artifact: {}",
                file.display()
            );
            hashes.insert(
                target.file_name().unwrap().to_str().unwrap().to_owned(),
                hash(&target)?,
            );
        }
        ensure!(
            hashes[name] == hashes[&format!("{name}.verdict")],
            "Verdict mismatch: {name}"
        );
    }
    Ok(hashes)
}

fn exercise(dir: &Path, targets: &[&str]) -> Result<Value> {
    let mut tests = json!({});
    if targets.contains(&MOTION) {
        tests["probes"] = io::probes(dir)?;
    }
    if targets.contains(&ROOM) {
        io::expect(&dir.join("room"), &[], 0, &[])?;
        for name in ["cat", "echo"] {
            tests["pipes"][name] = io::pipes(&dir.join(name), true)?;
        }
    }
    if targets.contains(&MOVEMENT) {
        io::expect(&dir.join("witness"), &[], 0, &[])?;
        tests["movement"] = movement::check(&dir.join("movement"))?;
    }
    if targets.contains(&WORKER) {
        io::expect(&dir.join("completion"), &[], 0, &[])?;
        tests["room"] = room::check(&dir.join("worker"))?;
    }
    if targets.contains(&DUEL) {
        tests["combat"] = combat::check(dir)?;
    }
    Ok(tests)
}

fn discard_build(suite: &str, passed: bool, keep: bool) -> bool {
    passed && suite != "ci" && !keep
}

#[test]
fn only_successful_local_rounds_discard_builds() {
    assert!(discard_build("combat", true, false));
    assert!(discard_build("all", true, false));
    assert!(!discard_build("ci", true, false));
    assert!(!discard_build("combat", false, false));
    assert!(!discard_build("combat", true, true));
}

fn run(suite: &str, root: &Path, rattle: &Path, jobs: &str, bundle: Option<&Path>) -> Result<()> {
    if suite == "ci" {
        locks::ci(root)?;
    }
    let targets: &[&str] = match suite {
        "probes" => &[CAT, ECHO, MOTION],
        "contact" => &[CAT, ECHO, ROOM],
        "movement" => &[MOVEMENT, WITNESS],
        "combat" => &[DUEL],
        "room" => &[WORKER, COMPLETION],
        "all" | "ci" | "fast" => &[
            CAT, ECHO, MOTION, ROOM, MOVEMENT, WITNESS, WORKER, COMPLETION, DUEL,
        ],
        _ => {
            anyhow::bail!("Expected probes, contact, movement, room, combat, all, fast or ci")
        }
    };
    let rounds = if matches!(suite, "probes" | "all") {
        2
    } else {
        1
    };
    let rev = rattle.parent().context("Missing revision")?;
    let dest = tempfile::Builder::new()
        .prefix(&format!("{suite}-"))
        .tempdir_in(rev.parent().context("Missing evidence root")?)?;
    let mut toolchain = toolchain::prepare(suite, root, rattle, dest.path(), bundle)?;
    let dest = dest.keep();
    // Preserve the same inputs as the workspace even if staging or final checks fail.
    toolchain.retain(true);
    println!("Evidence: {}", dest.display());
    let rattle = toolchain.rattle.clone();
    let build = audit::Build {
        jobs,
        checked: bundle.is_some(),
    };
    let compiler = rattle.join("build/rattle");
    let keep = std::env::var_os("TAKTVALE_KEEP_PROOF_BUILD").is_some();
    let mut report = json!({"revision":rev.file_name().unwrap().to_str(),"compiler_sha256":hash(&compiler)?,
        "suite":suite,"proofs":toolchain.evidence,"runner_sha256":hash(&std::env::current_exe()?)?,"runs":[]});
    for i in 1..=rounds {
        let dir = if rounds == 1 {
            dest.clone()
        } else {
            dest.join(format!("run-{i}"))
        };
        fs::create_dir_all(&dir)?;
        let work = dir.join("workspace");
        let inputs = stage(&work, root, &rattle, targets)?;
        let result = (|| -> Result<()> {
            let rules = audit::audit(&work, &dir, targets)?;
            let log = dir.join("build.log");
            println!("Build {i}/{rounds}: {}", log.display());
            let start = Instant::now();
            ensure!(
                audit::build(&work, build, targets, &log)? == Some(0),
                "Build failed. See {}",
                log.display()
            );
            let elapsed = start.elapsed().as_secs_f64();
            let hashes = archive(&work, &dir, targets)?;
            for (key, v) in [
                ("sha256", json!(hashes)),
                ("input_sha256", json!(inputs)),
                ("rules", rules),
            ] {
                ensure!(
                    i == 1 || report[key] == v,
                    "Independent builds differ: {key}"
                );
                report[key] = v;
            }
            let tests = exercise(&dir, targets)?;
            println!("Build {i} checks: {tests}");
            report["runs"]
                .as_array_mut()
                .unwrap()
                .push(json!({"build_seconds":elapsed,"tests":tests}));
            if i == rounds {
                report["negative_controls"] = json!(audit::controls(&work, &dir, build, targets)?);
            }
            for (path, want) in &inputs {
                ensure!(
                    hash(&root.join(path))? == *want && hash(&work.join(path))? == *want,
                    "Changed input: {path}"
                );
            }
            Ok(())
        })();
        let discard = discard_build(suite, result.is_ok(), keep);
        let finish = audit::finish(&work, discard);
        if let Err(e) = result {
            if let Err(failure) = finish {
                eprintln!(
                    "Could not shut down Bazel in {}: {failure:#}",
                    work.display()
                );
            }
            return Err(e);
        }
        finish?;
        if discard && targets.contains(&DUEL) {
            fs::remove_dir_all(dir.join("action-target"))?;
        }
    }
    ensure!(
        report["compiler_sha256"] == hash(&compiler)?,
        "Compiler changed"
    );
    save(&dest.join("passed.json"), &report)?;
    if discard_build(suite, true, keep) {
        toolchain.retain(false);
    }
    println!("{suite} passed");
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [what, root] if what == "locks" => locks::check(Path::new(root), false),
        [what, root, flag] if what == "locks" && flag == "--frozen" => {
            locks::check(Path::new(root), true)
        }
        [what, worker] if what == "accept" => accept::run(Path::new(worker)),
        [what, worker] if what == "test-worker" => {
            println!("{}", room::check(Path::new(worker))?);
            Ok(())
        }
        [what, worker, log, edits @ ..] if what == "replay" => {
            room::replay::play(Path::new(worker), Path::new(log), edits)
        }
        [what, worker] if what == "demo" => room::demo(Path::new(worker)),
        [suite, root, rattle, jobs] => run(suite, Path::new(root), Path::new(rattle), jobs, None),
        [suite, root, rattle, jobs, flag, archive] if flag == "--checked-bundle" => run(
            suite,
            Path::new(root),
            Path::new(rattle),
            jobs,
            Some(Path::new(archive)),
        ),
        _ => anyhow::bail!(
            "Use tools/check.sh <locks [--frozen]|probes|contact|movement|room|combat|all|fast [BUNDLE]|accept WORKER|demo WORKER|test-worker WORKER|replay WORKER LOG [TICK=HEX ...]>"
        ),
    }
}
