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
