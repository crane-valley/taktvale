//! Rehearse a real, native, encrypted game release in a disposable directory.
#[path = "crossing_expansion.rs"]
mod expansion;
#[path = "crossing_symbols.rs"]
mod symbols;
use super::{Temp, call, inventory, write};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
};
use taktvale_assets::Store;
use taktvale_pack::release::publish;

const GAME: u64 = 7101;
const TARGET: u32 = if cfg!(windows) { 1 } else { 2 };
const PLAYER: &str = if cfg!(windows) {
    "player.exe"
} else {
    "player"
};

fn register(root: &Path, id: u32, data: &[u8]) -> Result<Value> {
    let path = root.join(format!("product-{id}"));
    fs::write(&path, data)?;
    let (identity, _) = Store::open(&root.join("objects"))?.register(&path)?;
    let list = root.join(format!("list-{id}.json"));
    write(
        &list,
        &json!({"version":1,"target":TARGET,"products":[{
            "id":1,"kind":id,"version":1,"dependencies":[],"cooked":identity
        }]}),
    )?;
    Ok(json!({"id":id,"list":list}))
}

struct Player<'a> {
    install: &'a Path,
    revision: u64,
    publisher: [u8; 32],
    content: &'a [u8; 32],
}

impl Player<'_> {
    fn verified(&self, profile: &Path) -> Result<()> {
        let reply = call(
            "check-package",
            &[profile, self.install],
            &[self.content],
            true,
        )?;
        ensure!(reply["full_verified"] == true && reply["revision"] == self.revision);
        Ok(())
    }

    fn run(&self, args: &[&str], ok: bool) -> Result<Value> {
        let mut child = Command::new(self.install.join(PLAYER))
            .args(args)
            .current_dir(self.install)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdin.take().unwrap();
        let sent = pipe
            .write_all(&self.revision.to_le_bytes())
            .and_then(|()| pipe.write_all(&self.publisher))
            .and_then(|()| pipe.write_all(self.content));
        drop(pipe);
        let output = child.wait_with_output()?;
        let v: Value = serde_json::from_slice(&output.stdout)?;
        if ok {
            sent?;
            ensure!(
                output.status.success() && v["ok"] == true,
                "player failed: {v}"
            );
            ensure!(v["revision"] == self.revision && v["cue_samples"] == 2400);
            ensure!(v["world_triangles"].as_u64().is_some_and(|n| n > 0));
        } else {
            ensure!(
                output.status.code() == Some(2) && v["ok"] == false,
                "expected refusal"
            );
            if let Err(e) = sent {
                ensure!(e.kind() == std::io::ErrorKind::BrokenPipe);
            }
        }
        Ok(v)
    }
}

fn same_run(reference: &Value, actual: &Value) {
    assert_eq!(reference["tick"], 180);
    assert_eq!(reference["success"], true);
    for field in ["trace_sha256", "input_sha256"] {
        assert_eq!(reference[field].as_str().unwrap().len(), 64);
    }
    for field in ["tick", "success", "trace_sha256", "input_sha256"] {
        assert_eq!(reference[field], actual[field], "{field}");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Output {
    Portable,
    #[cfg(windows)]
    Warp,
    #[cfg(windows)]
    Desktop,
}

#[test]
#[ignore = "builds the locked release player"]
fn portable() -> Result<()> {
    rehearsal(Output::Portable)
}

#[cfg(windows)]
#[test]
#[ignore = "requires the Windows SDK and D3D12 WARP"]
fn warp() -> Result<()> {
    rehearsal(Output::Warp)
}

#[cfg(windows)]
#[test]
#[ignore = "requires a Windows desktop, hardware D3D12 and an audio endpoint"]
fn desktop() -> Result<()> {
    rehearsal(Output::Desktop)
}

fn managed_launch(root: &Path, plan: &Path, pause: &Path, expected: &Path) -> Result<()> {
    let publisher = publish::random_key()?;
    let runtime = publish::random_key()?;
    let set = root.join("private");
    let current = root.join("managed");
    let issued = call(
        "new-keyset",
        &[
            Path::new(&GAME.to_string()),
            Path::new(&TARGET.to_string()),
            Path::new("4"),
            &set,
        ],
        &[&publisher, &runtime],
        true,
    )?;
    let approval = root.join("approved");
    fs::create_dir(&approval)?;
    let authority = approval.join("authority.json");
    let profile = approval.join("profile.json");
    let approved = &issued["authority"];
    ensure!(
        approved["game"] == GAME
            && approved["target"] == TARGET
            && approved["generation"] == 1
            && approved["minimum_revision"] == 4
            && approved["retired_through"] == 0
    );
    write(&authority, approved)?;
    write(
        &profile,
        &json!({"version":1,"game":GAME,"target":TARGET,"revision":4,
        "protection":"encrypted","publisher":approved["publisher"]}),
    )?;
    call(
        "with-keyset",
        &[
            &authority,
            &set.join("publisher.tvkey"),
            Path::new("package-release"),
            &profile,
            plan,
            &current,
        ],
        &[&publisher],
        true,
    )?;
    let out = root.join("managed save.json");
    let retired = root.join("retired.json");
    call("retire-keyset", &[&authority, &retired], &[], true)?;
    let launch = |trust: &Path, key: &[u8; 32], ok| {
        call(
            "with-keyset",
            &[
                trust,
                &set.join("runtime.tvkey"),
                Path::new("launch-package"),
                &profile,
                &current.join("Taktvale"),
                Path::new("--"),
                Path::new("advance"),
                Path::new("120"),
                Path::new("--resume"),
                pause,
                Path::new("--save"),
                &out,
            ],
            &[key],
            ok,
        )
    };
    assert_eq!(
        launch(&retired, &runtime, false)?["cause"],
        "key generation retired"
    );
    assert_eq!(
        launch(&authority, &publisher, false)?["cause"],
        "envelope authentication failed"
    );
    ensure!(!out.exists());
    let failed = call(
        "with-keyset",
        &[
            &authority,
            &set.join("runtime.tvkey"),
            Path::new("launch-package"),
            &profile,
            &current.join("Taktvale"),
            Path::new("--"),
            Path::new("advance"),
            Path::new("0"),
            Path::new("--input"),
            Path::new("1"),
            Path::new("wait"),
        ],
        &[&runtime],
        false,
    )?;
    ensure!(failed["cause"] == "player exited unsuccessfully");
    ensure!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("player process ended")
    );
    let opened = launch(&authority, &runtime, true)?;
    ensure!(opened["player_exited"] == true && opened["full_verified"] == true);
    ensure!(
        fs::read(&out)? == fs::read(expected)?,
        "managed save differs"
    );
    Ok(())
}

fn plan_inventory(
    root: &Path,
    profile: &Path,
    prior: Option<&Path>,
    output: &Path,
) -> Result<Value> {
    // The shipping player uses group-local product 1. The planning exercise
    // uses the group IDs as unique inventory IDs for the same cooked objects.
    let mut products = Vec::new();
    for id in 1..=3 {
        let list: Value = serde_json::from_slice(&fs::read(root.join(format!("list-{id}.json")))?)?;
        let mut product = list["products"][0].clone();
        product["id"] = json!(id);
        products.push(product);
    }
    let source = root.join("inventory.json");
    let rules = root.join("rules.json");
    write(
        &source,
        &json!({"version":1,"target":TARGET,"products":products}),
    )?;
    write(
        &rules,
        &json!({"version":1,"game":GAME,"target":TARGET,
        "frequent":[2],"max_group_bytes":1<<20}),
    )?;
    let mut args = vec![profile, &source, &rules];
    if let Some(prior) = prior {
        args.extend([Path::new("--previous"), prior]);
    }
    args.push(output);
    call("plan-groups", &args, &[], true)
}

fn rehearsal(output: Output) -> Result<()> {
    let temp = Temp::new("protected crossing")?;
    let root = &temp.0;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let game = repo.join("viewer/timber-crossing");
    let store = root.join("objects");
    fs::create_dir(&store)?;
    let mission = fs::read(repo.join("action/examples/timber-crossing.json"))?;
    let source_scene = fs::read(game.join("scene.json"))?;
    let mut edit: Value = serde_json::from_slice(&source_scene)?;
    let scene = serde_json::to_vec(&edit)?;
    // A short, quiet pulse for the opening cue. No source audio is needed.
    let effect: Vec<_> = (-1200i16..1200)
        .flat_map(|i| {
            let n = 1200 - i.abs();
            if i < 0 { n } else { -n }.to_le_bytes()
        })
        .collect();
    let groups = [
        register(root, 1, &mission)?,
        register(root, 2, &scene)?,
        register(root, 3, &effect)?,
    ];
    let plan = root.join("plan.json");
    let write_plan = |archive: &str| {
        write(
            &plan,
            &json!({"version":1,"game":GAME,"store":store,"manifest":game.join("Cargo.toml"),
        "bin":"taktvale-crossing-protected","features":["protected-player"],
        "preset":"encrypted_paged","symbol_archive":root.join(archive),
        "notices":repo.join("THIRD_PARTY_NOTICES.md"),"groups":groups}),
        )
    };
    let check_map = |install: &Path, archive: &str, report: &Value| -> Result<()> {
        let receipt = &report["symbols"];
        let digest = receipt["record_blake3_256"]
            .as_str()
            .context("missing receipt")?;
        let proof = call(
            "check-symbols",
            &[
                &install.join(PLAYER),
                &root.join(archive),
                Path::new(digest),
            ],
            &[],
            true,
        )?;
        assert_eq!(&proof, receipt);
        assert!(proof["code_symbols"].as_u64().unwrap() > 0);
        Ok(())
    };
    write_plan("initial symbols")?;
    let seed = publish::random_key()?;
    let content = publish::random_key()?;
    let publisher = publish::public_key(&seed)?;
    let policy = |revision: u64, publisher| -> Result<PathBuf> {
        let path = root.join(format!("trusted-{revision}.json"));
        write(
            &path,
            &json!({"version":1,"game":GAME,"target":TARGET,"revision":revision,
            "protection":"encrypted","publisher":blake3::Hash::from_bytes(publisher).to_hex().as_str()}),
        )?;
        Ok(path)
    };
    let first = policy(1, publisher)?;
    let second = policy(2, publisher)?;
    let prior = root.join("planned");
    let assignment = plan_inventory(root, &first, None, &prior)?;
    assert_eq!(
        assignment["assignment"]["groups"].as_array().unwrap().len(),
        2
    );
    let a = root.join("initial");
    let old = a.join("Taktvale");
    let b = root.join("revised");
    let full = b.join("Taktvale");
    let patch = b.join("update");
    let c = root.join("recovered");
    let restored = c.join("Taktvale");
    let signing = &[&*seed, &*content];
    let reading = &[&*content];

    let preview = call("release-settings", &[&first, &plan], &[], true)?;
    assert_eq!(preview["settings"]["compression"], "paged");
    let initial = call("package-release", &[&first, &plan, &a], signing, true)?;
    for field in ["game", "target", "revision", "settings"] {
        assert_eq!(initial[field], preview[field]);
    }
    check_map(&old, "initial symbols", &initial)?;
    assert_eq!(initial["sealed"], json!([1, 2, 3]));
    assert_eq!(initial["omit_caller_locations"], true);
    let checked = call(
        "check-player",
        &[&a.join("Taktvale").join(PLAYER)],
        &[],
        true,
    )?;
    assert_eq!(initial["build_source_markers"], checked["source_markers"]);
    let paged = initial["paged"].as_array().unwrap();
    assert!(paged.contains(&json!(1)) && paged.contains(&json!(2)));
    let layout = root.join("depots.json");
    write(
        &layout,
        &json!({"version":1,"app":100,"game":GAME,"target":TARGET,
        "isolate_base":true,"optional":[{"kind":"expansion","id":5,"depot":104}],
        "primary":101,"depots":[{"id":101,"groups":[1]},{"id":102,"groups":[2]},{"id":103,"groups":[3]}]}),
    )?;
    let prepare = |profile: &Path, release: &Path| -> Result<Value> {
        let run = |mode: &str| -> Result<Value> {
            let args = &[profile, &layout, release, Path::new(mode)];
            let report = call("prepare-depots", args, reading, true)?;
            assert_eq!(report, call("check-depots", args, reading, true)?);
            assert_eq!(report["preview"], mode == "preview");
            assert_eq!(report["uploaded"], false);
            Ok(report)
        };
        let preview = run("preview")?;
        let candidate = run("candidate")?;
        assert_eq!(candidate["depots"], preview["depots"]);
        Ok(candidate)
    };
    let baseline = prepare(&first, &a)?;
    assert_eq!(baseline["install_bytes"], initial["install_bytes"]);
    let before = Player {
        install: &old,
        revision: 1,
        publisher,
        content: &content,
    };
    before.verified(&first)?;
    let original = inventory(&old)?;
    assert_eq!(original.len(), 6);
    let player = fs::read(old.join(PLAYER))?;
    for raw in [
        &mission[..],
        &scene,
        &source_scene,
        &effect,
        b"taktvale-crossing (sample |",
    ] {
        ensure!(
            memchr::memmem::find(&player, raw).is_none(),
            "embedded authoring input"
        );
    }
    // Both players would reach the same end by simply ignoring an unedited save.
    // Override a real order, then require this exact input history after recovery.
    let prefix = root.join("before-felling.json");
    let prefix = prefix.to_str().context("non-UTF8 output")?;
    before.run(&["advance", "7", "--save", prefix], true)?;
    let manual = ["--resume", prefix, "--input", "1", "wait"];
    let pause = root.join("travel.json");
    let save = pause.to_str().context("non-UTF8 output")?;
    let mut args = vec!["advance", "60", "--save", save];
    args.extend(manual);
    let start = before.run(&args, true)?;
    assert_eq!(start["tick"], 60);
    for field in ["actor_triangles", "overlay_triangles"] {
        ensure!(start[field].as_u64().is_some_and(|n| n > 0));
    }
    let data = fs::read(&pause)?;
    let progress: Value = serde_json::from_slice(&data)?;
    assert_eq!(serde_json::to_vec(&progress)?, data);
    assert!(progress.get("crossing").is_none());
    assert_eq!(progress["inputs"].as_array().unwrap().len(), 60);
    let mut complete = vec!["advance", "180"];
    complete.extend(manual);
    let reference = before.run(&complete, true)?;
    let guided = before.run(&["advance", "180"], true)?;
    assert_ne!(reference["input_sha256"], guided["input_sha256"]);
    before.run(&["advance", "0", "--input", "1", "wait"], false)?;
    before.run(&["advance", "1", "--input", "5", "wait"], false)?;
    let inside = old.join("should-not-exist.json");
    before.run(&["advance", "1", "--save", inside.to_str().unwrap()], false)?;
    assert!(!inside.exists());
    before.run(&["sample"], false)?;
    before.run(&["advance", "60", "--plan", save], false)?;
    before.run(&["advance", "59", "--resume", save], false)?;
    before.run(&["advance", "60", "--save", save], false)?;
    let wrong = publish::random_key()?;
    for bad in [
        Player {
            revision: 2,
            ..before
        },
        Player {
            publisher: publish::public_key(&wrong)?,
            ..before
        },
        Player {
            content: &wrong,
            ..before
        },
    ] {
        let rejected = bad.run(&["advance", "1"], false)?;
        assert_eq!(rejected["error"], "Invalid protected assets or launch data");
    }

    ensure!(edit["camera"]["azimuth"].as_f64() != Some(75.0));
    edit["camera"]["azimuth"] = json!(75.0);
    let revised_scene = serde_json::to_vec(&edit)?;
    register(root, 2, &revised_scene)?;
    let later = plan_inventory(root, &second, Some(&prior), &root.join("planned update"))?;
    let same = later["same_lists"].as_array().unwrap();
    assert_eq!(same.len(), 1);
    let stable = later["assignment"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == same[0])
        .unwrap();
    assert_eq!(stable["history"], json!([[1, 0], [3, 0]]));
    write_plan("updated symbols")?;
    let updated = call(
        "package-release",
        &[
            &second,
            &plan,
            Path::new("--previous"),
            Path::new("1"),
            &old,
            &b,
        ],
        signing,
        true,
    )?;
    assert_eq!(updated["reused"], json!([1, 3]));
    check_map(&full, "updated symbols", &updated)?;
    assert_eq!(updated["paged"], initial["paged"]);
    assert_eq!(updated["sealed"], json!([2]));
    let revised = prepare(&second, &b)?;
    let record = root.join("record.json");
    let mut fixture = super::delivery::fixture(&baseline, &revised);
    write(&record, &fixture)?;
    let compare = [&*first, &*layout, &*a, &*second, &*layout, &*b, &*record];
    call("check-delivery", &compare, reading, false)?;
    fixture["after"]["depots"][2]["manifest"] = fixture["before"]["depots"][2]["manifest"].clone();
    write(&record, &fixture)?;
    let receipt = call("check-delivery", &compare, reading, true)?;
    assert_eq!(receipt["observation"], fixture);
    assert_eq!(receipt["remote_verified"], false);
    assert_eq!(receipt["changed_depots"], json!([101, 102]));
    for field in ["files", "bytes"] {
        assert_eq!(receipt["local_update"][field], updated["update"][field]);
    }
    let mut duplicate = fixture.clone();
    duplicate["before"]["depots"][0]["manifest"] =
        fixture["after"]["depots"][1]["manifest"].clone();
    write(&record, &duplicate)?;
    call("check-delivery", &compare, reading, false)?;
    assert_ne!(
        revised["catalog_blake3_256"],
        baseline["catalog_blake3_256"]
    );
    assert_eq!(revised["install_bytes"], updated["install_bytes"]);
    assert_eq!(
        revised["depots"][1]["files"],
        json!(["group-00000002.tvseal"])
    );
    assert_eq!(
        updated["update"]["bytes"],
        fs::metadata(full.join("catalog.tvset"))?.len()
            + revised["depots"][1]["bytes"].as_u64().unwrap()
    );
    assert_eq!(
        updated["update"]["files"],
        json!(["catalog.tvset", "group-00000002.tvseal"])
    );
    let expected = inventory(&full)?;
    assert_eq!(expected, inventory(&b.join("install test/Taktvale"))?);
    let apply = [&*second, Path::new("1"), &*old, &*patch, &*c];
    let changed = patch.join("group-00000002.tvseal");
    let original_patch = fs::read(&changed)?;
    fs::write(&changed, &original_patch[..original_patch.len() - 1])?;
    call("apply-update", &apply, reading, false)?;
    assert!(!c.exists());
    before.verified(&first)?;
    let resume = ["advance", "180", "--resume", save];
    same_run(&reference, &before.run(&resume, true)?);
    fs::write(&changed, &original_patch)?;
    // The caller may have lost power with a partially written directory.
    // Never activate it, overwrite it or delete another installer's output.
    let abandoned = root.join("abandoned");
    let partial = abandoned.join(".installing");
    fs::create_dir_all(&partial)?;
    let sentinel = partial.join("catalog.tvset");
    fs::write(&sentinel, b"incomplete")?;
    let mut retry = apply;
    retry[4] = &abandoned;
    call("apply-update", &retry, reading, false)?;
    assert_eq!(fs::read(&sentinel)?, b"incomplete");
    assert!(!abandoned.join("Taktvale").exists());
    let install_size = updated["install_bytes"].as_u64().unwrap();
    let bounded = |bytes: u64, ok| {
        let mut args = apply.to_vec();
        let limit = bytes.to_string();
        args.extend([Path::new("--max-install-bytes"), Path::new(&limit)]);
        call("apply-update", &args, reading, ok)
    };
    let failure = bounded(install_size - 1, false)?;
    assert_eq!(failure["cause"], "install byte budget exceeded");
    assert!(!c.exists());
    assert_eq!(original, inventory(&old)?);
    let start = Instant::now();
    let restored_report = bounded(install_size, true)?;
    let apply_ms = start.elapsed().as_millis();
    assert_eq!(restored_report["install_bytes"], updated["install_bytes"]);
    assert_eq!(inventory(&restored)?, expected);
    let after = Player {
        install: &restored,
        revision: 2,
        ..before
    };
    after.verified(&second)?;
    let panic_lookup = symbols::check(
        &restored,
        &root.join("updated symbols"),
        &updated["symbols"],
    )?;
    call("check-package", &[&second, &old], reading, false)?;
    let started = Instant::now();
    let continued = after.run(&resume, true)?;
    let resume_ms = started.elapsed().as_millis();
    assert_eq!(continued["start"], 60);
    same_run(&reference, &continued);
    assert!(
        continued["view_hash"]
            .as_str()
            .is_some_and(|s| s.len() == 64)
    );
    assert_ne!(reference["view_hash"], continued["view_hash"]);
    let expansion = expansion::update(
        root,
        [&second, &layout, &b],
        &after,
        [&mission, &scene, &revised_scene],
        || {
            let run = after.run(&resume, true)?;
            same_run(&continued, &run);
            assert_eq!(continued["view_hash"], run["view_hash"]);
            Ok(())
        },
    )?;
    let next_save = root.join("after-update.json");
    let path = next_save.to_str().unwrap();
    after.run(&["advance", "120", "--resume", save, "--save", path], true)?;
    // Rollback is an explicit launcher decision using the original trusted profile.
    before.verified(&first)?;
    same_run(
        &reference,
        &before.run(&["advance", "180", "--resume", path], true)?,
    );
    let mut broken = progress.clone();
    broken["inputs"][0][0] = if broken["inputs"][0][0] == "north" {
        json!("south")
    } else {
        json!("north")
    };
    let invalid = root.join("invalid.json");
    let refusal = |data: &Value| -> Result<Value> {
        write(&invalid, data)?;
        after.run(
            &["advance", "180", "--resume", invalid.to_str().unwrap()],
            false,
        )
    };
    assert_eq!(
        refusal(&broken)?["error"],
        "Progress failed replay validation"
    );
    broken = progress;
    broken["crossing"] = serde_json::from_slice(&mission)?;
    assert_eq!(refusal(&broken)?["error"], "Invalid progress file");

    // A change of trust must publish clean seals. Only the explicitly
    // authorized pair of keys can activate the new build.
    let rotated_seed = publish::random_key()?;
    let rotated_key = publish::random_key()?;
    let new_publisher = publish::public_key(&rotated_seed)?;
    let third = policy(3, new_publisher)?;
    let clean = root.join("rotated");
    write_plan("rotated symbols")?;
    let changed_keys = call(
        "package-release",
        &[&third, &plan, &clean],
        &[&rotated_seed, &rotated_key],
        true,
    )?;
    assert_eq!(changed_keys["sealed"], json!([1, 2, 3]));
    assert!(changed_keys.get("update").is_none());
    let new_root = clean.join("Taktvale");
    let rotated = Player {
        install: &new_root,
        revision: 3,
        publisher: new_publisher,
        content: &rotated_key,
    };
    rotated.verified(&third)?;
    call("check-package", &[&third, &new_root], reading, false)?;
    let last = rotated.run(&resume, true)?;
    same_run(&reference, &last);
    assert_eq!(continued["view_hash"], last["view_hash"]);
    for stale in [
        Player {
            publisher,
            ..rotated
        },
        Player {
            content: &content,
            ..rotated
        },
    ] {
        let rejected = stale.run(&resume, false)?;
        assert_eq!(rejected["error"], "Invalid protected assets or launch data");
    }

    #[cfg(windows)]
    if output != Output::Portable {
        graphics(root, output, &before, &after, &full, save, &reference)?;
    }
    write_plan("managed symbols")?;
    managed_launch(root, &plan, &pause, &next_save)?;
    assert_eq!(original, inventory(&old)?);
    assert_eq!(expected, inventory(&restored)?);
    assert_eq!(data, fs::read(&pause)?);
    println!(
        "{}",
        json!({"portable":output==Output::Portable,"initial_bytes":initial["install_bytes"],
        "build_source_markers":initial["build_source_markers"],
        "full_bytes":updated["install_bytes"],"patch_bytes":updated["update"]["bytes"],
        "code_symbols":updated["symbols"]["code_symbols"],
        "panic_lookup":panic_lookup,
        "expansion":expansion,
        "apply_ms":apply_ms,"resume_ms":resume_ms,"tick":continued["tick"]})
    );
    Ok(())
}

#[cfg(windows)]
fn graphics(
    root: &Path,
    output: Output,
    before: &Player<'_>,
    after: &Player<'_>,
    full: &Path,
    save: &str,
    reference: &Value,
) -> Result<()> {
    let shot = |player: &Player<'_>, name: &str| -> Result<_> {
        let image = root.join(name);
        let mut args = vec!["shot", image.to_str().unwrap(), "--resume", save];
        if output == Output::Warp {
            args.push("--warp");
        }
        let view = player.run(&args, true)?;
        ensure!(view["rgba_sha256"].as_str().is_some_and(|s| s.len() == 64));
        Ok((
            view["rgba_sha256"].clone(),
            taktvale_pack::hash(&fs::read(image)?),
        ))
    };
    let baseline = shot(before, "before.png")?;
    let updated = shot(after, "after.png")?;
    let control = shot(
        &Player {
            install: full,
            ..*after
        },
        "control.png",
    )?;
    assert_ne!(baseline.0, updated.0);
    assert_eq!(control, updated);
    if output == Output::Desktop {
        if std::env::var("TAKTVALE_PLAY_CROSSING").as_deref() == Ok("1") {
            after.run(&["play", "--resume", save], true)?;
        }
        let paused = root.join("desktop.json");
        let path = paused.to_str().unwrap();
        let smoke = after.run(
            &["smoke", "--resume", save, "--save", path, "--sound"],
            true,
        )?;
        assert_eq!(smoke["frames"], 10);
        assert_eq!(smoke["submitted"], 1);
        assert!(smoke["tick"].as_u64().unwrap() > 60);
        same_run(
            reference,
            &after.run(&["advance", "180", "--resume", path], true)?,
        );
    }
    Ok(())
}
