#![cfg(all(
    windows,
    target_arch = "x86_64",
    feature = "native-forest",
    feature = "fir-creek"
))]

use serde_json::Value;
use std::process::Command;

fn command(args: &[&str], success: bool) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_taktvale-fir-creek"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.success(),
        success,
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(if success {
        output.stdout
    } else {
        output.stderr
    })
    .unwrap()
}

#[test]
fn authoring_works_without_a_window_or_pack() {
    let read = |args: &[&str]| serde_json::from_str::<Value>(&command(args, true)).unwrap();
    let scene = read(&["creek", "profile"]);
    let edited = read(&["creek", "set", "/sky/haze", "0.019"]);
    assert_ne!(scene["sky"]["haze"], edited["sky"]["haze"]);
    assert_eq!(edited["sky"]["haze"], 0.019);
    assert_eq!(edited["walk"], scene["walk"]);
    assert_eq!(scene, read(&["creek", "profile"]));
    for op in ["creek", "effects", "trees", "cover", "look"] {
        assert!(read(&[op, "validate"]).is_object(), "{op}");
    }
}

#[test]
fn cooked_usage_rejects_mixed_inputs_and_bad_ids_before_rendering() {
    let no_source = ["--cooked", "missing.tvfc", "bad", "inspect", "missing.tvf"];
    let error = command(&[&["creek"][..], &no_source].concat(), false);
    assert!(error.contains("BLAKE3-256"), "{error}");
    for prefix in [
        ["--effects", "off", "creek"],
        ["creek", "--scene", "missing.json"],
    ] {
        let error = command(&[prefix.as_slice(), &no_source].concat(), false);
        assert!(error.contains("Cooked sites replace"), "{error}");
    }
    let error = command(
        &["creek", "--cooked", "missing.tvfc", "bad", "profile"],
        false,
    );
    assert!(error.contains("Use a cooked site"), "{error}");
    let error = command(&["creek", "compare-load", "a", "b", "c", "d", "33"], false);
    assert!(error.contains("1 to 32 pairs"), "{error}");
}

#[test]
#[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK and a private temporary directory with 1 GB free"]
fn cooked_site_keeps_the_walk_and_rejects_stale_dependencies() {
    let source = std::env::var("TAKTVALE_TEST_FIR_CREEK_PACK").unwrap();
    let root = std::env::temp_dir().join(format!("fir-cook-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let library = root.join("binary.tvf");
    let product = root.join("layout.tvfc");
    let other = root.join("other.tvfc");
    let (pack, site, edited) = (
        library.to_str().unwrap(),
        product.to_str().unwrap(),
        other.to_str().unwrap(),
    );
    let read = |args: &[&str]| serde_json::from_str::<Value>(&command(args, true)).unwrap();
    let index = read(&["creek", "reindex", &source, pack]);
    let report = read(&["creek", "cook", pack, site]);
    let id = report["manifest_blake3_256"].as_str().unwrap();
    let mut expected = read(&["creek", "inspect", &source]);
    expected["directory_sha256"] = index["pack"].clone();
    let inspect = |map: &str, hash: &str, tvf: &str, success: bool| {
        command(&["creek", "--cooked", map, hash, "inspect", tvf], success)
    };
    assert_eq!(
        serde_json::from_str::<Value>(&inspect(site, id, pack, true)).unwrap(),
        expected
    );
    if index["source"] != index["pack"] {
        assert!(inspect(site, id, &source, false).contains("another pack directory"));
    }
    let changed = read(&["--effects", "off", "creek", "cook", pack, edited]);
    let next = changed["manifest_blake3_256"].as_str().unwrap();
    assert_ne!(next, id);
    assert!(inspect(site, next, pack, false).contains("Wrong site manifest"));
    assert!(inspect(edited, id, pack, false).contains("Wrong site manifest"));
    assert!(command(&["creek", "cook", pack, site], false).contains("new output"));
    for quality in ["lean", "full"] {
        let result = read(&[
            "--quality",
            quality,
            "creek",
            "compare-load",
            &source,
            pack,
            site,
            id,
            "1",
        ]);
        assert_eq!(result["quality"], quality);
        assert_eq!(result["instances"], report["instances"]);
    }
    for file in [library, product, other] {
        std::fs::remove_file(file).unwrap();
    }
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn exact_checks_reject_playback_and_conflicting_capture_options() {
    for op in ["play", "tour", "trace", "check", "views"] {
        let error = command(&["creek", "--exact", op, "missing.tvf"], false);
        assert!(error.contains("Use --exact only with"), "{error}");
    }
    for args in [
        ["creek", "shot", "missing.tvf", "crossing", "--exact"],
        ["creek", "--exact", "--exact", "album", "missing.tvf"],
    ] {
        let error = command(&args, false);
        assert!(error.contains("Place --exact once"), "{error}");
    }
    for op in ["shot", "album", "clip"] {
        for options in [
            ["--exact", "--particle-blend", "standard"],
            ["--particle-blend", "standard", "--exact"],
        ] {
            let args = [&["creek"][..], &options, &[op, "missing.tvf"]].concat();
            let error = command(&args, false);
            assert!(
                error.contains("Remove --particle-blend standard"),
                "{error}"
            );
        }
    }
}

#[test]
#[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK and a hardware D3D12 adapter"]
fn exact_retake_checks_the_reference_and_keeps_differences() {
    let pack =
        std::path::absolute(std::env::var_os("TAKTVALE_TEST_FIR_CREEK_PACK").unwrap()).unwrap();
    let pack = pack.to_str().unwrap();
    let root = std::env::temp_dir().join(format!("fir-exact-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let run = |args: &[&str], success| {
        let out = Command::new(env!("CARGO_BIN_EXE_taktvale-fir-creek"))
            .current_dir(&root)
            .env("TAKTVALE_PIPELINE_CACHE", "off")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            success,
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    };
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&std::fs::read(root.join(file)).unwrap()).unwrap()
    };
    run(&["creek", "shot", pack, "crossing", "ordinary"], true);
    assert!(
        read("ordinary/creek.json")["renderer"]
            .get("particle_blend")
            .is_none()
    );
    let error = run(
        &["creek", "--exact", "retake", pack, "ordinary", "invalid"],
        false,
    );
    assert!(String::from_utf8_lossy(&error.stderr).contains("Recapture both sides"));
    assert!(!root.join("invalid").exists());

    run(
        &[
            "--light", "night", "creek", "--exact", "--tick", "148", "shot", pack, "crossing",
            "first",
        ],
        true,
    );
    run(
        &["creek", "--exact", "retake", pack, "first", "repeat"],
        true,
    );
    for file in ["first/creek.json", "repeat/creek.json"] {
        let capture = read(file);
        assert_eq!(capture["renderer"]["particle_blend"], "split-4x-v1");
        assert_eq!(capture["look"]["light"], "night");
    }
    assert_eq!(read("repeat/retake.json")["changed_frames"], 0);
    run(
        &[
            "--look", "first", "--light", "day", "creek", "--exact", "retake", pack, "first",
            "changed",
        ],
        false,
    );
    assert_eq!(read("changed/retake.json")["changed_frames"], 1);
    run(&["creek", "check", "changed"], true);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn errors_do_not_advertise_or_fall_back_to_a_reference_renderer() {
    for group in ["cover", "wind", "trees", "look", "effects", "creek"] {
        let error = command(&[group, "invalid"], false);
        assert!(error.contains("Expected"), "{error}");
        for unsupported in ["vulkan", "dx12", "--dxc", "study", "orbit"] {
            assert!(!error.contains(unsupported), "{error}");
        }
    }
    let error = command(
        &["creek", "--backend", "vulkan", "play", "missing.tvf"],
        false,
    );
    assert!(error.contains("only --backend native"), "{error}");
}

#[test]
fn the_player_dependency_tree_excludes_comparison_and_gameplay_packages() {
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--frozen",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--target",
            "x86_64-pc-windows-msvc",
            "--manifest-path",
            concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).unwrap();
    let names: Vec<_> = tree
        .lines()
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert!(names.contains(&"taktvale-d3d12"));
    for dependency in [
        "wgpu",
        "wgpu-core",
        "wgpu-hal",
        "ash",
        "naga",
        "pollster",
        "ab_glyph",
        "taktvale-action",
        "taktvale-history",
        "taktvale-room",
    ] {
        assert!(
            !names.contains(&dependency),
            "Unexpected normal dependency {dependency}"
        );
    }
}

#[test]
fn resolve_both_observers_and_reject_invalid_plans_without_opening_a_pack() {
    let temp = std::env::temp_dir().join(format!("fir-views-{}", std::process::id()));
    std::fs::create_dir(&temp).unwrap();
    let plan = temp.join("plan.json");
    let path = plan.to_str().unwrap();
    let source = command(&["creek", "view-plan"], true);
    std::fs::write(&plan, &source).unwrap();
    let parsed: Value = serde_json::from_str(&source).unwrap();
    let resolved: Value =
        serde_json::from_str(&command(&["creek", "view-check", path], true)).unwrap();
    assert_eq!(parsed, resolved["plan"]);
    for v in resolved["frames"].as_array().unwrap() {
        assert_ne!(v[0]["eye_region"], v[1]["eye_region"]);
        assert_eq!(v[1]["resolved"], v[2]["reference"]);
        assert_eq!(v[1]["resolved"], v[3]["resolved"]);
    }
    let out = temp.join("captures");
    let capture = out.to_str().unwrap();
    let bad = source.replacen('{', r#"{"version":1,"#, 1);
    std::fs::write(&plan, bad).unwrap();
    let error = command(&["creek", "views", "missing.tvf", path, capture], false);
    assert!(error.contains("duplicate field"), "{error}");
    let error = command(
        &[
            "creek",
            "--temporal",
            "off",
            "views",
            "missing.tvf",
            path,
            capture,
        ],
        false,
    );
    assert!(error.contains("history"), "{error}");
    assert!(!out.exists());
    std::fs::remove_file(plan).unwrap();
    std::fs::remove_dir(temp).unwrap();
}

#[test]
fn startup_requires_a_pack_and_limits_the_control_to_the_probe() {
    for args in [
        &["creek", "startup", "--late-device"][..],
        &["creek", "startup", "--late-device", "a", "b"],
        &["creek", "play", "--late-device", "a"],
    ] {
        assert!(command(args, false).contains("startup [--late-device] PACK"));
    }
}

fn check_placement(placement: &Value) -> u64 {
    let count = |key: &str| placement[key].as_u64().expect(key);
    let heaps = count("heaps");
    let placed = count("textures");
    let bytes = count("heap_bytes");
    assert!((2 * heaps..=3 * heaps).contains(&placed));
    assert_eq!(bytes % 65536, 0);
    assert!(bytes >= placed * 65536);
    assert_eq!(bytes == 0, placed == 0);
    let total = placed + count("committed");
    assert!(total > 0);
    total
}

#[test]
#[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK and a hardware D3D12 adapter"]
fn startup_schedules_load_the_same_scene_and_meshes() {
    let pack = std::env::var("TAKTVALE_TEST_FIR_CREEK_PACK").unwrap();
    let run = |late| {
        let mut args = vec!["--quality", "lean", "creek", "--size", "hd", "startup"];
        if late {
            args.push("--late-device");
        }
        args.push(&pack);
        let data: Value = serde_json::from_str(&command(&args, true)).unwrap();
        assert_eq!(data["late_device"], late);
        let load = &data["material_load"];
        check_placement(&load["placement"]);
        assert!(load["device_open_ns"].is_number());
        assert!(load["pipeline_build_us"].is_number());
        assert!(load["pipeline_owner_us"].is_number());
        assert!(
            load["submit_ns"].as_u64().unwrap() <= load["read_prepare_upload_ns"].as_u64().unwrap()
        );
        assert_eq!(
            data["material_load"]["device_worker_ns"].is_number(),
            !late && taktvale_d3d12::forest::startup_parallelism() >= 8
        );
        data
    };
    let early = run(false);
    let late = run(true);
    for key in ["directory_sha256", "scene", "effects", "shader", "renderer"] {
        assert!(!early[key].is_null(), "{key}");
        assert_eq!(early[key], late[key], "{key}");
    }
    for key in ["placements", "direct", "stream"] {
        assert!(!early["end"][key].is_null(), "{key}");
        assert_eq!(early["end"][key], late["end"][key], "{key}");
    }
}

#[test]
#[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK and a D3D12 adapter with pipeline libraries"]
fn parallel_startup_publishes_a_complete_library_and_uses_one_reader() {
    let pack = std::env::var_os("TAKTVALE_TEST_FIR_CREEK_PACK").expect("Set the Fir Creek pack");
    let temp = std::env::temp_dir().join(format!("fir-startup-{}", std::process::id()));
    std::fs::create_dir(&temp).unwrap();
    let run = |limit: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-fir-creek"))
            .env("LOCALAPPDATA", &temp)
            .env_remove("TAKTVALE_PIPELINE_CACHE")
            .env("TAKTVALE_PIPELINE_THREADS", limit)
            .args([
                "--quality",
                "full",
                "creek",
                "--size",
                "hd",
                "--temporal",
                "wind",
                "--particle-blend",
                "split",
                "trace",
            ])
            .arg(&pack)
            .args(["queued", "16", "walk"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let data: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(data["valid_gpu_frames"], 16);
        let setup = &data["direct"]["setup"];
        assert_eq!(setup["pipelines"], 24);
        assert_eq!(
            check_placement(&setup["material_placement"]),
            setup["material_staging"]["copies"]
        );
        for (probe, trace) in [
            ("pipeline_owner_us", "pipeline_us"),
            ("pipeline_build_us", "pipeline_build_us"),
            ("pipeline_join_us", "pipeline_join_us"),
        ] {
            assert_eq!(setup["material_load"].get(probe), Some(&setup[trace]));
        }
        assert!(setup["pipeline_build_us"].is_number());
        setup.clone()
    };
    let cold = run("2");
    let warm = run("2");
    let serial = run("1");
    std::fs::remove_dir_all(temp).unwrap();
    assert_eq!(cold["pipeline_cache"]["source"], "miss");
    assert_eq!(cold["pipeline_cache"]["hits"], 0);
    let available = taktvale_d3d12::forest::startup_parallelism();
    // Reserve the owner, stream, environment and three material readers.
    for setup in [&cold, &warm] {
        assert_eq!(setup["pipeline_join_us"].is_number(), available >= 8);
        assert_eq!(
            setup["material_load"]["device_worker_ns"].is_number(),
            available >= 8
        );
    }
    for loaded in [&warm, &serial] {
        assert_eq!(loaded["pipeline_cache"]["source"], "hit");
        assert_eq!(loaded["pipeline_cache"]["hits"], 24);
        assert_eq!(loaded["pipeline_cache"]["threads"], 1);
        assert_eq!(loaded["pipeline_cache"]["save"], "none");
    }
    assert_eq!(serial.get("pipeline_join_us"), Some(&Value::Null));
}
