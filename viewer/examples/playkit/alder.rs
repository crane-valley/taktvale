//! A self-contained, editable settlement for the native Alder Reach player.
use super::*;

const EXE: &str = "taktvale-alder";
const BRIEF: &str = "settlement.json";
const CAMERAS: &str = "cameras.json";

pub(super) struct Source {
    pub brief: PathBuf,
    pub cameras: PathBuf,
}

fn query(dir: &Path, args: &[&str]) -> Result<Value> {
    let bytes = run(payload::client(dir, EXE)
        .args(args)
        .env_remove("TAKTVALE_DXC"))?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn check(dir: &Path) -> Result<Value> {
    let report = query(dir, &["cameras", "end", CAMERAS, "--brief", BRIEF])?;
    let cursor = report["cursor"]
        .as_u64()
        .context("Missing settlement count")?;
    ensure!(
        cursor > 0 && report["inputs"] == cursor,
        "Use a brief with at least one playable input"
    );
    let views = report["cameras"].as_object().context("No cameras")?;
    ensure!(!views.is_empty(), "Expected at least one settlement camera");
    Ok(
        json!({"inputs":cursor,"state":report["world"]["state"],"shots":views.len(),
        "size":report["size"],"brief_sha256":hash(&dir.join(BRIEF))?,"cameras_sha256":hash(&dir.join(CAMERAS))?}),
    )
}

const LAUNCHERS: &[(&str, &str)] = &[
    (
        "Host",
        r#"if exist "Cooperative\" goto resume
.\taktvale-alder.exe host 127.0.0.1:42730 Cooperative --brief settlement.json || goto fail
exit /b 0
:resume
.\taktvale-alder.exe rehost 127.0.0.1:42730 Cooperative || goto fail"#,
    ),
    (
        "Builder 2",
        r#".\taktvale-alder.exe join 127.0.0.1:42730 2 || goto fail"#,
    ),
    (
        "Builder 3",
        r#".\taktvale-alder.exe join 127.0.0.1:42730 3 || goto fail"#,
    ),
    (
        "Builder 4",
        r#".\taktvale-alder.exe join 127.0.0.1:42730 4 || goto fail"#,
    ),
    (
        "Watch",
        r#".\taktvale-alder.exe --fps 30 join 127.0.0.1:42730 watch || goto fail"#,
    ),
    (
        "Start",
        r#".\taktvale-alder.exe --light dusk demo --brief settlement.json || goto fail"#,
    ),
    (
        "Play",
        r#".\taktvale-alder.exe play --brief settlement.json || goto fail"#,
    ),
    (
        "Village",
        r#"if exist "Village\" goto resume
.\taktvale-alder.exe new Village --brief settlement.json || goto fail
exit /b 0
:resume
.\taktvale-alder.exe resume Village || goto fail"#,
    ),
    (
        "Photos",
        r#"set "RANDOM="
set "ALBUM=Alder-%RANDOM%-%RANDOM%"
.\taktvale-alder.exe --light dusk shots end cameras.json "%ALBUM%" --brief settlement.json || goto fail
.\taktvale-alder.exe verify "%ALBUM%" cameras.json --brief settlement.json || goto fail
echo Verified %ALBUM%"#,
    ),
];

fn launcher(commands: &str) -> String {
    format!(
        r#"@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
{commands}
exit /b 0
:fail
if not defined TAKTVALE_NO_OPEN pause
exit /b 1
"#
    )
    .replace('\n', "\r\n")
}

pub(super) fn install(root: &Path, dir: &Path, source: Option<Source>) -> Result<Value> {
    let example = source.is_none();
    let source = source.unwrap_or_else(|| Source {
        brief: root.join("action/examples/hearthstead.json"),
        cameras: root.join("viewer/cameras/hearthstead.json"),
    });
    fs::write(dir.join(BRIEF), payload::bounded(&source.brief, 131072)?)?;
    fs::write(dir.join(CAMERAS), payload::bounded(&source.cameras, 16384)?)?;
    let report = check(dir)?;
    if example {
        ensure!(
            report["inputs"] == 83
                && report["shots"] == 2
                && report["state"]
                    == "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d",
            "Hearthstead has changed"
        );
    }
    for (name, body) in LAUNCHERS {
        fs::write(dir.join(format!("{name}.cmd")), launcher(body))?;
    }
    fs::write(dir.join("START-HERE.md"), include_str!("HEARTHSTEAD.md"))?;
    Ok(report)
}

fn committed(mut report: Value) -> Result<Value> {
    // A reopened world can use a newer checkpoint than its original writer.
    let opened = report
        .as_object_mut()
        .and_then(|obj| obj.remove("opened"))
        .context("Missing settlement open report")?;
    let checkpoint = opened["checkpoint"]
        .as_u64()
        .context("Missing checkpoint")?;
    let replayed = opened["replayed"]
        .as_u64()
        .context("Missing replay count")?;
    let ordinal = report["ordinal"]
        .as_u64()
        .context("Missing settlement ordinal")?;
    ensure!(
        report["requires_reopen"] == false
            && checkpoint
                .checked_add(replayed)
                .is_some_and(|n| n <= ordinal),
        "Invalid settlement open report"
    );
    Ok(report)
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let kit: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    ensure!(
        kit["alder_reach"] == check(dir)?,
        "Settlement changed after installation"
    );
    let plan = out.join("settlement-plan.json");
    let save = out.join("host check");
    fs::write(
        &plan,
        serde_json::to_vec(&query(dir, &["plan", "--brief", BRIEF])?)?,
    )?;
    let built: Value = serde_json::from_slice(&run(payload::client(dir, "taktvale-camp")
        .arg("upgrade")
        .arg(&plan)
        .arg(&save))?)?;
    let restored: Value = serde_json::from_slice(&run(payload::client(dir, "taktvale-camp")
        .arg("inspect")
        .arg(&save))?)?;
    ensure!(
        committed(built)? == committed(restored.clone())?
            && restored["cursor"] == kit["alder_reach"]["inputs"]
            && restored["world"]["state"] == kit["alder_reach"]["state"],
        "Packaged host could not replay the player's village"
    );
    for (name, body) in LAUNCHERS {
        ensure!(
            fs::read_to_string(dir.join(format!("{name}.cmd")))? == launcher(body),
            "Invalid launcher"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_diagnostics_can_change_but_the_settlement_cannot() -> Result<()> {
        let mut report = json!({"ordinal":124,"opened":{"checkpoint":0,"replayed":0},"requires_reopen":false,"tip":"original"});
        let original = committed(report.clone())?;
        report["opened"] = json!({"checkpoint":96,"replayed":28});
        assert_eq!(committed(report.clone())?, original);
        report["tip"] = json!("different");
        assert_ne!(committed(report.clone())?, original);
        report["opened"]["replayed"] = json!(29);
        assert!(committed(report).is_err());
        Ok(())
    }
    #[test]
    fn sources_do_not_enter_shell_commands() -> Result<()> {
        let path = "Brass & Bean (2)!.json";
        let args = [
            "--settlement",
            path,
            "--cameras",
            "Spring path.json",
            "New output",
        ]
        .map(std::ffi::OsString::from);
        let (dir, product) = request(&args)?;
        assert_eq!(dir, Path::new("New output"));
        let Product::Alder(Some(s)) = product else {
            bail!("Missing settlement")
        };
        assert_eq!(s.brief, PathBuf::from(path));
        assert_eq!(s.cameras, PathBuf::from("Spring path.json"));
        for (_, commands) in LAUNCHERS {
            let script = launcher(commands);
            assert!(!script.contains(path));
            assert!(script.contains("DisableDelayedExpansion\r\n"));
            assert!(script.contains("goto fail\r\n"));
        }
        Ok(())
    }
}
