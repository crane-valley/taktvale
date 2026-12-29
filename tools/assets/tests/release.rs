#![cfg(feature = "release")]
#[cfg(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
#[path = "release/package.rs"]
mod package;

use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use taktvale_pack::{Product, build, hash, release::publish};

struct Temp(PathBuf);

impl Temp {
    fn new(label: &str) -> Result<Self> {
        let nonce = publish::random_key()?;
        let tag = blake3::hash(&nonce[..]).to_hex();
        let root = std::env::temp_dir().join(format!("pack release {label} {}", &tag[..24]));
        let create = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            create.mode(0o700);
        }
        create.create(&root)?;
        Ok(Self(root))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(op: &str, args: &[&Path], keys: &[&[u8; 32]], ok: bool) -> Result<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
        .arg(op)
        .args(args)
        .env("CARGO_NET_OFFLINE", "true")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    let sent = keys.iter().try_for_each(|key| pipe.write_all(&key[..]));
    drop(pipe);
    complete(op, child.wait_with_output()?, sent, ok)
}

fn complete(op: &str, reply: Output, sent: std::io::Result<()>, ok: bool) -> Result<Value> {
    let value: Value = serde_json::from_slice(&reply.stdout)?;
    ensure!(
        reply.status.code() == Some(if ok { 0 } else { 1 }) && value["ok"] == ok,
        "unexpected {op} result: {value}"
    );
    if !ok {
        ensure!(value["cause"].as_str().is_some_and(|s| !s.is_empty()));
    }
    // An invalid catalog can be rejected before the child reads a single key.
    if let Err(e) = sent
        && (ok || e.kind() != std::io::ErrorKind::BrokenPipe)
    {
        return Err(e.into());
    }
    Ok(value)
}

#[test]
fn early_refusal_still_requires_the_expected_cli_result() -> Result<()> {
    for (op, ok) in [("unknown", false), ("release-help", true)] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
            .arg(op)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        // Hold the write end until the process has exited, independent of scheduling.
        let mut pipe = child.stdin.take().unwrap();
        let reply = child.wait_with_output()?;
        let result = complete(op, reply, pipe.write_all(&[1; 32]), ok);
        if ok {
            assert_eq!(
                result.unwrap_err().downcast::<std::io::Error>()?.kind(),
                std::io::ErrorKind::BrokenPipe
            );
        } else {
            assert!(
                result?["cause"]
                    .as_str()
                    .unwrap()
                    .starts_with("Expected register")
            );
        }
    }
    Ok(())
}

fn cook(path: &Path, data: &[u8], leaf: bool) -> Result<PathBuf> {
    let spec = build::Input {
        product: Product {
            id: 3,
            kind: 2,
            version: 1,
            bytes: data.len() as u64,
            digest: hash(data),
            replaceable: leaf,
        },
        dependencies: Vec::new(),
    };
    let pin = build::write(fs::File::create_new(path)?, 9, &[spec], |_| Ok(data))?;
    Ok(PathBuf::from(pin.to_hex().as_str()))
}

#[test]
fn seal_check_and_load_with_piped_keys_and_explicit_mod_permissions() -> Result<()> {
    let help = call("release-help", &[], &[], true)?;
    assert!(
        help["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str().unwrap().starts_with("seal-pack "))
    );
    let temp = Temp::new("layer")?;
    let root = temp.0.as_path();
    let base = root.join("base");
    let mod_data = root.join("mod");
    let seed = publish::random_key()?;
    let other = publish::random_key()?;
    let key = publish::random_key()?;
    let public = call("release-public", &[], &[&seed], true)?;
    let secondary = call("release-public", &[], &[&other], true)?;
    let bp = cook(&base, b"base table", true)?;
    let mp = cook(&mod_data, b"new", false)?;
    let profile = root.join("game.json");
    let setup = json!({
        "version":1, "target":9, "game":73, "revision":2, "protection":"encrypted",
        "publisher":public["publisher"], "mod_publisher":secondary["publisher"]
    });
    fs::write(&profile, serde_json::to_vec(&setup)?)?;
    let release = root.join("protected");
    let args = [&*profile, &*base, &*bp, &*release];
    for keys in [&[&*seed][..], &[&*other, &*key], &[&*seed, &*key, &*seed]] {
        call("seal-pack", &args, keys, false)?;
        assert!(!release.exists());
    }
    let result = call("seal-pack", &args, &[&seed, &key], true)?;
    assert_eq!(result["full_verified"], true);
    let before = fs::read(&release)?;
    call("seal-pack", &args, &[&seed, &key], false)?;
    assert_eq!(fs::read(&release)?, before);
    call("check-release", &[&profile, &release], &[&other], false)?;
    call("check-release", &[&profile, &release], &[&key], true)?;
    let layer = root.join("layer");
    let overlay = [&*profile, &*mod_data, &*mp, &*release, &*layer];
    call("seal-mod", &overlay, &[&seed, &key], false)?;
    call("seal-mod", &overlay, &[&other, &key], true)?;
    let flag = Path::new("--mod");
    call(
        "check-release",
        &[&profile, &release, flag, &layer],
        &[&key],
        true,
    )?;
    let read = [
        &*profile,
        &*release,
        Path::new("3"),
        flag,
        &*layer,
        Path::new("3"),
    ];
    let loaded = call("load-release", &read, &[&key], true)?;
    assert_eq!(
        loaded["products"][0]["blake3_256"],
        hash(b"new").to_hex().as_str()
    );
    assert_eq!(loaded["full_verified"], false);
    assert_eq!(loaded["mod_index_blake3_256"], mp.to_str().unwrap());
    let window = [
        &*profile,
        &*release,
        Path::new("3"),
        flag,
        &*layer,
        Path::new("3"),
        Path::new("1"),
        Path::new("2"),
    ];
    let slice = call("window-release", &window, &[&key], true)?;
    assert_eq!(slice["blake3_256"], hash(b"ew").to_hex().as_str());
    assert_eq!(slice["read_bytes"], 3);
    assert_eq!(slice["full_verified"], false);
    call(
        "window-release",
        &[
            &profile,
            &release,
            Path::new("9"),
            Path::new("3"),
            Path::new("0"),
            Path::new("1"),
        ],
        &[&key],
        false,
    )?;
    let mut wrong = before;
    wrong[168] ^= 1;
    let changed = root.join("changed");
    fs::write(&changed, wrong)?;
    call("check-release", &[&profile, &changed], &[&key], false)?;
    call(
        "load-release",
        &[&profile, &base, Path::new("10"), Path::new("3")],
        &[&key],
        false,
    )?;
    let mut bad = setup.clone();
    bad["protection"] = json!("signed");
    fs::write(&profile, serde_json::to_vec(&bad)?)?;
    call("check-release", &[&profile, &release], &[], false)?;
    let signed = root.join("signed");
    call(
        "seal-pack",
        &[&profile, &base, &bp, &signed],
        &[&seed],
        true,
    )?;
    call("check-release", &[&profile, &signed], &[], true)?;
    bad["unexpected"] = json!(true);
    fs::write(&profile, serde_json::to_vec(&bad)?)?;
    call("check-release", &[&profile, &signed], &[], false)?;
    ensure!(fs::read_dir(root)?.all(|item| {
        !item
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".pending")
    }));
    Ok(())
}

#[cfg(all(
    target_arch = "x86_64",
    any(
        all(windows, target_env = "msvc"),
        all(target_os = "linux", target_env = "gnu")
    )
))]
#[test]
fn release_build_stages_only_a_runnable_player_and_blocks_residual_paths() -> Result<()> {
    let tmp = Temp::new("player")?;
    let crate_dir = tmp.0.join("synthetic developer folder");
    let src = crate_dir.join("src");
    let dist = tmp.0.join("dist");
    fs::create_dir_all(&src)?;
    fs::create_dir(&dist)?;
    fs::create_dir(crate_dir.join(".cargo"))?;
    let editor = crate_dir.join("editor");
    fs::create_dir_all(editor.join("src"))?;
    fs::write(
        editor.join("Cargo.toml"),
        "[package]\nname='editor'\nversion='0.1.0'\nedition='2024'\n",
    )?;
    fs::write(
        editor.join("src/main.rs"),
        r#"compile_error!("wrong package");"#,
    )?;
    let vendor = tmp.0.join("vendor");
    let dependency = vendor.join("fixture-1.0.0");
    fs::create_dir_all(dependency.join("src"))?;
    fs::write(
        dependency.join("Cargo.toml"),
        "[package]\nname='fixture'\nversion='1.0.0'\nedition='2024'\n",
    )?;
    fs::write(
        dependency.join("src/lib.rs"),
        r#"pub fn location() -> &'static str { file!() }
pub fn site() -> &'static std::panic::Location<'static> { std::panic::Location::caller() }"#,
    )?;
    fs::write(
        dependency.join(".cargo-checksum.json"),
        br#"{"files":{},"package":null}"#,
    )?;
    fs::write(
        crate_dir.join(".cargo/config.toml"),
        format!(
            "[env]\nTEST_RELEASE_CONFIG='frame'\n[source.crates-io]\nreplace-with='fixtures'\n[source.fixtures]\ndirectory={}\n",
            serde_json::to_string(&vendor)?
        ),
    )?;
    let manifest = crate_dir.join("Cargo.toml");
    fs::write(
        &manifest,
        "[package]\nname='tiny-player'\nversion='0.1.0'\nedition='2024'\n[workspace]\nmembers=['editor']\ndefault-members=['editor']\n[dependencies]\nfixture='1'\n[profile.release]\ndebug=2\nstrip=false\n",
    )?;
    fs::write(
        src.join("main.rs"),
        r#"include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/view.rs"));
mod tracked_site;
fn main() { println!("{} {} {} {} {}", env!("TEST_RELEASE_CONFIG"), origin(), fixture::location(), fixture::site(), tracked_site::caller()); }"#,
    )?;
    fs::write(
        src.join("tracked_site.rs"),
        r#"pub fn caller() -> &'static std::panic::Location<'static> { std::panic::Location::caller() }"#,
    )?;
    fs::write(
        src.join("view.rs"),
        r#"fn origin() -> &'static str { file!() }"#,
    )?;
    ensure!(
        Command::new("cargo")
            .current_dir(&crate_dir)
            .env_remove("CARGO")
            .args(["generate-lockfile", "--offline", "--manifest-path"])
            .arg(&manifest)
            .status()?
            .success()
    );
    let player = dist.join(format!("tiny-player{}", std::env::consts::EXE_SUFFIX));
    let stage = |dest: &Path, omit: bool, ok| -> Result<Value> {
        let output = Command::new(env!("CARGO_BIN_EXE_taktvale-assets"))
            .arg("build-player")
            .arg(&manifest)
            .arg("tiny-player")
            .args(omit.then_some("--omit-caller-locations"))
            .arg(dest)
            .current_dir(&dist)
            .env("CARGO_TARGET_DIR", "../build")
            .env_remove("TEST_RELEASE_CONFIG")
            .env("CARGO_NET_OFFLINE", "true")
            .output()?;
        let report: Value = serde_json::from_slice(&output.stdout)?;
        ensure!(
            output.status.success() == ok && report["ok"] == ok,
            "build-player: {report} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(report)
    };
    let build = |dest: &Path, ok| stage(dest, false, ok);
    let missing = build(Path::new("--omit-caller-locations"), false)?;
    assert_eq!(
        missing["cause"],
        "expected an output path after build-player options"
    );
    assert!(!dist.join("--omit-caller-locations").exists());
    let scratch = tmp.0.join("build");
    fs::create_dir(&scratch)?;
    let overlap = build(&scratch.join("bad"), false)?;
    ensure!(overlap["cause"].as_str().unwrap().contains("distribution"));
    assert!(!scratch.join("bad").exists());
    let receipt = build(&player, true)?;
    let result = Command::new(&player).output()?;
    ensure!(result.status.success() && result.stdout.starts_with(b"frame "));
    let locations = String::from_utf8_lossy(&result.stdout);
    assert!(!locations.contains("synthetic developer folder"));
    assert!(locations.contains("@tv-deps"), "{locations}");
    assert!(!locations.contains("<redacted>"));
    assert!(locations.contains("lib.rs:") && locations.contains("tracked_site.rs:"));
    assert_eq!(call("check-player", &[&player], &[], true)?, receipt);
    let site = b"tracked_site.rs";
    assert!(memchr::memmem::find(&fs::read(&player)?, site).is_some());
    let compact_dir = tmp.0.join("compact");
    fs::create_dir(&compact_dir)?;
    let compact = compact_dir.join(player.file_name().unwrap());
    let reduced = stage(&compact, true, true)?;
    let result = Command::new(&compact).output()?;
    assert!(result.status.success());
    let output = String::from_utf8(result.stdout)?;
    assert!(output.contains("@tv-deps"));
    assert!(output.trim().ends_with("<redacted>:0:0 <redacted>:0:0"));
    assert!(memchr::memmem::find(&fs::read(&compact)?, site).is_none());
    assert_eq!(call("check-player", &[&compact], &[], true)?, reduced);
    for (file, summary) in [(&player, &receipt), (&compact, &reduced)] {
        let bytes = fs::read(file)?;
        for (field, marker) in [
            ("rust_suffixes", b".rs".as_slice()),
            ("remap_prefixes", b"@tv-"),
        ] {
            let count = bytes
                .windows(marker.len())
                .filter(|window| *window == marker)
                .count();
            assert_eq!(summary["source_markers"][field], count);
        }
    }
    println!(
        "{}",
        json!({"ordinary":receipt["source_markers"],"compact":reduced["source_markers"],
        "ordinary_bytes":receipt["file_bytes"],"compact_bytes":reduced["file_bytes"]})
    );
    build(&player, false)?;
    fs::write(
        src.join("view.rs"),
        r#"fn origin() -> &'static str { env!("CARGO_MANIFEST_DIR") }"#,
    )?;
    let leaked = dist.join("leaked");
    stage(&leaked, true, false)?;
    assert!(!leaked.exists());
    let rejected = build(&leaked, false)?;
    assert!(
        rejected["cause"]
            .as_str()
            .unwrap()
            .contains("development path")
    );
    assert!(!leaked.exists());
    assert_eq!(fs::read_dir(&dist)?.count(), 1);
    for (label, marker) in [
        ("ascii", b"/home/example/game".to_vec()),
        (
            "wide",
            r"C:\Users\example\build"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect(),
        ),
    ] {
        let modified = tmp.0.join(label);
        let mut image = fs::read(&player)?;
        image.extend_from_slice(&marker);
        fs::write(&modified, image)?;
        call("check-player", &[&modified], &[], false)?;
    }
    call("check-player", &[&manifest], &[], false)?;
    Ok(())
}
