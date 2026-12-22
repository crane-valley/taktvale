//! Optional attack authoring lesson for the standalone Bellback player.
use super::*;

const TOOL: &str = "taktvale-strike";
const BEFORE: &str = "Lesson/result/before.json";
const AFTER: &str = "Lesson/result/after.json";
const LAUNCHERS: [(&str, &str); 4] = [
    ("Before", "--save Lesson\\result\\before.json watch 965"),
    ("After", "--save Lesson\\result\\after.json watch 965"),
    (
        "Play Repair",
        "--save Lesson\\result\\after.json play 946 New-Run-%RANDOM%-%RANDOM%.json",
    ),
    ("Try Blade", "--save %take%\\after.json watch 965"),
];

fn launch(name: &str, args: &str) -> String {
    let mut cmd = String::from(
        "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\nset \"RANDOM=\"\r\n",
    );
    if name == "Try Blade" {
        cmd.push_str(concat!(
            "set \"take=Blade-%RANDOM%-%RANDOM%\"\r\n",
            ".\\taktvale-strike.exe bake Lesson\\project %take%\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n",
            "echo Open %take%\\index.html to compare the two paths.\r\n"
        ));
    }
    cmd.push_str(&format!(".\\taktvale-bellback.exe --scene fighters.json {args} >nul\r\nif errorlevel 1 (pause & exit /b 1)\r\n"));
    cmd
}

fn strike(cmd: &mut Command) -> Result<Value> {
    let output = cmd.env_remove("TAKTVALE_DXC").output()?;
    let v: Value = serde_json::from_slice(&output.stdout).context("Expected a strike report")?;
    ensure!(
        output.status.success() && v["ok"] == true,
        "Workshop command failed: {}",
        v["error"]
    );
    Ok(v)
}

pub(super) fn install(root: &Path, dir: &Path, out: &Path) -> Result<Value> {
    let trial = out.join("probe heights");
    let low = out.join("probe miss");
    let edge = strike(
        payload::client(dir, TOOL)
            .args(["edge", "heavy"])
            .arg(&trial)
            .arg("original.json"),
    )?;
    ensure!(
        edge["edge"]["boundary"] == 965 && edge["edge"]["outside_strike"]["zone"] == "shell",
        "Contact fixture moved"
    );
    strike(
        payload::client(dir, TOOL)
            .arg("bake")
            .arg(trial.join("outside"))
            .arg(&low),
    )?;
    let study = strike(
        payload::client(dir, TOOL)
            .args(["aim", "965", "0", "crown", "Lesson"])
            .arg(low.join("after.json")),
    )?;
    ensure!(
        study["proposal"]["by"] == 1 && study["confirmed"]["candidate"]["damage"] == 42,
        "Unexpected lesson correction"
    );
    fs::copy(
        root.join("viewer/examples/playkit/WORKSHOP.md"),
        dir.join("WORKSHOP.md"),
    )?;
    for (name, args) in LAUNCHERS {
        fs::write(dir.join(format!("{name}.cmd")), launch(name, args))?;
    }
    Ok(
        json!({"version":1,"tool":TOOL,"study":"Lesson/aim.json","project":"Lesson/project/strike.json",
        "before":BEFORE,"after":AFTER,"boundary":965,"slot":0,"zone":"crown"}),
    )
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let read =
        |name: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(dir.join(name))?)?) };
    let known = read("Lesson/aim.json")?;
    let result = read("Lesson/result/report.json")?;
    ensure!(
        result["comparison"]["before"]["guardian_hp"] == 1
            && result["comparison"]["after"]["stage"] == "won"
            && result["changed_samples"] == json!([1]),
        "Unexpected outcome"
    );
    for (file, zone, amount, remaining, key) in [
        (BEFORE, "shell", 21, 504, "source_trace"),
        (AFTER, "crown", 42, 483, "result_trace"),
    ] {
        let event: Value =
            serde_json::from_slice(&run(payload::client(dir, "taktvale-bellback")
                .args(["--scene", "fighters.json", "--save", file, "inspect", "965"])
                .env_remove("TAKTVALE_DXC"))?)?;
        ensure!(
            event["take"]["trace"] == known[key]
                && event["fight"]["boss"]["hp"] == remaining
                && event["impacts"][0]["kind"] == zone
                && event["checks"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["candidate"]["attacker"] == 0
                        && r["candidate"]["zone"] == zone
                        && r["candidate"]["damage"] == amount
                        && r["result"] == "hit")),
            "Installed player disagrees at the contact"
        );
    }
    let scratch = out.join("extracted repair");
    let solution = strike(
        payload::client(dir, TOOL)
            .args(["aim", "965", "0", "crown"])
            .arg(&scratch)
            .arg(BEFORE),
    )?;
    ensure!(solution == known, "Installed correction changed");
    let baked = out.join("new blade");
    strike(
        payload::client(dir, TOOL)
            .args(["bake", "Lesson/project"])
            .arg(&baked),
    )?;
    for leaf in [
        "before.json",
        "after.json",
        "guide.json",
        "report.json",
        "index.html",
    ] {
        let hash1 = hash(&dir.join("Lesson/result").join(leaf))?;
        ensure!(
            hash1 == hash(&baked.join(leaf))? && hash1 == hash(&scratch.join("result").join(leaf))?,
            "Baked lesson changed: {leaf}"
        );
    }
    field_lesson(dir, out)
}

fn field_lesson(dir: &Path, out: &Path) -> Result<()> {
    let player = || payload::client(dir, "taktvale-bellback");
    let heights = out.join("field paths");
    let low = out.join("field fixed");
    let miss = out.join("field extended");
    let repair = out.join("field correction");
    let project = out.join("field return");
    strike(
        payload::client(dir, TOOL)
            .args(["edge", "heavy"])
            .arg(&heights)
            .arg("Cinder Bend/Reference/save.json"),
    )?;
    let held = strike(
        payload::client(dir, TOOL)
            .arg("bake")
            .arg(heights.join("outside"))
            .arg(&low),
    )?;
    let guided = strike(
        player()
            .args(["project", "weapon", "Cinder Bend/Source"])
            .arg(&low)
            .arg(&miss),
    )?;
    ensure!(
        held["comparison"]["after"]["guardian_hp"] == 14
            && held["world"]["world_tick"] == "9007199254741907"
            && guided["weapon"]["fixed_inputs"]["boundary"] == 1663
            && guided["take"]["expedition_end"] == 1701,
        "Field path replay changed"
    );
    let fixed = strike(
        payload::client(dir, TOOL)
            .args(["aim", "917", "0", "crown"])
            .arg(&repair)
            .arg(miss.join("save.json")),
    )?;
    let applied = strike(
        player()
            .args(["project", "weapon"])
            .arg(&miss)
            .arg(repair.join("result"))
            .arg(&project),
    )?;
    let checked = strike(player().args(["project", "verify"]).arg(&project))?;
    ensure!(
        fixed["proposal"]["by"] == 1
            && fixed["confirmed"]["candidate"]["damage"] == 42
            && applied["take"] == checked["take"]
            && checked["take"]["expedition_end"] == 1663
            && checked["take"]["world"]["world_tick"] == "9007199254742653",
        "Installed repair changed the field guide"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    #[test]
    fn separate_authoring_from_the_player_and_protect_the_example() {
        let args = |s: &[&str]| s.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(matches!(
            request(&args(&["--bellback-workshop", "new folder"])),
            Ok((_, Product::Workshop))
        ));
        assert!(matches!(
            request(&args(&["--bellback", "folder"])),
            Ok((_, Product::Bellback))
        ));
        assert!(Product::Workshop.native());
        for bad in [
            vec!["--bellback-workshop"],
            vec!["--bellback-workshop", "--studio"],
            vec!["--bellback-workshop", "", "extra"],
            vec!["--studio", "--bellback-workshop", "kit"],
        ] {
            assert!(request(&args(&bad)).is_err());
        }
        let mut names = std::collections::BTreeSet::new();
        for (name, args) in LAUNCHERS {
            let script = launch(name, args);
            assert!(names.insert(name.to_ascii_lowercase()));
            assert!(script.contains("DisableDelayedExpansion"));
            assert!(script.contains(".\\taktvale-bellback.exe --scene fighters.json"));
            assert_eq!(
                script.contains("bake Lesson\\project %take%"),
                name == "Try Blade"
            );
            assert_eq!(script.contains("New-Run-%RANDOM%"), name == "Play Repair");
            assert!(!script.contains("bake Lesson\\project Lesson"));
        }
    }
}
