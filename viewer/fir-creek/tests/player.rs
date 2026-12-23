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
#[ignore = "requires TAKTVALE_TEST_FIR_CREEK_PACK and a D3D12 adapter with pipeline libraries"]
fn parallel_startup_publishes_a_complete_library_and_reuses_it_serially() {
    let pack = std::env::var_os("TAKTVALE_TEST_FIR_CREEK_PACK").expect("Set the Fir Creek pack");
    let temp = std::env::temp_dir().join(format!("fir-startup-{}", std::process::id()));
    std::fs::create_dir(&temp).unwrap();
    let run = || {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-fir-creek"))
            .env("LOCALAPPDATA", &temp)
            .env_remove("TAKTVALE_PIPELINE_CACHE")
            .env("TAKTVALE_PIPELINE_THREADS", "2")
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
        assert!(setup["pipeline_build_us"].is_number());
        setup.clone()
    };
    let cold = run();
    let warm = run();
    std::fs::remove_dir_all(temp).unwrap();
    assert_eq!(cold["pipeline_cache"]["source"], "miss");
    assert_eq!(cold["pipeline_cache"]["hits"], 0);
    let available = std::thread::available_parallelism().unwrap().get();
    // Owner, stream, environment, five material workers and two PSO builders.
    assert_eq!(cold["pipeline_join_us"].is_number(), available >= 10);
    assert_eq!(warm["pipeline_cache"]["source"], "hit");
    assert_eq!(warm["pipeline_cache"]["hits"], 24);
    assert_eq!(warm["pipeline_cache"]["threads"], 1);
    assert_eq!(warm["pipeline_cache"]["save"], "none");
    assert_eq!(warm.get("pipeline_join_us"), Some(&Value::Null));
}
