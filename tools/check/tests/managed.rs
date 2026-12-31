#![cfg(target_os = "linux")]

use anyhow::Result;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const CARGO: &str = r#"#!/usr/bin/env bash
set -euo pipefail
if [[ $1 = run && $7 = --bin && $8 = artifacts ]]; then
  [[ $3 = --manifest-path && $4 = */tools/check/Cargo.toml && $5 = --target-dir ]]
  [[ $6 = "$HOME/taktvale-phase1/artifact-tool" && $9 = -- ]]
  printf '%s\n' "$2" > "$HOME/bootstrap"
  shift 9
  exec "$ARTIFACTS" "$@"
fi
[[ $CARGO_BUILD_JOBS = 1 && $CARGO_TARGET_DIR = "$HOME"/'local builds'/taktvale-cargo-* ]]
[[ ! -v CARGO_BUILD_BUILD_DIR && ! -v CARGO_BUILD_TARGET_DIR ]]
printf '%s\n' "$1" >> "$HOME/steps"
printf '%s\0' "$CARGO_TARGET_DIR" "$@" > "$HOME/args"
printf 'object\n' >> "$CARGO_TARGET_DIR/cache"
if [[ -v AWAIT_INPUT ]]; then
  echo ready
  IFS= read -r -t 15 message
  printf '%s\n' "$message" >> "$CARGO_TARGET_DIR/cache"
fi
if [[ $1 = "$FAIL" ]]; then exit 42; fi
if [[ -v TAKTVALE_STAGE ]]; then
  [[ ! -e $TAKTVALE_STAGE ]]
  case "$TAKTVALE_STAGE" in
    */taktvale-stage-action-*/product-*) copy="fresh install"; kit=taktvale ;;
    */taktvale-stage-playkit-*/product-*) copy="install test"; kit=Taktvale ;;
    *) exit 23 ;;
  esac
  mkdir -p "$TAKTVALE_STAGE/$copy/$kit" "$TAKTVALE_STAGE/$kit" "$TAKTVALE_STAGE/dist"
  printf 'installed' > "$TAKTVALE_STAGE/$copy/$kit/bin"
  printf 'installed' > "$TAKTVALE_STAGE/$kit/bin"
  printf 'archive' > "$TAKTVALE_STAGE/dist/kit"
fi
printf 'child stdout\n'
"#;

struct Fixture {
    home: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let home = tempfile::tempdir()?;
        let root = home.path().join("local builds");
        fs::create_dir(&root)?;
        let revision = include_str!("../../../toolchain.lock")
            .lines()
            .find_map(|line| line.strip_prefix("RATTLE_REV="))
            .unwrap();
        assert!(revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit()));
        let phase = home.path().join("taktvale-phase1");
        let bootstrap = phase.join(revision).join("rattle/bootstrap");
        fs::create_dir_all(&bootstrap)?;
        fs::write(
            bootstrap.join("check-host.sh"),
            "exit \"$TEST_HOST_STATUS\"\n",
        )?;
        let bin = phase.join("bin");
        fs::create_dir_all(&bin)?;
        fs::write(bin.join("cargo"), CARGO)?;
        fs::set_permissions(bin.join("cargo"), fs::Permissions::from_mode(0o700))?;
        Ok(Self { home, root })
    }

    fn script(&self, file: &str, args: &[&str]) -> Command {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut cmd = Command::new("bash");
        cmd.current_dir(self.home.path())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.home.path())
            .env("ARTIFACTS", env!("CARGO_BIN_EXE_artifacts"))
            .env("CARGO_TARGET_DIR", self.home.path().join("shared"))
            .env("CARGO_BUILD_BUILD_DIR", self.home.path().join("shared"))
            .env("CARGO_BUILD_TARGET_DIR", self.home.path().join("shared"))
            .env("CARGO_BUILD_JOBS", "1")
            .env("TAKTVALE_ARTIFACT_ROOT", &self.root)
            .env("TAKTVALE_STAGE", self.home.path().join("unmanaged"))
            .env("TAKTVALE_BUILD_LANE", "test")
            .env("TAKTVALE_BUILD_KEY", "dev")
            .env("TEST_HOST_STATUS", "0")
            .env("FAIL", "")
            .arg(dir.join(file))
            .args(args);
        cmd
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.home.path().join(path)).unwrap()
    }

    fn args(&self) -> Vec<String> {
        self.read("args")
            .split_terminator('\0')
            .map(str::to_owned)
            .collect()
    }

    fn recover(&self, key: &str) -> Command {
        self.script(
            "check.sh",
            &[
                "artifacts",
                "recover",
                self.root.to_str().unwrap(),
                "cargo",
                "check-test",
                key,
            ],
        )
    }
}

fn passed(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn fast_rejects_invalid_arguments_before_setup() -> Result<()> {
    let f = Fixture::new()?;
    let failed = f.script("check.sh", &["fast", "one", "two"]).output()?;
    assert_eq!(failed.status.code(), Some(2));
    assert!(String::from_utf8(failed.stderr)?.contains("fast [BUNDLE]"));
    for path in ["missing", ".", ""] {
        let failed = f.script("check.sh", &["fast", path]).output()?;
        assert_eq!(failed.status.code(), Some(2));
        assert!(String::from_utf8(failed.stderr)?.contains("regular bundle file"));
    }
    assert!(!f.home.path().join("taktvale-phase1/run.lock").exists());
    Ok(())
}

#[test]
fn fast_forwards_the_bundle_and_job_limit_without_a_bootstrap() -> Result<()> {
    let f = Fixture::new()?;
    let root = f.home.path();
    let tools = root.join("tools");
    fs::create_dir(&tools)?;
    let script = tools.join("check.sh");
    fs::write(&script, include_str!("../../check.sh"))?;
    fs::write(
        root.join("toolchain.lock"),
        "RATTLE_REV=rev\nRATTLE_ASSET=checked.tar.gz\nNIGHTLY=test\nBAZEL_JOBS=8\n",
    )?;
    fs::write(
        tools.join("phase1.sh"),
        r#"lock="$HOME/taktvale-phase1/run.lock"
[[ /dev/fd/9 -ef "$lock" ]] || exit 81
if flock -n "$lock" true; then exit 82; fi
echo "$*" >> "$HOME/phases"
"#,
    )?;
    fs::write(root.join("-local bundle"), b"fixture")?;
    for (args, path) in [
        (&["fast"][..], "taktvale-phase1/downloads/checked.tar.gz"),
        (&["fast", "-local bundle"], "-local bundle"),
    ] {
        passed(
            f.script(script.to_str().unwrap(), args)
                .env("TAKTVALE_BAZEL_JOBS", "1")
                .output()?,
        );
        assert!(
            f.args().ends_with(&[
                "fast".into(),
                root.display().to_string(),
                root.join("taktvale-phase1/rev/rattle")
                    .display()
                    .to_string(),
                "1".into(),
                "--checked-bundle".into(),
                root.join(path).display().to_string(),
            ])
        );
    }
    assert_eq!(f.read("phases"), "bundle --locked\ncheck\n");
    Ok(())
}

#[test]
fn invalid_local_limits_stop_before_a_build() -> Result<()> {
    let f = Fixture::new()?;
    for jobs in ["0", "-1", "1.5"] {
        let failed = f
            .script("check.sh", &["fast", "bundle"])
            .env("TAKTVALE_BAZEL_JOBS", jobs)
            .output()?;
        assert_eq!(failed.status.code(), Some(2));
        assert!(String::from_utf8(failed.stderr)?.contains("TAKTVALE_BAZEL_JOBS"));
    }
    let failed = f
        .script("check.sh", &["quick"])
        .env("TAKTVALE_CPU_LIST", "invalid")
        .output()?;
    assert!(!failed.status.success());
    assert!(!f.home.path().join("bootstrap").exists());
    Ok(())
}

#[test]
fn quick_shares_one_generation_and_stops_at_the_first_failure() -> Result<()> {
    let f = Fixture::new()?;
    let failed = f
        .script("check.sh", &["quick"])
        .env("FAIL", "clippy")
        .output()?;
    assert_eq!(failed.status.code(), Some(42));
    assert_eq!(f.read("steps"), "fmt\nclippy\n");
    let dir = "local builds/taktvale-cargo-check-test/g-dev";
    assert!(
        f.read(&format!("{dir}/complete.json"))
            .contains("\"success\":false")
    );
    passed(f.script("check.sh", &["quick"]).output()?);
    assert_eq!(f.read("steps"), "fmt\nclippy\nfmt\nclippy\ntest\n");
    assert_eq!(f.read(&format!("{dir}/data/cache")), "object\n".repeat(5));
    assert!(!f.home.path().join("shared").exists());
    assert!(!f.home.path().join("unmanaged").exists());
    assert!(!f.home.path().join("taktvale-phase1/check-target").exists());
    let plan = f
        .script(
            "check.sh",
            &[
                "artifacts",
                "plan",
                f.root.to_str().unwrap(),
                "cargo",
                "check-test",
            ],
        )
        .output()?;
    let report: serde_json::Value = serde_json::from_slice(&plan.stdout)?;
    passed(plan);
    assert_eq!(report["applied"], false);
    assert_eq!(report["entries"][0]["key"], "dev");
    Ok(())
}

#[test]
fn unsupported_hosts_stop_before_cargo_or_a_worker() -> Result<()> {
    let f = Fixture::new()?;
    fs::write(f.home.path().join("bundle.tar.gz"), b"unchecked")?;
    for args in [
        &["accept", "worker"][..],
        &["test-worker", "worker"],
        &["demo", "worker"],
        &["replay", "worker", "log"],
        &["all"],
        &["combat"],
        &["fast"],
        &["fast", "bundle.tar.gz"],
    ] {
        let output = f
            .script("check.sh", args)
            .env("TEST_HOST_STATUS", "47")
            .output()?;
        assert_eq!(output.status.code(), Some(47), "{args:?}");
        assert!(!f.home.path().join("bootstrap").exists());
    }
    Ok(())
}

#[test]
fn standalone_download_does_not_lock_an_unrelated_parent_descriptor() -> Result<()> {
    let f = Fixture::new()?;
    let phase = Path::new(env!("CARGO_MANIFEST_DIR")).join("../phase1.sh");
    passed(
        Command::new("bash")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", f.home.path())
            .env("TEST_HOST_STATUS", "47")
            .arg("-c")
            .arg(
                r#"lock="$HOME/taktvale-phase1/run.lock"
exec 9>"$lock"
bash "$1" bundle
[[ $? == 47 ]] && flock -n "$lock" true"#,
            )
            .arg("fixture")
            .arg(phase)
            .output()?,
    );
    Ok(())
}

#[test]
fn prepare_checks_the_pinned_probe_before_extracting_or_downloading() -> Result<()> {
    let f = Fixture::new()?;
    let bin = f.home.path().join("taktvale-phase1/bin");
    let git = bin.join("git");
    fs::write(
        &git,
        r#"#!/usr/bin/env bash
if [[ $1 == --git-dir=source.git && $2 == show && $3 == *:rattle/bootstrap/check-host.sh ]]; then
  echo 'exit 47'
else
  touch "$HOME/unexpected"
  exit 42
fi
"#,
    )?;
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755))?;
    for name in ["make", "tar", "curl"] {
        fs::hard_link(&git, bin.join(name))?;
    }
    let output = f.script("phase1.sh", &["prepare", "source.git"]).output()?;
    assert_eq!(output.status.code(), Some(47));
    assert!(!f.home.path().join("unexpected").exists());
    Ok(())
}

#[test]
fn missing_setup_points_to_the_pinned_probe() -> Result<()> {
    let f = Fixture::new()?;
    fs::write(f.home.path().join("saved bundle"), b"unchecked")?;
    for args in [
        &["replay", "worker", "log"][..],
        &["fast", "saved bundle"],
        &["fast"],
        &["all"],
    ] {
        let empty = tempfile::tempdir()?;
        let output = f
            .script("check.sh", args)
            .env("HOME", empty.path())
            .output()?;
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8(output.stderr)?.contains("tools/phase1.sh prepare"));
    }
    Ok(())
}

#[test]
fn frozen_resolution_replay_and_reports_forward_literal_arguments() -> Result<()> {
    let f = Fixture::new()?;
    passed(f.script("check.sh", &["locks"]).output()?);
    assert_eq!(f.read("bootstrap"), "--locked\n");
    assert_eq!(f.args()[2], "--locked");
    passed(f.script("check.sh", &["locks", "--frozen"]).output()?);
    assert_eq!(f.read("bootstrap"), "--frozen\n");
    assert_eq!(f.args()[2], "--frozen");
    assert_eq!(f.args().last().unwrap(), "--frozen");
    let args = ["worker a", "log *.json", "0=ac"];
    passed(
        f.script("check.sh", &["replay", args[0], args[1], args[2]])
            .output()?,
    );
    assert!(f.args().ends_with(&args.map(String::from)));
    let report = f
        .script("check.sh", &["build-report", "inventory", "tree b"])
        .output()?;
    assert_eq!(report.stdout, b"child stdout\n");
    passed(report);
    assert_eq!(f.read("bootstrap"), "--frozen\n");
    assert!(f.args().ends_with(&["inventory".into(), "tree b".into()]));
    Ok(())
}

#[test]
fn installations_are_single_use_even_when_packagers_share_warm_builds() -> Result<()> {
    let f = Fixture::new()?;
    assert!(
        !f.script("check.sh", &["package", "--clean"])
            .output()?
            .status
            .success()
    );
    assert!(!f.root.join("taktvale-stage-action-test").exists());
    let pack = |key| {
        f.script("check.sh", &["package", "--clean", "ubuntu base.tar.gz"])
            .env("TAKTVALE_STAGE_KEY", key)
            .output()
    };
    let initial = pack("one")?;
    assert_eq!(initial.stdout, b"child stdout\n");
    passed(initial);
    let stage = f.root.join("taktvale-stage-action-test");
    let product = stage.join("product-one");
    assert!(f.args().ends_with(&[
        product.display().to_string(),
        "--clean".into(),
        "ubuntu base.tar.gz".into()
    ]));
    assert!(!pack("one")?.status.success());
    passed(pack("two")?);
    assert_eq!(
        f.read("local builds/taktvale-cargo-action-test/g-dev/data/cache"),
        "object\n".repeat(4)
    );
    for key in ["one", "two"] {
        let product = stage.join(format!("product-{key}"));
        assert!(product.join("dist/kit").is_file());
        assert!(product.join("taktvale/bin").is_file());
        assert!(!product.join("fresh install").exists());
        assert!(
            stage
                .join(format!("g-{key}/data/fresh install/taktvale/bin"))
                .is_file()
        );
    }

    let args = [
        "playkit",
        "alder-reach",
        "--settlement",
        "brief with spaces.json",
    ];
    passed(
        f.script("check.sh", &args)
            .env("TAKTVALE_STAGE_KEY", "alder")
            .output()?,
    );
    let stage = f.root.join("taktvale-stage-playkit-test");
    assert!(
        f.args()
            .iter()
            .any(|a| a.ends_with("/viewer/alder-reach/Cargo.toml"))
    );
    assert!(f.args().ends_with(&[
        args[2].into(),
        args[3].into(),
        stage.join("product-alder").display().to_string()
    ]));
    assert!(stage.join("product-alder/Taktvale/bin").is_file());
    assert!(
        stage
            .join("g-alder/data/install test/Taktvale/bin")
            .is_file()
    );
    Ok(())
}

#[test]
fn a_busy_installation_never_invalidates_the_build_receipt() -> Result<()> {
    let f = Fixture::new()?;
    let run = || f.script("check.sh", &["package"]);
    passed(run().output()?);
    let stage = f.root.join("taktvale-stage-action-test");
    let file = f
        .root
        .join("taktvale-cargo-action-test/g-dev/complete.json");
    let before = fs::read(&file)?;
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(stage.join("owner.lock"))?;
    lock.try_lock()?;
    assert!(!run().output()?.status.success());
    assert_eq!(fs::read(&file)?, before);
    assert_eq!(f.read("steps"), "test\nrun\n");
    passed(run().env("TAKTVALE_BUILD_LANE", "parallel").output()?);
    assert_eq!(fs::read(&file)?, before);
    drop(lock);

    let pin = file.with_file_name("KEEP");
    fs::write(&pin, "retain")?;
    assert!(
        !run()
            .env("TAKTVALE_STAGE_KEY", "failed")
            .output()?
            .status
            .success()
    );
    assert!(!stage.join("g-failed").exists());
    fs::remove_file(pin)?;

    let failed = run()
        .env("FAIL", "test")
        .env("TAKTVALE_STAGE_KEY", "failed")
        .output()?;
    assert_eq!(failed.status.code(), Some(42));
    assert!(!stage.join("product-failed").exists());
    assert_eq!(f.read("steps"), "test\nrun\ntest\nrun\ntest\n");
    for path in [file, stage.join("g-failed/complete.json")] {
        let record: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        assert_eq!(record["success"], false);
    }
    Ok(())
}

#[test]
fn after_killing_the_launcher_a_late_writer_cannot_touch_the_next_default_build() -> Result<()> {
    let f = Fixture::new()?;
    let quick = || {
        let mut cmd = f.script("check.sh", &["quick"]);
        cmd.env_remove("TAKTVALE_BUILD_KEY");
        cmd
    };
    // The fixture holds stdin open after the launcher dies. This lets the
    // second build finish before the old child writes its final bytes.
    let mut launcher = quick()
        .env("AWAIT_INPUT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = launcher.stdin.take().unwrap();
    let mut output = BufReader::new(launcher.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line)?;
    assert_eq!(line, "ready\n");
    let abandoned = PathBuf::from(&f.args()[0]);
    launcher.kill()?;
    launcher.wait()?;
    let key = abandoned
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .strip_prefix("g-")
        .unwrap();
    let busy = f.recover(key).arg("--writers-stopped").output()?;
    assert!(!busy.status.success());
    assert!(String::from_utf8_lossy(&busy.stderr).contains("may still be running"));
    passed(quick().output()?);
    let fresh = PathBuf::from(&f.args()[0]);
    assert_ne!(abandoned, fresh);
    input.write_all(b"late\n")?;
    output.read_to_string(&mut line)?;
    assert_eq!(
        fs::read_to_string(abandoned.join("cache"))?,
        "object\nlate\n"
    );
    let pending: serde_json::Value =
        serde_json::from_slice(&fs::read(abandoned.with_file_name("complete.json"))?)?;
    assert_eq!(pending["format"], "taktvale.pending.v1");
    passed(quick().output()?);
    assert_eq!(Path::new(&f.args()[0]), fresh);
    assert_eq!(
        fs::read_to_string(fresh.join("cache"))?,
        "object\n".repeat(6)
    );
    assert!(!f.recover(key).output()?.status.success());
    passed(f.recover(key).arg("--writers-stopped").output()?);
    passed(quick().output()?);
    assert_eq!(Path::new(&f.args()[0]), abandoned);
    assert_eq!(
        fs::read_to_string(abandoned.join("cache"))?,
        "object\nlate\nobject\nobject\nobject\n"
    );
    Ok(())
}

#[test]
fn a_terminal_interrupt_marks_failure_and_reuses_the_warm_cache() -> Result<()> {
    use std::os::unix::process::CommandExt;
    let f = Fixture::new()?;
    let quick = || f.script("check.sh", &["quick"]);
    passed(quick().output()?);
    let mut launcher = quick()
        .process_group(0)
        .env("AWAIT_INPUT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    // wait() normally closes stdin. Keep it open so the fixture cannot
    // exit because of EOF before the interrupt reaches its process group.
    let _input = launcher.stdin.take().unwrap();
    let mut output = BufReader::new(launcher.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line)?;
    assert_eq!(line, "ready\n");
    let group = format!("-{}", launcher.id());
    assert!(
        Command::new("kill")
            .args(["-INT", "--", &group])
            .status()?
            .success()
    );
    assert_eq!(launcher.wait()?.code(), Some(130));
    output.read_to_string(&mut line)?;
    let receipt: serde_json::Value = serde_json::from_str(
        &f.read("local builds/taktvale-cargo-check-test/g-dev/complete.json"),
    )?;
    assert_eq!(receipt["success"], false);
    assert_eq!(f.read("steps"), "fmt\nclippy\ntest\nfmt\n");
    passed(quick().output()?);
    assert_eq!(
        f.read("local builds/taktvale-cargo-check-test/g-dev/data/cache"),
        "object\n".repeat(7)
    );
    Ok(())
}
