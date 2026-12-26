use super::*;

fn example() -> Capture {
    let mut c = Capture {
        product: "taktvale-party".into(),
        target: "x86_64-pc-windows-msvc".into(),
        profile: "release".into(),
        cargo: "cargo".into(),
        compiler: "rustc".into(),
        flags: "-Ctarget-cpu=x86-64".into(),
        packages: vec![json!({"target":"taktvale-party"})],
        binary: digest(b"A"),
        ..Default::default()
    };
    let mut legacy = Legacy {
        source: digest(b"source A"),
        ..Default::default()
    };
    for &path in REQUIRED {
        c.inputs.insert(path.into(), digest(path.as_bytes()));
        legacy.ordered_inputs.push(path.into());
        match path {
            "action/src/bin/taktvale-party.rs" => {
                c.bin_inputs.insert(path.into());
            }
            "action/build.rs" => {
                c.script_inputs
                    .insert("action".into(), Names::from([path.into()]));
            }
            "action/src/lib.rs" | "physics/compound/src/lib.rs" => {
                c.compiled.insert(
                    path.strip_suffix("/src/lib.rs").unwrap().into(),
                    Names::from([path.into()]),
                );
            }
            _ => {}
        }
    }
    c.inputs.insert("action/src/mcp.rs".into(), digest(b"tool"));
    legacy.ordered_inputs.push("action/src/mcp.rs".into());
    c.watched.insert(
        "action".into(),
        legacy.ordered_inputs.iter().cloned().collect(),
    );
    c.action = Some(legacy);
    c.generated
        .insert("action/bellback.tvcp".into(), digest(b"cooked"));
    c
}

fn edit(file: &str, legacy_changed: bool) -> Capture {
    let mut b = example();
    b.inputs.insert(file.into(), digest(b"modified"));
    b.binary = digest(b"B");
    if legacy_changed {
        b.action.as_mut().unwrap().source = digest(b"source B");
    }
    b
}

#[test]
fn four_source_and_review_outcomes_never_confer_permission() -> Result<()> {
    for (b, old, candidate, action) in [
        (example(), true, "match", "verify_replay"),
        (
            edit("action/src/mcp.rs", true),
            false,
            "match",
            "replay_offline_only",
        ),
        (
            edit("action/src/crossing/lobby/handshake.rs", false),
            true,
            "mismatch",
            "investigate_uncovered_input",
        ),
        (
            edit("action/src/space3.rs", true),
            false,
            "mismatch",
            "keep_separate",
        ),
    ] {
        let result = compare(example(), b)?;
        assert_eq!(result["legacy_source_equal"], old);
        assert_eq!(result["candidate"], candidate);
        assert_eq!(result["follow_up"], action);
        assert_eq!(result["can_authorize"], false);
        if !old && candidate == "match" {
            assert_ne!(result["a"]["build"], result["b"]["build"]);
            assert_eq!(result["a"]["portable"], result["b"]["portable"]);
        }
    }
    Ok(())
}

#[test]
fn contract_changes_and_tooling_that_enters_the_binary_are_visible() -> Result<()> {
    for (path, category) in [
        ("action/src/frontier/world/handoff/quorum/route.rs", "wire"),
        ("action/src/frontier/world/record.rs", "storage"),
        ("action/src/hunt/bellback.physics.json", "common_content"),
        ("action/src/space3.rs", "rules"),
    ] {
        let report = compare(example(), edit(path, true))?;
        assert_eq!(report["candidate"], "mismatch");
        assert_eq!(report["differences"][category], json!([path]));
    }
    let mut cooked = example();
    cooked
        .generated
        .insert("action/bellback.tvcp".into(), digest(b"unexpected"));
    assert_eq!(compare(example(), cooked)?["candidate"], "mismatch");
    let mut linked = edit("action/src/mcp.rs", true);
    linked.bin_inputs.insert("action/src/mcp.rs".into());
    assert_eq!(compare(example(), linked)?["candidate"], "mismatch");
    Ok(())
}

#[test]
fn frame_sources_and_generated_code_are_wire_evidence() -> Result<()> {
    let mut c = example();
    for path in [SCHEMA, GENERATOR] {
        c.inputs.insert(path.into(), digest(path.as_bytes()));
        c.action.as_mut().unwrap().ordered_inputs.push(path.into());
        c.watched.get_mut("action").unwrap().insert(path.into());
        c.script_inputs
            .get_mut("action")
            .unwrap()
            .insert(path.into());
    }
    c.generated.insert(FRAMES.into(), digest(b"generated"));
    assert!(reliable(&c));
    let p = profile(&c);
    assert!(p.unknown.is_empty());
    for path in [SCHEMA, GENERATOR, FRAMES] {
        assert!(p.wire.contains_key(path));
    }
    c.generated.remove(FRAMES);
    assert!(!reliable(&c));
    c.generated.insert(FRAMES.into(), digest(b"generated"));
    c.script_inputs.get_mut("action").unwrap().remove(SCHEMA);
    assert!(!reliable(&c));
    Ok(())
}

#[test]
fn missing_or_unreviewed_build_evidence_cannot_match() -> Result<()> {
    let mut a = example();
    a.inputs.remove("action/src/space3.rs");
    let mut b = example();
    b.generated.clear();
    let mut c = example();
    c.target = "x86_64-unknown-linux-gnu".into();
    let mut d = example();
    d.features.push("region-tls".into());
    let mut e = example();
    e.generated
        .insert("action/another.bin".into(), digest(b"unclassified"));
    let mut f = example();
    f.binary = digest(b"unaccounted build change");
    for other in [a, b, c, d, e, f, edit("toolchain.lock", false)] {
        let result = compare(example(), other)?;
        assert_eq!(result["candidate"], "unknown");
        assert_eq!(result["can_authorize"], false);
    }
    Ok(())
}

#[test]
fn source_order_and_lengths_are_part_of_the_legacy_recipe() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let action = root.join("action");
    fs::create_dir(&action)?;
    fs::write(action.join("a"), b"xyz")?;
    fs::write(action.join("b"), b"yz")?;
    let write = |first: &str, second: &str| {
        fs::write(
            action.join("build.rs"),
            format!("for path in [\n{first:?},\n{second:?},\n] {{\n}}"),
        )
    };
    write("a", "b")?;
    let initial = ordered(&root)?.0;
    let bytes = [
        3, 0, 0, 0, 0, 0, 0, 0, b'x', b'y', b'z', 2, 0, 0, 0, 0, 0, 0, 0, b'y', b'z',
    ];
    assert_eq!(initial, digest(&bytes));
    write("b", "a")?;
    assert_ne!(initial, ordered(&root)?.0);
    write("a", "a")?;
    assert!(ordered(&root).is_err());
    Ok(())
}
