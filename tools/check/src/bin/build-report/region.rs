//! Reconstruct the shipped source predicate without linking the auditor to action.
use super::{capture::Capture, *};
#[cfg(test)]
mod tests;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Legacy {
    pub source: String,
    ordered_inputs: Vec<String>,
    compiler_inputs_outside_hash: Names,
    hashed_outside_compiler: Names,
}

fn ordered(root: &Path) -> Result<(String, Vec<String>)> {
    let dir = root.join("action");
    let script = fs::read_to_string(dir.join("build.rs"))?;
    let (_, rest) = script
        .split_once("for path in [")
        .context("Review action build recipe")?;
    let (list, _) = rest
        .split_once("] {")
        .context("Review action input order")?;
    let mut paths = Vec::new();
    let mut hash = Sha256::new();
    for line in list.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let path: String = serde_json::from_str(line.trim_end_matches(','))?;
        let name = relative(root, &dir.join(path))?;
        let bytes = read(&file(root, &name)?)?;
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
        paths.push(name);
    }
    ensure!(
        !paths.is_empty() && paths.len() == paths.iter().collect::<BTreeSet<_>>().len(),
        "Empty or repeated action identity inputs"
    );
    Ok((format!("{:x}", hash.finalize()), paths))
}

pub fn legacy(root: &Path, capture: &Capture, env: &Value, watched: &[String]) -> Result<Legacy> {
    let (source, ordered_inputs) = ordered(root)?;
    ensure!(
        watched == ordered_inputs,
        "The emitted action watch list differs from the build recipe"
    );
    for (key, value) in [
        ("ACTION_SOURCE", source.as_str()),
        ("ACTION_PROFILE", &capture.profile),
        ("ACTION_TARGET", &capture.target),
        (
            "ACTION_RUSTC",
            capture.compiler.lines().next().context("compiler")?,
        ),
    ] {
        ensure!(
            env.as_array()
                .context("Missing action build environment")?
                .iter()
                .any(|v| v[0] == key && v[1] == value),
            "Cargo emitted a different {key}"
        );
    }
    let mut compiled = capture.bin_inputs.clone();
    for name in ["action", "physics/compound"] {
        compiled.extend(
            capture
                .compiled
                .get(name)
                .context("Missing compiled library")?
                .iter()
                .cloned(),
        );
    }
    for inputs in capture.script_inputs.values() {
        compiled.extend(inputs.iter().cloned());
    }
    let listed: Names = ordered_inputs.iter().cloned().collect();
    Ok(Legacy {
        source,
        ordered_inputs,
        compiler_inputs_outside_hash: compiled.difference(&listed).cloned().collect(),
        hashed_outside_compiler: listed.difference(&compiled).cloned().collect(),
    })
}

#[derive(Default, Serialize)]
struct Profile {
    rules: Files,
    content: Files,
    wire: Files,
    storage: Files,
    build: Files,
    tools: Files,
    unknown: Names,
}

fn profile(c: &Capture) -> Profile {
    let mut p = Profile::default();
    for (path, hash) in &c.inputs {
        // Only reviewed, unlinked tools can differ. A newly shared module
        // falls back to the stricter side even if its name looks like tooling.
        let linked = c.bin_inputs.contains(path)
            || c.compiled
                .values()
                .chain(c.script_inputs.values())
                .any(|set| set.contains(path));
        let target = if path.ends_with("/Cargo.toml")
            || path.ends_with("/Cargo.lock")
            || path.ends_with("/build.rs")
            || path == "toolchain.lock"
        {
            &mut p.build
        } else if !linked
            && (matches!(
                path.as_str(),
                "action/src/mcp.rs" | "action/src/artifact.rs"
            ) || path == "action/src/mcp/message.rs")
        {
            &mut p.tools
        } else if path.starts_with("action/src/frontier/world/handoff/quorum/replica")
            || path.contains("/store/")
            || path.ends_with("/store.rs")
            || path.ends_with("/journal.rs")
            || path.ends_with("/record.rs")
            || path.ends_with("/save.rs")
            || path.ends_with("/publication.rs")
        {
            &mut p.storage
        } else if path.starts_with("action/src/frontier/world/handoff/quorum")
            || path.starts_with("action/src/bin/party/")
            || path.starts_with("action/src/crossing/lobby")
            || path.starts_with("action/src/party")
            || path.starts_with("action/src/wire")
            || matches!(path.as_str(), SCHEMA | GENERATOR)
            || path == "action/src/bin/taktvale-party.rs"
        {
            &mut p.wire
        } else if path.starts_with("action/examples/") || path.ends_with(".physics.json") {
            &mut p.content
        } else if path.starts_with("action/") || path.starts_with("physics/compound/") {
            &mut p.rules
        } else {
            p.unknown.insert(path.clone());
            continue;
        };
        target.insert(path.clone(), hash.clone());
    }
    for (path, hash) in &c.generated {
        if path == "action/bellback.tvcp" {
            p.content.insert(path.clone(), hash.clone());
        } else if path == FRAMES {
            p.wire.insert(path.clone(), hash.clone());
        } else {
            p.unknown.insert(path.clone());
        }
    }
    p
}

fn changed(a: &Files, b: &Files) -> Names {
    a.keys()
        .chain(b.keys())
        .filter(|k| a.get(*k) != b.get(*k))
        .cloned()
        .collect()
}

pub fn identities(c: &Capture) -> Result<Value> {
    fn id(label: &str, value: impl Serialize) -> Result<String> {
        Ok(digest(&serde_json::to_vec(&(
            "taktvale-build-review-v1",
            label,
            value,
        ))?))
    }
    let mut ids = json!({
        "build": id("build", (&c.product, &c.target, &c.compiler, &c.cargo, &c.profile, &c.flags,
            &c.features, &c.packages, &c.inputs, &c.generated, &c.sdk, &c.binary))?,
        "binary": c.binary,
        "source": c.action.as_ref().map(|a| &a.source),
        "package": c.kit.as_ref().map(|kit| id("package",&kit["files"])).transpose()?,
    });
    if c.product == "taktvale-party" {
        let p = profile(c);
        ids["portable"] = id("portable", (&p.rules, &p.content))?.into();
        ids["wire"] = id("wire", &p.wire)?.into();
        ids["storage"] = id("storage", &p.storage)?.into();
    }
    if c.inputs.keys().any(|p| p.starts_with("viewer/")) {
        let client = |path: &str| {
            path.starts_with("viewer/")
                || path.starts_with("tools/forest-shaders/")
                || path.starts_with("rhi/")
        };
        let sources: Files = c
            .inputs
            .iter()
            .filter(|(n, _)| client(n))
            .map(|(n, h)| (n.clone(), h.clone()))
            .collect();
        // Generated Rust includes per-build directory names. Use the checked
        // shader records and client rigs for a path-independent comparison.
        let cooked: Files = c
            .generated
            .iter()
            .filter(|(n, _)| n.starts_with("viewer/"))
            .map(|(n, h)| (n.clone(), h.clone()))
            .collect();
        let views: Files = c
            .kit
            .as_ref()
            .and_then(|k| k["files"].as_object())
            .into_iter()
            .flatten()
            .filter(|(name, _)| {
                name.ends_with(".tvv")
                    || matches!(
                        name.as_str(),
                        "scene.json"
                            | "Source/scene.json"
                            | "Source/kiln-scene.json"
                            | "Source/quay.json"
                            | "trail.json"
                            | "dusk.json"
                            | "guardian.json"
                            | "fighters.json"
                            | "river-bank.json"
                            | "field-trip.json"
                            | "three-moments.json"
                            | "display.json"
                            | "fire.json"
                            | "fir-creek.tvfc"
                            | "fir-creek.tvf"
                    )
            })
            .map(|(n, h)| {
                Ok((
                    n.clone(),
                    h.as_str().context("Invalid packaged input")?.into(),
                ))
            })
            .collect::<Result<_>>()?;
        ids["presentation"] =
            id("presentation", (sources, cooked, &c.shaders, &c.sdk, views))?.into();
    }
    Ok(ids)
}

const REQUIRED: &[&str] = &[
    "action/src/bin/taktvale-party.rs",
    "action/src/lib.rs",
    "action/src/hunt/bellback.physics.json",
    "action/src/space3.rs",
    "action/src/frontier/world/handoff/quorum/network.rs",
    "action/src/frontier/world/handoff/quorum/route.rs",
    "action/src/frontier/journal.rs",
    "action/src/frontier/world/record.rs",
    "physics/compound/src/lib.rs",
    "action/Cargo.lock",
    "action/Cargo.toml",
    "action/build.rs",
    "toolchain.lock",
];

pub const SCHEMA: &str = "action/src/schema/frames.json";
pub const GENERATOR: &str = "action/src/schema/generate.rs";
pub const FRAMES: &str = "action/frames.rs";

// Captures predating the first schema have none of these entries.
pub fn uses_frames(c: &Capture) -> bool {
    c.inputs.contains_key(SCHEMA)
        || c.inputs.contains_key(GENERATOR)
        || c.generated.contains_key(FRAMES)
}

pub fn reliable(c: &Capture) -> bool {
    REQUIRED.iter().all(|p| c.inputs.contains_key(*p))
        && c.generated.contains_key("action/bellback.tvcp")
        && (!uses_frames(c)
            || (c.generated.contains_key(FRAMES)
                && [SCHEMA, GENERATOR].iter().all(|&path| {
                    c.watched
                        .get("action")
                        .is_some_and(|set| set.contains(path))
                        && c.script_inputs
                            .get("action")
                            .is_some_and(|set| set.contains(path))
                })))
        && c.sdk.is_empty()
        && c.shaders.is_empty()
        && c.action.as_ref().is_some_and(|legacy| {
            legacy.source.len() == 64
                && legacy.source.bytes().all(|b| b.is_ascii_hexdigit())
                && !legacy.ordered_inputs.is_empty()
                && legacy
                    .ordered_inputs
                    .iter()
                    .all(|k| c.inputs.contains_key(k))
        })
        && c.bin_inputs.contains("action/src/bin/taktvale-party.rs")
        && c.compiled
            .get("action")
            .is_some_and(|files| files.contains("action/src/lib.rs"))
        && c.compiled
            .get("physics/compound")
            .is_some_and(|files| files.contains("physics/compound/src/lib.rs"))
        && c.script_inputs
            .get("action")
            .is_some_and(|files| files.contains("action/build.rs"))
        && c.action.as_ref().is_some_and(|legacy| {
            c.watched.get("action") == Some(&legacy.ordered_inputs.iter().cloned().collect())
        })
        && c.bin_inputs
            .iter()
            .chain(c.compiled.values().flatten())
            .chain(c.script_inputs.values().flatten())
            .all(|name| c.inputs.contains_key(name))
        && !c.packages.is_empty()
        && !c.cargo.is_empty()
        && !c.flags.is_empty()
        && !c.profile.is_empty()
        && !c.binary.is_empty()
        && !c.compiler.is_empty()
        && !c.target.is_empty()
}

pub fn compare(a: Capture, b: Capture) -> Result<Value> {
    ensure!(
        a.product == "taktvale-party" && b.product == a.product,
        "Expected two regional party captures"
    );
    let left = a.action.as_ref().context("No A identity")?;
    let right = b.action.as_ref().context("No B identity")?;
    let old = left.source == right.source;
    let (x, y) = (profile(&a), profile(&b));
    let mut differences = BTreeMap::new();
    for (label, one, two) in [
        ("rules", &x.rules, &y.rules),
        ("common_content", &x.content, &y.content),
        ("wire", &x.wire, &y.wire),
        ("storage", &x.storage, &y.storage),
    ] {
        differences.insert(label, changed(one, two));
    }
    let mut gaps = vec![];
    for (different, label) in [
        (!reliable(&a) || !reliable(&b), "incomplete_inputs"),
        (
            !x.unknown.is_empty() || !y.unknown.is_empty(),
            "unclassified_inputs",
        ),
        (a.compiler != b.compiler || a.cargo != b.cargo, "toolchain"),
        (a.target != b.target, "host"),
        (a.profile != b.profile || a.flags != b.flags, "options"),
        (
            a.features != b.features || a.packages != b.packages,
            "feature_or_dependency",
        ),
        (x.build != y.build, "build_inputs"),
        (
            a.binary != b.binary
                && a.inputs == b.inputs
                && a.generated == b.generated
                && a.target == b.target
                && a.flags == b.flags
                && a.features == b.features
                && a.packages == b.packages
                && a.compiler == b.compiler
                && a.cargo == b.cargo
                && a.profile == b.profile,
            "unexplained_binary_change",
        ),
    ] {
        if different {
            gaps.push(label);
        }
    }
    let mismatch = differences.values().any(|set| !set.is_empty());
    let candidate = if !gaps.is_empty() {
        "unknown"
    } else if mismatch {
        "mismatch"
    } else {
        "match"
    };
    let follow_up = match (old, candidate) {
        (true, "mismatch") => "investigate_uncovered_input",
        (false, "match") => "replay_offline_only",
        (true, "match") => "verify_replay",
        (false, "mismatch") => "keep_separate",
        _ => "collect_evidence",
    };
    Ok(
        json!({"format":1,"advisory_only":true,"can_authorize":false,
        "legacy_source_equal":old,"candidate":candidate,"follow_up":follow_up,
        "a":identities(&a)?,"b":identities(&b)?,
        "differences":differences,"build_changes":changed(&x.build,&y.build),
        "tool_changes":changed(&x.tools,&y.tools),"evidence_gaps":gaps,
        "unclassified":[x.unknown,y.unknown]}),
    )
}
