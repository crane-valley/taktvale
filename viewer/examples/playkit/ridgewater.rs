//! A local capture kit. All measurements below run through the installed
//! executable with its own observation, without a compiler or developer paths.
use super::*;

const EXE: &str = "taktvale-ridgewater";
const HISTORY: &str = "5706b130e4f482bdd39a0c0b5e766db1b1b3602df882904db7f0ed867a1b969b";
const LAUNCHERS: [(&str, &str); 3] = [
    ("Start", "shoot dusk.rwv river-bank.json"),
    ("Short Trail", "shoot dusk.rwv three-moments.json"),
    ("Retake", "photo dusk.rwv camera.json"),
];

fn query(dir: &Path, args: &[&str]) -> Result<Value> {
    let data = run(payload::client(dir, EXE)
        .args(args)
        .env_remove("TAKTVALE_DXC"))?;
    let body: Value = serde_json::from_slice(&data)?;
    ensure!(body["ok"] != false, "Field camera failed with {body}");
    Ok(body)
}

fn initial_script(dir: &Path) -> Result<Vec<u8>> {
    // A second parse and serialization can change decimal spellings in the
    // editable camera even when they describe the same float on the GPU.
    run(payload::client(dir, EXE)
        .args(["compose", "dusk.rwv", "river-bank.json"])
        .env_remove("TAKTVALE_DXC"))
}

fn launcher(args: &str) -> String {
    format!(
        r#"@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
set "RANDOM="
set "ALBUM=Ridgewater-%RANDOM%-%RANDOM%"
.\taktvale-ridgewater.exe {args} "%ALBUM%" || goto fail
.\taktvale-ridgewater.exe audit "%ALBUM%" || goto fail
echo Open %ALBUM%\index.html
if not defined TAKTVALE_NO_OPEN start "" "%ALBUM%\index.html"
exit /b 0
:fail
if not defined TAKTVALE_NO_OPEN pause
exit /b 1
"#
    )
    .replace('\n', "\r\n")
}

fn player() -> String {
    r#"@echo off
setlocal DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
set "RANDOM="
set "TRIP=Trail-%RANDOM%-%RANDOM%"
set "MODE="
if defined TAKTVALE_FINDER_SMOKE set "MODE=--smoke field-trip.json"
.\taktvale-ridgewater.exe play dusk.rwv three-moments.json "%TRIP%" %MODE% || goto fail
if not exist "%TRIP%\Album\manifest.json" goto journal
.\taktvale-ridgewater.exe audit "%TRIP%\Album" || goto fail
if not defined TAKTVALE_NO_OPEN start "" "%TRIP%\Album\index.html"
exit /b 0
:journal
echo Saved your journal in %TRIP%.
echo Resume with .\taktvale-ridgewater.exe play %TRIP%\route.rwv %TRIP%\brief.json NewTrip --resume %TRIP%\inputs.json
if not defined TAKTVALE_NO_OPEN pause
exit /b 0
:fail
if not defined TAKTVALE_NO_OPEN pause
exit /b 1
"#.replace('\n',"\r\n")
}

fn check_take(proof: &Value) -> Result<()> {
    ensure!(
        proof["record"]["history_sha256"] == HISTORY
            && proof["assignment"]["subject"] == 2148008960u64
            && proof["assignment"]["matched"].as_array().is_some_and(|r| r
                .iter()
                .map(|f| f["tick"].as_u64())
                .eq([0, 12, 36, 108, 138, 205].map(Some))),
        "Unexpected river bank activity"
    );
    Ok(())
}

pub(super) fn install(root: &Path, dir: &Path) -> Result<Value> {
    fs::copy(
        root.join("action/examples/ridgewater.json"),
        dir.join("ridgewater.json"),
    )?;
    for name in ["river-bank.json", "three-moments.json", "field-trip.json"] {
        fs::copy(
            root.join("viewer/ridgewater/examples").join(name),
            dir.join(name),
        )?;
    }
    fs::write(dir.join("Play.cmd"), player())?;
    fs::write(dir.join("START-HERE.md"), include_str!("RIDGEWATER.md"))?;
    for (name, args) in LAUNCHERS {
        fs::write(dir.join(format!("{name}.cmd")), launcher(args))?;
    }
    let view = query(
        dir,
        &["reference", "ridgewater.json", "0", "0", "205", "dusk.rwv"],
    )?;
    fs::write(dir.join("camera.json"), initial_script(dir)?)?;
    let check = query(
        dir,
        &["check", "dusk.rwv", "camera.json", "river-bank.json"],
    )?;
    check_take(&check)?;
    Ok(json!({"record":view["record"],"assignment":check["assignment"]}))
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let verified = query(dir, &["verify", "dusk.rwv"])?;
    ensure!(
        verified["verified_against_plan"] == true
            && verified["record"]["history_sha256"] == HISTORY,
        "Installed observation mismatch"
    );
    ensure!(
        initial_script(dir)? == fs::read(dir.join("camera.json"))?,
        "Installed camera mismatch"
    );
    check_take(&query(
        dir,
        &["check", "dusk.rwv", "camera.json", "river-bank.json"],
    )?)?;
    let run = query(
        dir,
        &[
            "practice",
            "dusk.rwv",
            "three-moments.json",
            "field-trip.json",
        ],
    )?;
    ensure!(
        run["complete"] == true
            && run["accepted"] == 3
            && run["attempts"][1]["verdict"] == "early"
            && run["camera"]["cues"][2]["fov_y"] == 42.,
        "Installed field journal mismatch"
    );
    let short = query(dir, &["compose", "dusk.rwv", "three-moments.json"])?;
    ensure!(
        short["cues"].as_array().is_some_and(|r| r
            .iter()
            .map(|f| f["tick"].as_u64())
            .eq([0, 6, 84].map(Some))),
        "Short assignment mismatch"
    );
    let proof = out.join("installed field album");
    let path = proof.to_str().context("Expected Unicode album path")?;
    query(dir, &["shoot", "dusk.rwv", "three-moments.json", path])?;
    let audit = query(dir, &["audit", path])?;
    ensure!(
        audit["verified_pixels"] == 1280 * 720 * 3
            && audit["assignment"]["subject"] == 2148008960u64
            && audit["record"]["history_sha256"] == HISTORY,
        "Unexpected installed album"
    );
    let mut edit = short;
    edit["cues"] = json!([edit["cues"][2]]);
    edit["cues"][0]["fov_y"] = json!(48);
    let wide = out.join("installed wide.json");
    fs::write(&wide, serde_json::to_vec_pretty(&edit)?)?;
    let retake = out.join("installed wide");
    let target = retake.to_str().context("Expected Unicode retake path")?;
    query(
        dir,
        &[
            "photo",
            "dusk.rwv",
            wide.to_str().context("Expected Unicode camera path")?,
            target,
        ],
    )?;
    let diff = query(dir, &["compare", path, target])?;
    ensure!(
        diff["changed_images"] == 1
            && diff["matching_shots"] == 1
            && diff["matches"][0]["before"] == 3
            && diff["matches"][0]["camera_edits"] == json!(["fov_y"])
            && diff["matches"][0]["tick"] == 84,
        "The installed retake lost its subject or lens edit"
    );
    fs::write(
        out.join("installed retake.json"),
        serde_json::to_vec_pretty(&diff)?,
    )?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn select_the_camera_on_its_own() {
        let args = ["--ridgewater".into(), "Outdoor Kit".into()];
        let (_, product) = request(&args).unwrap();
        assert!(matches!(product, Product::Ridgewater) && product.native());
        assert!(request(&["--ridgewater".into(), "--studio".into()]).is_err());
        assert!(request(&["--ridgewater".into(), "--mesh".into(), "Output".into()]).is_err());
        assert!(
            player().contains("play dusk.rwv three-moments.json")
                && player().contains("--resume")
                && player().contains("--smoke field-trip.json")
        );
        for (_, args) in LAUNCHERS {
            let cmd = launcher(args);
            assert!(
                cmd.contains("DisableDelayedExpansion\r\n")
                    && cmd.contains("audit \"%ALBUM%\" || goto fail\r\n")
                    && cmd.contains("TAKTVALE_NO_OPEN")
            );
        }
    }
}
