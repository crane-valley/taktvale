use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    env,
    fmt::Write,
    fs,
    path::Path,
    process::{Command, Stdio},
};

const FIXTURE: &str = "tests/consumer";
const DIRECT: [&str; 8] = [
    "taktvale-client",
    "taktvale-history",
    "taktvale-localization",
    "taktvale-pack",
    "taktvale-replay",
    "taktvale-shaders",
    "taktvale-view",
    "taktvale-windows",
];

const WINDOWS: [&str; 2] = ["taktvale-client", "taktvale-shaders"];
const INDIRECT: [&str; 5] = [
    "taktvale-d3d12",
    "taktvale-frame",
    "taktvale-gpu",
    "taktvale-kit",
    "taktvale-shell",
];

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let result = Command::new("git")
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(args)
        .stderr(Stdio::inherit())
        .output()?;
    ensure!(result.status.success(), "git {} failed", args[0]);
    Ok(String::from_utf8(result.stdout)?)
}

fn file_url(root: &Path) -> Result<String> {
    let raw = root.to_str().context("Expected a UTF-8 checkout path")?;
    let path = if cfg!(windows) {
        let local = raw.strip_prefix(r"\\?\").unwrap_or(raw);
        ensure!(
            matches!(
                local.as_bytes(),
                [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
            ),
            "use a checkout on a local Windows drive for the Git consumer"
        );
        local.replace('\\', "/")
    } else {
        raw.to_owned()
    };
    let mut url = String::from("file://");
    if !path.starts_with('/') {
        url.push('/');
    }
    for byte in path.bytes() {
        match byte {
            b'/' | b':' | b'-' | b'_' | b'.' | b'~' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => {
                url.push(char::from(byte))
            }
            _ => write!(url, "%{byte:02X}")?,
        }
    }
    Ok(url)
}

fn manifest(template: &str, url: &str, rev: &str) -> Result<String> {
    let mut pinned = String::new();
    let mut expected = BTreeSet::from(DIRECT);
    for line in template.lines() {
        if let Some((name, path)) = line.split_once(" = { path = \"") {
            ensure!(expected.remove(name), "unexpected path dependency {name}");
            let (_, rest) = path.split_once('"').context("path without end quote")?;
            writeln!(pinned, "{name} = {{ git = \"{url}\", rev = \"{rev}\"{rest}")?;
        } else {
            writeln!(pinned, "{line}")?;
        }
    }
    ensure!(expected.is_empty(), "missing dependencies {expected:?}");
    Ok(pinned)
}

// Preserve all registry versions and checksums. Cargo rejects a stale projection
// with --locked, including changes to an internal transitive dependency.
fn lock(template: &str, source: &str) -> String {
    let mut pinned = String::new();
    let mut internal = false;
    for line in template.lines() {
        pinned.push_str(line);
        pinned.push('\n');
        if internal && line.starts_with("version = ") {
            writeln!(pinned, "source = \"{source}\"").unwrap();
        }
        internal = line.starts_with("name = \"taktvale-");
    }
    pinned
}

fn cargo(root: &Path) -> Command {
    let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.current_dir(root)
        .args(["--config", "net.git-fetch-with-cli=true"]);
    cmd
}

fn verify(metadata: &Value, source: &str) -> Result<()> {
    let mut required = BTreeSet::from(DIRECT);
    let mut client = false;
    if cfg!(windows) {
        required.extend(INDIRECT);
    } else {
        for name in WINDOWS {
            required.remove(name);
        }
    }
    for package in metadata["packages"]
        .as_array()
        .context("expected packages")?
    {
        let name = package["name"].as_str().context("missing package name")?;
        if name == "outside-client" {
            client = true;
            ensure!(package["source"].is_null(), "unexpected client source");
        } else if name.starts_with("taktvale-") {
            ensure!(package["source"] == source, "wrong Git source for {name}");
            ensure!(required.remove(name), "unexpected engine dependency {name}");
        } else {
            ensure!(
                package["source"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("registry+")),
                "unexpected source for {name}"
            );
        }
    }
    ensure!(client, "missing consumer root");
    ensure!(required.is_empty(), "missing engine crates {required:?}");
    Ok(())
}

fn client(dir: &Path, mode: &str) -> Command {
    let mut cmd = cargo(dir);
    cmd.args(["run", "--frozen", "--quiet", "--", mode]);
    cmd
}

fn exercise(dir: &Path, mode: &str) -> Result<String> {
    let result = client(dir, mode).stderr(Stdio::inherit()).output()?;
    ensure!(result.status.success(), "consumer {mode} failed");
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

fn run(root: &Path, mode: &str) -> Result<Value> {
    let root = root.canonicalize()?;
    let rev = git(&root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let rev = rev.trim();
    git(&root, &["diff", "--quiet", "HEAD", "--"])
        .context("commit tracked changes before checking the consumer")?;
    let url = file_url(&root)?;
    let source = format!("git+{url}?rev={rev}#{rev}");
    let fixture = |name: &str| {
        git(
            &root,
            &["cat-file", "blob", &format!("{rev}:{FIXTURE}/{name}")],
        )
    };
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    ensure!(
        !dir.canonicalize()?.starts_with(&root),
        "use a temp directory outside the checkout"
    );
    git(dir, &["init", "--quiet", "--template="])?;
    fs::create_dir(dir.join("src"))?;
    fs::create_dir(dir.join("shaders"))?;
    for file in [
        "build.rs",
        "shaders/scene.hlsl",
        "src/main.rs",
        "src/desktop.rs",
        "src/figures.rs",
        "src/glb.rs",
        "src/layout.rs",
        "src/models.rs",
        "src/frames.rs",
        "src/reference.rs",
        "src/render.rs",
        "src/replay.rs",
    ] {
        fs::write(dir.join(file), fixture(file)?)?;
    }
    fs::write(
        dir.join("Cargo.toml"),
        manifest(&fixture("Cargo.toml")?, &url, rev)?,
    )?;
    fs::write(
        dir.join("Cargo.lock"),
        lock(&fixture("Cargo.lock")?, &source),
    )?;
    let platform = if cfg!(windows) {
        "x86_64-pc-windows-msvc"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    let meta = cargo(dir)
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            platform,
        ])
        .stderr(Stdio::inherit())
        .output()?;
    ensure!(
        meta.status.success(),
        "cannot resolve the locked Git consumer"
    );
    verify(&serde_json::from_slice(&meta.stdout)?, &source)?;
    ensure!(
        exercise(dir, "replay")? == "changed 2 scored 3",
        "missing independent project replay"
    );
    let mut check = client(dir, "check")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = serde_json::to_writer(
        check.stdin.take().context("missing check stdin")?,
        &json!({"version":1,"game":"buttons","observed":{"sample":true}}),
    );
    let reply = check.wait_with_output()?;
    sent?;
    let checked: Value = serde_json::from_slice(&reply.stdout)?;
    ensure!(
        reply.status.success()
            && checked["status"] == "ok"
            && checked["observed"]["outcome"] == "scored"
            && checked["observed"]["view"]["score"] == 2,
        "consumer check CLI failed"
    );
    ensure!(exercise(dir, "save")? == "saved 2 1", "missing save");
    let file = dir.join("checkpoint.bin");
    let saved = fs::read(&file)?;
    ensure!(saved == [1, 2, 0, 0, 0, 1], "unexpected checkpoint");
    ensure!(exercise(dir, "resume")? == "resumed 4 2", "resume mismatch");
    ensure!(fs::read(&file)? == saved, "resume changed the checkpoint");
    fs::write(&file, &saved[..5])?;
    let bad = client(dir, "resume").output()?;
    ensure!(
        bad.status.code() == Some(1)
            && String::from_utf8_lossy(&bad.stderr)
                .lines()
                .any(|line| line == "Error: invalid checkpoint")
            && fs::read(&file)? == saved[..5],
        "expected an explicit rejection of the truncated checkpoint without rewriting it"
    );
    ensure!(
        exercise(dir, "models")? == "sampled 2 rejected 12",
        "missing animated model checks"
    );
    let mut report = json!({
        "model_frames":null,
        "animated_models":2,
        "malformed_models_rejected":12,
        "format": "taktvale.consumer.v1",
        "truncated_rejected": true,
        "revision": rev,
        "mode": mode,
        "checkpoint_tick": 2,
        "resumed_tick": 4,
        "first_replay_change": 2,
        "changed_pixels": null,
        "presented": null,
        "heard_frames": null,
    });
    if mode != "portable" {
        let captured = exercise(dir, "warp")?;
        let changed = captured
            .strip_prefix("captured ")
            .context("missing capture")?
            .parse::<usize>()?;
        ensure!(changed > 0 && changed < 640 * 360, "invalid pixel count");
        report["changed_pixels"] = json!(changed);
        let frames: Value = serde_json::from_str(&exercise(dir, "frames")?)?;
        let movement: [usize; 2] = serde_json::from_value(frames["changed"].clone())?;
        let _: [[usize; 2]; 2] = serde_json::from_value(frames["outside_tolerance"].clone())?;
        ensure!(
            movement.iter().all(|n| (1001..=320 * 360).contains(n)),
            "missing model motion"
        );
        report["model_frames"] = frames;
    }
    if mode == "desktop" {
        ensure!(
            exercise(dir, "window")? == "presented",
            "missing presentation"
        );
        report["presented"] = json!(true);
        ensure!(exercise(dir, "sound")? == "heard 960", "missing sound");
        report["heard_frames"] = json!(960);
    }
    temp.close()?;
    Ok(report)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [root, mode] = args.as_slice() else {
        bail!("expected consumer CHECKOUT portable|warp|desktop")
    };
    let mode = mode.to_str().context("invalid mode")?;
    ensure!(
        matches!(mode, "portable" | "warp" | "desktop"),
        "unknown consumer mode"
    );
    ensure!(
        mode == "portable" || cfg!(all(windows, target_arch = "x86_64")),
        "warp and desktop require Windows x64"
    );
    println!("{}", run(Path::new(root), mode)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinning_preserves_feature_flags_and_registry_checksums() {
        let template = DIRECT
            .iter()
            .map(|name| format!("{name} = {{ path = \"../local\", features = [\"text\"] }}\n"))
            .collect::<String>();
        let pinned = manifest(&template, "file:///source", "abc").unwrap();
        assert_eq!(
            pinned
                .matches("git = \"file:///source\", rev = \"abc\", features = [\"text\"]")
                .count(),
            DIRECT.len()
        );
        assert!(!pinned.contains("path ="));
        assert!(manifest(&template.replace("taktvale-view", "unexpected"), "", "").is_err());
        assert!(manifest(&template.replace("path =", "path="), "", "").is_err());
        let registry = "name = \"third-party\"\nversion = \"1.0.0\"\nsource = \"registry+index\"\nchecksum = \"unchanged\"\n";
        let local = "name = \"taktvale-shaders\"\nversion = \"0.1.0\"\n";
        assert_eq!(
            lock(&format!("{local}{registry}"), "pinned"),
            format!("{local}source = \"pinned\"\n{registry}")
        );
    }

    #[test]
    fn rejects_stale_or_local_sources_and_game_dependencies() {
        let mut packages = vec![json!({"name": "outside-client","source": null})];
        for name in DIRECT {
            if cfg!(windows) || !WINDOWS.contains(&name) {
                packages.push(json!({"name":name,"source":"pinned"}));
            }
        }
        if cfg!(windows) {
            for name in INDIRECT {
                packages.push(json!({"name":name,"source":"pinned"}));
            }
        }
        let mut meta = json!({"packages":packages});
        verify(&meta, "pinned").unwrap();
        assert!(verify(&meta, "other").is_err());
        meta["packages"][1]["source"] = Value::Null;
        assert!(verify(&meta, "pinned").is_err());
        meta["packages"][1]["source"] = json!("pinned");
        meta["packages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"taktvale-action","source":"pinned"}));
        assert!(verify(&meta, "pinned").is_err());
    }

    #[test]
    fn reserved_path_bytes_do_not_change_the_revision() {
        if cfg!(windows) {
            let url = file_url(Path::new(r"\\?\C:\a b\#%\木")).unwrap();
            assert_eq!(url, "file:///C:/a%20b/%23%25/%E6%9C%A8");
            assert!(file_url(Path::new(r"\\?\UNC\server\share\repo")).is_err());
        } else {
            let url = file_url(Path::new("/a b/#?%/木")).unwrap();
            assert_eq!(url, "file:///a%20b/%23%3F%25/%E6%9C%A8");
        }
    }
}
