use super::*;
use anyhow::bail;
use std::collections::BTreeSet;

pub fn bazel(work: &Path) -> Command {
    let mut cmd = Command::new("bazel");
    cmd.current_dir(work).arg("--ignore_all_rc_files");
    cmd
}

pub fn finish(work: &Path, discard: bool) -> Result<()> {
    if discard {
        // The runner creates a unique workspace for each round. Let Bazel
        // locate and synchronously remove its own output base and links.
        let result = bazel(work).args(["clean", "--expunge"]).status();
        if result.as_ref().is_ok_and(|s| s.success()) {
            return Ok(());
        }
        let shutdown = bazel(work).arg("shutdown").status();
        bail!(
            "Bazel cleanup failed in {}: {result:?}. Fallback shutdown: {shutdown:?}",
            work.display()
        );
    }
    ensure!(
        bazel(work).arg("shutdown").status()?.success(),
        "Bazel shutdown failed"
    );
    Ok(())
}

fn query(work: &Path, expr: &str, extra: &[&str]) -> Result<String> {
    let out = bazel(work)
        .args(["query", "--noimplicit_deps", "--notool_deps", expr])
        .args(extra)
        .output()?;
    ensure!(
        out.status.success(),
        "Query failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?)
}

fn check_core(text: &str) -> Result<()> {
    ensure!(
        text.lines().any(|x| x == "//core/timeline:timeline"),
        "Missing timeline"
    );
    let outside: Vec<_> = text
        .lines()
        .filter(|label| {
            !(label.starts_with("//core/") || label.starts_with("@rattle//library/core:"))
        })
        .collect();
    ensure!(outside.is_empty(), "Dependencies outside core: {outside:?}");
    Ok(())
}

pub fn audit(work: &Path, dest: &Path, targets: &[&str]) -> Result<Value> {
    if work.join("core").exists() {
        let graph = query(work, "deps(//core/...)", &[])?;
        fs::write(dest.join("core.txt"), &graph)?;
        check_core(&graph)?;
    }
    let expr = format!(
        "kind(\"^_(library|binary) rule$\", deps(set({})))",
        targets.join(" ")
    );
    let xml = query(work, &expr, &["--output=xml", "--xml:default_values"])?;
    fs::write(dest.join("rules.xml"), &xml)?;
    let mut rules = json!({});
    let mut binaries = BTreeSet::new();
    let doc = roxmltree::Document::parse(&xml)?;
    for rule in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("rule"))
    {
        let name = rule.attribute("name").context("Missing rule name")?;
        let kind = rule.attribute("class").context("Missing class")?;
        if kind == "_binary" {
            binaries.insert(name);
        }
        let field = |key: &str| rule.children().find(|n| n.attribute("name") == Some(key));
        let mut info = json!({"kind":kind,"shims":field("shims").context("Missing shims")?.attribute("value")});
        for key in ["deps", "axioms", "unproved"] {
            let values = field(key)
                .context("Missing list")?
                .children()
                .filter(|n| n.is_element())
                .map(|n| n.attribute("value").context("Missing label"))
                .collect::<Result<Vec<_>>>()?;
            info[key] = json!(values);
        }
        for key in [
            "proved",
            "proves_on_build",
            "o3",
            "whole_program",
            "fallback",
            "baseline",
        ] {
            if let Some(attr) = field(key) {
                info[key] = json!(
                    attr.attribute("value")
                        .context("Missing flag")?
                        .parse::<bool>()?
                );
            }
        }
        ensure!(
            info["proved"] == true
                && info["proves_on_build"] == true
                && info["axioms"] == json!([])
                && info["shims"].is_null()
                && (name.starts_with("@rattle//library/") || info["unproved"] == json!([])),
            "Unexpected proof settings: {name}"
        );
        rules[name] = info;
    }
    ensure!(
        binaries == targets.iter().copied().collect(),
        "Wrong binary set {binaries:?}"
    );
    let edge = |parent: &str, child: &str| -> Result<()> {
        ensure!(
            rules[parent]["deps"]
                .as_array()
                .is_some_and(|d| d.iter().any(|x| x == child)),
            "Missing {parent} -> {child}"
        );
        Ok(())
    };
    if binaries.contains(DUEL) {
        edge(DUEL, "//rules/combat:combat")?;
    }
    if binaries.contains(BALLOTS) {
        edge(BALLOTS, "//rules/consensus:consensus")?;
    }
    if binaries.contains(ROOM) {
        edge(ROOM, "//core/timeline:timeline")?;
        edge(ROOM, "//space2/tiles:tiles")?;
    }
    if binaries.contains(MOVEMENT) {
        for parent in [MOVEMENT, WITNESS] {
            edge(parent, "//games/room/motion:motion")?;
        }
        edge("//games/room/motion:motion", "//space2/sweep:sweep")?;
    }
    if binaries.contains(WORKER) {
        for parent in [WORKER, COMPLETION] {
            edge(parent, "//formats/room_v1/frames:frames")?;
        }
        edge(WORKER, "//formats/room_v1/layout:layout")?;
        edge("//games/room/rules:rules", "//space2/sweep:sweep")?;
    }
    save(&dest.join("dependencies.json"), &rules)?;
    rules
        .as_object_mut()
        .unwrap()
        .retain(|name, _| !name.ends_with(".tests"));
    Ok(rules)
}

pub fn build(work: &Path, jobs: &str, targets: &[&str], log: &Path) -> Result<Option<i32>> {
    let mut cmd = bazel(work);
    cmd.args([
        "build",
        &format!("--jobs={jobs}"),
        "--disk_cache=",
        "--remote_cache=",
    ])
    .args(targets);
    let mut file = fs::File::create(log)?;
    use std::io::Write;
    writeln!(file, "{cmd:?}")?;
    Ok(cmd.stderr(file.try_clone()?).stdout(file).status()?.code())
}

pub fn controls(
    work: &Path,
    dest: &Path,
    jobs: &str,
    targets: &[&str],
) -> Result<Vec<&'static str>> {
    let mut passed = Vec::new();
    if targets.contains(&ROOM) {
        let probe = tempfile::Builder::new()
            .prefix("boundary_")
            .tempdir_in(work.join("core"))?;
        fs::write(
            probe.path().join("BUILD.bazel"),
            "filegroup(name = \"leak\", srcs = [\"//games/room:room_files\"])\n",
        )?;
        let graph = query(work, "deps(//core/...)", &[])?;
        fs::write(dest.join("core-leak.txt"), &graph)?;
        ensure!(
            graph.lines().any(|x| x == "//games/room:room_files"),
            "Leak control did not reach Room"
        );
        ensure!(
            check_core(&graph).is_err_and(|e| e.to_string().contains("//games/room:room_files")),
            "Missing Room dependency diagnostic"
        );
        passed.push("core-leak");
    }
    if targets.contains(&WORKER) {
        let path = work.join("formats/room_v1/frames/specs/Lib.antt");
        let source = fs::read_to_string(&path)?;
        let log = dest.join("lost-prefix.log");
        fs::write(&path, source.replace("traces first.1 next.1", "next.1"))?;
        let result = build(work, jobs, &[WORKER], &log);
        fs::write(&path, source)?;
        let text = fs::read_to_string(&log)?;
        ensure!(
            result? == Some(1)
                && text.contains("split m s (x ∷ xs) b p h")
                && text.contains("the equations do not join"),
            "Missing split proof failure, see {}",
            log.display()
        );
        passed.push("lost-prefix");
        for (case, before, after, proof, diagnostic) in [
            (
                "read-overwrite",
                "fill(bytes.split_at_mut(n)",
                "fill(bytes.split_at_mut(0)",
                "Lib.antt",
                "split_at_mut.ensures.front",
            ),
            (
                "write-duplicate",
                "send(bytes.split_at(n)",
                "send(bytes.split_at(0)",
                "Lib.antt",
                "k.split_at.ensures.rest",
            ),
            (
                "swapped-id",
                "status, count, h.8",
                "status, count, (h.8.1, h.8.0)",
                "Lib.antt",
                "k.prefix-head.ensures.exact",
            ),
            (
                "weak-exit",
                "specs.Clean (specs.all_calls io.log)",
                "specs.Ready (specs.all_calls io.log)",
                "Guarantee.antt",
                "worker_claim = refl",
            ),
        ] {
            let path = work.join("bin/worker/src/main.rt");
            let source = fs::read_to_string(&path)?;
            ensure!(source.matches(before).count() == 1, "Cannot apply {case}");
            let log = dest.join(format!("{case}.log"));
            fs::write(&path, source.replace(before, after))?;
            let result = build(work, jobs, &[WORKER], &log);
            fs::write(&path, source)?;
            let text = fs::read_to_string(&log)?;
            ensure!(
                result? == Some(1)
                    && text.contains("error:")
                    && text.contains(&format!("--> bin/worker/proofs/{proof}:"))
                    && text.contains(diagnostic),
                "Unexpected diagnostic for {case}, see {}",
                log.display()
            );
            passed.push(case);
        }
    }
    if targets.contains(&BALLOTS) {
        let path = work.join("rules/consensus/specs/Lib.antt");
        let source = fs::read_to_string(&path)?;
        for (case, before, after, proof, diagnostic) in [
            (
                "pool-half",
                "size voters w < size replies w + size replies w",
                "size voters w ≤ size replies w + size replies w",
                "Quorums",
                "inl fits ↦ absurd omega",
            ),
            (
                "pool-outsider",
                "replies i ≤ voters i",
                "replies i ≤ replies i",
                "Quorums",
                "account w voters p q left right",
            ),
            (
                "pool-free-adoption",
                "entry n ≡ entry (reports best)",
                "entry n ≡ entry n",
                "Membership",
                "proposal.8 pos ∙ inherit",
            ),
            (
                "pool-free-request",
                "entry n ≡ request n",
                "entry n ≡ entry n",
                "Membership",
                "proposal.9 none",
            ),
            (
                "pool-wrong-roster",
                "Decision w (roster change seed r i) log a2",
                "Decision w seed log a2",
                "Reconfigure",
                "sym before.1",
            ),
            (
                "duplicate-voter",
                "second ab = b",
                "second ab = a",
                "Agreement",
                "meet P Q ab bc",
            ),
            (
                "forgotten-promise",
                "Legal h × promised h < n",
                "Legal h × 0 < n",
                "History",
                "ceiling (prepare h n)",
            ),
            (
                "free-adoption",
                "value n ≡ value (max x y)",
                "value n ≡ value n",
                "Agreement",
                "proposal.6 pos ∙ inherit",
            ),
            (
                "unconstrained-request",
                "value n ≡ fresh n",
                "value n ≡ value n",
                "Agreement",
                "proposal.5 none",
            ),
            (
                "unwitnessed-entry",
                "r i ≡ value y",
                "r i ≡ r i",
                "Prefix",
                "slot.8 ∙ same ∙ sym slot.9",
            ),
        ] {
            ensure!(source.matches(before).count() == 1, "Cannot apply {case}");
            let log = dest.join(format!("{case}.log"));
            fs::write(&path, source.replace(before, after))?;
            let result = build(work, jobs, &[BALLOTS], &log);
            fs::write(&path, &source)?;
            let text = fs::read_to_string(&log)?;
            ensure!(
                result? == Some(1)
                    && text.contains("error:")
                    && text.contains(&format!("--> rules/consensus/proofs/{proof}.antt:"))
                    && text.contains(diagnostic),
                "Unexpected diagnostic for {case}, see {}",
                log.display()
            );
            passed.push(case);
        }
    }
    for &(target, case, path, before, after, function, clause) in EDITS {
        if !targets.contains(&target) {
            continue;
        }
        let path = work.join(path);
        let source = fs::read_to_string(&path)?;
        ensure!(source.matches(before).count() == 1, "Cannot apply {case}");
        let log = dest.join(format!("{case}.log"));
        fs::write(&path, source.replace(before, after))?;
        // Both the worker and respond consume the exact step contract. Build the
        // library directly so parallel scheduling cannot hide respond's diagnostic.
        let check = if case == "weak-step" {
            "//formats/room_v1/frames:frames"
        } else {
            target
        };
        let result = build(work, jobs, &[check], &log);
        fs::write(&path, source)?;
        let text = fs::read_to_string(&log)?;
        if result? != Some(1)
            || !text.contains(&format!("error: `{function}` has goals"))
            || !text.contains(&format!("clause-{clause},"))
            || (case == "overlap" && !text.contains("clause-path,"))
        {
            bail!("Unexpected diagnostic for {case}, see {}", log.display());
        }
        println!("Rejected {case} at {function}/{clause}");
        passed.push(case);
    }
    Ok(passed)
}

type Edit = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
);
const RULES: &str = "games/room/rules/src/lib.rt";
const FRAMES: &str = "formats/room_v1/frames/src/lib.rt";
const CODEC: &str = "formats/room_v1/codec/src/lib.rt";
const SWEEP: &str = "space2/sweep/src/lib.rt";
const EDITS: &[Edit] = &[
    (
        BALLOTS,
        "pool-order",
        "rules/consensus/src/lib.rt",
        "y.1 < x.1",
        "y.1 > x.1",
        "outranks",
        "order",
    ),
    (
        BALLOTS,
        "pool-threshold",
        "rules/consensus/src/lib.rt",
        "replies > eligible - replies",
        "replies >= eligible - replies",
        "quorum",
        "majority",
    ),
    (
        BALLOTS,
        "ballot-adoption",
        "rules/consensus/src/lib.rt",
        "if newer(x, y) { x } else { y }",
        "if newer(x, y) { y } else { x }",
        "highest",
        "selected",
    ),
    (
        BALLOTS,
        "ballot-order",
        "rules/consensus/src/lib.rt",
        "x.1 > y.1",
        "x.1 < y.1",
        "newer",
        "order",
    ),
    (
        DUEL,
        "repeat-hit",
        "rules/combat/src/lib.rt",
        "!seen &&",
        "true &&",
        "contact",
        "unique",
    ),
    (
        DUEL,
        "short-dodge",
        "rules/combat/src/lib.rt",
        "|| p.2 || key == 2",
        "|| key == 2",
        "incoming",
        "immune",
    ),
    (
        WORKER,
        "batch-budget",
        FRAMES,
        "4294967295 - h.7 as u32",
        "4294967295 - 1",
        "status",
        "end",
    ),
    (
        WORKER,
        "batch-padding",
        FRAMES,
        "!padding(pad)",
        "false",
        "status",
        "invalid",
    ),
    (
        MOTION,
        "false-postcondition",
        "tests/axis_bounds/src/main.rt",
        "ensures legal",
        "ensures impossible { result ≡ pos 0 }\n    ensures legal",
        "horizontal",
        "impossible",
    ),
    (
        MOTION,
        "broken-implementation",
        "tests/axis_bounds/src/main.rt",
        "x + 512",
        "x + 511",
        "horizontal",
        "exact",
    ),
    (
        ROOM,
        "overlap",
        "games/room/src/main.rt",
        "y <= 6144",
        "y <= 6145",
        "horizontal",
        "legal",
    ),
    (
        MOVEMENT,
        "wall",
        SWEEP,
        "cell * 4096 - 2048",
        "cell * 4096 - 2047",
        "axis",
        "exact",
    ),
    (
        MOVEMENT,
        "axis-order",
        SWEEP,
        "true, y, u, keys",
        "true, y, x, keys",
        "jump",
        "exact",
    ),
    (
        MOVEMENT,
        "player-input",
        "games/room/motion/src/lib.rt",
        "by, input / 16",
        "by, input % 16",
        "pair",
        "second",
    ),
    (
        WORKER,
        "switch",
        RULES,
        "!occupied(m, s.1, s.2, 2)",
        "!occupied(m, s.1, s.2, 3)",
        "resolve",
        "exact",
    ),
    (
        WORKER,
        "weak-step",
        RULES,
        "result ≡ specs.step m.now s keys",
        "result.1 ≤ 2",
        "respond",
        "success",
    ),
    (
        WORKER,
        "encoder",
        CODEC,
        "x / 65536 % 256",
        "x / 256 % 256",
        "pack",
        "inverse",
    ),
    (
        WORKER,
        "decoder",
        CODEC,
        "65536 * b.2",
        "256 * b.2",
        "unpack",
        "inverse",
    ),
    (
        WORKER,
        "padding",
        FRAMES,
        "zeroed(&r.3)",
        "true",
        "accept",
        "sound",
    ),
    (
        WORKER,
        "layout",
        "formats/room_v1/layout/src/lib.rt",
        "s[20], s[21]",
        "s[21], s[20]",
        "raw",
        "inverse",
    ),
    (
        WORKER,
        "end",
        FRAMES,
        "q.1.0 == 4294967295",
        "q.1.0 == 4294967294",
        "respond",
        "end",
    ),
];

#[test]
fn core_rejects_room() {
    for outside in [
        "//games/room:BUILD.bazel\n//games/room:room_files",
        "//games/room:room_files\n//games/room:BUILD.bazel",
    ] {
        let error = check_core(&format!("//core/timeline:timeline\n{outside}")).unwrap_err();
        for label in outside.lines() {
            assert!(error.to_string().contains(label));
        }
    }
    check_core("//core/timeline:timeline\n@rattle//library/core:core").unwrap();
}

#[test]
fn historical_evidence() -> Result<()> {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
    let mut toolchain = None;
    for (report, field, targets) in [
        ("probes", "matching_sha256", &["cat", "echo", "motion"][..]),
        ("contact", "sha256", &["cat", "echo", "room"][..]),
        ("movement", "sha256", &["movement", "witness"][..]),
    ] {
        let data: Value =
            serde_json::from_slice(&fs::read(docs.join(format!("{report}-results.json")))?)?;
        let current = (
            data["revision"]
                .as_str()
                .context("Missing revision")?
                .to_owned(),
            data["compiler_sha256"]
                .as_str()
                .context("Missing compiler hash")?
                .to_owned(),
        );
        if let Some(previous) = toolchain.replace(current.clone()) {
            ensure!(previous == current, "Toolchain mismatch: {report}");
        }
        let hashes = &data[field];
        for &target in targets {
            for suffix in ["", ".theorem", ".verdict"] {
                let value = hashes[format!("{target}{suffix}")]
                    .as_str()
                    .context("Missing artifact hash")?;
                ensure!(
                    value.len() == 64
                        && value
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                    "Invalid hash: {target}{suffix}"
                );
            }
            ensure!(
                hashes[target] == hashes[format!("{target}.verdict")],
                "Verdict mismatch: {target}"
            );
        }
        if report == "contact" {
            let text =
                serde_json::from_value::<Vec<String>>(data["core_labels"].clone())?.join("\n");
            check_core(&text)?;
            ensure!(
                check_core(&format!("{text}\n//games/room:room")).is_err(),
                "Dependency control failed"
            );
        }
    }
    Ok(())
}
