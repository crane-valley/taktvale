//! A native trail and court player with the editable mission and reference journal.
use super::*;
use taktvale_action::frontier::compose;
pub(super) mod cooked;
mod field;

const EXE: &str = "taktvale-bellback";
const LAUNCH: [(&str, &str); 25] = [
    ("Journey", "watch"),
    ("Hike", "play Trek-%RANDOM%-%RANDOM%.json"),
    ("Hike Host", "host 4259 2 Trek-Host-%RANDOM%-%RANDOM%.json"),
    ("Hike Join", "join 4259 1 Trek-Guest-%RANDOM%-%RANDOM%.json"),
    (
        "Hike Partner",
        "join 4259 1 Trek-Partner-%RANDOM%-%RANDOM%.json --guide",
    ),
    ("Field Album", "album Trail-%RANDOM%-%RANDOM%"),
    ("Motion", "clip strike.json Motion-%RANDOM%-%RANDOM%"),
    ("Gather", "clip forage.json Pickup-%RANDOM%-%RANDOM%"),
    (
        "Harvest Study",
        "compare gather.json harvest.json Harvest-%RANDOM%-%RANDOM%",
    ),
    ("Attack", "clip attack.json Attack-%RANDOM%-%RANDOM%"),
    ("Recoil", "clip recoil.json Recoil-%RANDOM%-%RANDOM%"),
    ("Escape", "evade recoil 3 Escape-%RANDOM%-%RANDOM%"),
    ("Guardian", "watch gather-force"),
    ("Sweep", "clip sweep.json Sweep-%RANDOM%-%RANDOM%"),
    ("Slam", "clip slam.json Slam-%RANDOM%-%RANDOM%"),
    ("Play", "play MyRun-%RANDOM%-%RANDOM%.json"),
    ("Host", "host 4258 2 Host-%RANDOM%-%RANDOM%.json"),
    ("Join", "join 4258 1 Guest-%RANDOM%-%RANDOM%.json"),
    (
        "Partner",
        "join 4258 1 Partner-%RANDOM%-%RANDOM%.json --guide",
    ),
    (
        "Counter",
        "compare commit.json evade.json Counter-%RANDOM%-%RANDOM%",
    ),
    ("Start", "watch"),
    ("First Contact", "watch flare"),
    ("Album", "album Album-%RANDOM%-%RANDOM%"),
    ("Contact Zones", "zones flare Zones-%RANDOM%-%RANDOM%.png"),
    ("Watch Original", "watch"),
];

fn preset(label: &str) -> &'static str {
    if label.starts_with("Hike")
        || matches!(
            label,
            "Journey" | "Field Album" | "Harvest Study" | "Motion" | "Gather"
        )
    {
        "trail"
    } else if matches!(label, "Attack" | "Recoil" | "Escape") {
        "fighters"
    } else if matches!(label, "Guardian" | "Sweep" | "Slam") {
        "guardian"
    } else {
        "dusk"
    }
}

fn script(label: &str, args: &str) -> String {
    let scene = preset(label);
    let source = if matches!(
        label,
        "Watch Original" | "Counter" | "Harvest Study" | "Escape"
    ) {
        "--save original.json"
    } else {
        "--brief cold-signal.json"
    };
    command(&format!("--scene {scene}.json {source}"), args)
}

fn command(input: &str, args: &str) -> String {
    format!(
        concat!(
            "@echo off\r\nsetlocal DisableDelayedExpansion\r\ncd /d \"%~dp0\" || exit /b 1\r\n",
            "set \"RANDOM=\"\r\n.\\taktvale-bellback.exe {} {} >nul\r\n",
            "if errorlevel 1 (pause & exit /b 1)\r\n"
        ),
        input, args
    )
}

pub(super) fn install(root: &Path, stage: &Path) -> Result<Value> {
    let brief = compose::example().map_err(anyhow::Error::msg)?;
    fs::write(
        stage.join("cold-signal.json"),
        serde_json::to_vec_pretty(&brief)?,
    )?;
    let tape = compose::compose(brief.mission, &brief.sheet)
        .map_err(|e| anyhow::anyhow!("Invalid installed brief: {}", json!(e)))?
        .save;
    fs::write(stage.join("original.json"), serde_json::to_vec(&tape)?)?;
    for name in [
        "dusk.json",
        "guardian.json",
        "sweep.json",
        "slam.json",
        "fighters.json",
        "attack.json",
        "recoil.json",
        "trail.json",
        "commit.json",
        "evade.json",
        "harvest.json",
        "gather.json",
        "strike.json",
        "forage.json",
        "arrival.json",
    ] {
        fs::copy(
            root.join("viewer/bellback/examples").join(name),
            stage.join(name),
        )?;
    }
    fs::copy(
        root.join("viewer/examples/playkit/BELLBACK.md"),
        stage.join("START-HERE.md"),
    )?;
    for (name, args) in LAUNCH {
        fs::write(stage.join(format!("{name}.cmd")), script(name, args))?;
    }
    let project = field::install(root, stage)?;
    Ok(
        json!({"version":1,"project":project,"scene":"dusk.json","expedition":"trail.json","brief":"cold-signal.json",
        "save":"original.json","trace":tape.trace,"renderer":"d3d12"}),
    )
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    field::exercise(dir, out)?;
    let inspect = |scene: &str, args: &[&str]| -> Result<Value> {
        let data = run(payload::client(dir, EXE)
            .args(["--scene", scene])
            .args(args)
            .env_remove("TAKTVALE_DXC"))?;
        Ok(serde_json::from_slice(&data)?)
    };
    let query = |args: &[&str]| inspect("dusk.json", args);
    let journey = |args: &[&str]| inspect("trail.json", args);
    let trail = journey(&["--save", "original.json", "plan"])?;
    let home = journey(&["--brief", "cold-signal.json", "inspect", "home"])?;
    let fire = journey(&["--save", "original.json", "inspect", "hearth"])?;
    ensure!(
        trail == journey(&["--brief", "cold-signal.json", "plan"])?
            && trail["shots"]
                .as_array()
                .is_some_and(|list| list.len() == 9 && list.iter().all(|s| s["status"] == "ready"))
            && home["boundary"] == 1624
            && home["expedition"]["camp"]["delivered"] == true
            && home["trace"] == trail["take"]["trace"]
            && fire["boundary"] == 495
            && fire["expedition"]["stage"] == "explore"
            && fire["expedition"]["camp"]["fire"] == true
            && fire["impacts"] == json!([]),
        "Installed expedition inputs diverged"
    );
    let pickup = journey(&["--save", "original.json", "inspect", "137"])?;
    ensure!(
        pickup["expedition"]["pickups"]
            .as_array()
            .is_some_and(|items| items.iter().any(|a| a["slot"] == 0
                && a["kind"] == "timber"
                && a["acquired"] == 137
                && a["phase"] == "lift"
                && a["item_m"].is_array())),
        "Missing first timber pickup"
    );
    for (clip, anchor) in [
        ("strike.json", 965),
        ("forage.json", 137),
        ("arrival.json", 1624),
    ] {
        let plan = journey(&["--brief", "cold-signal.json", "clip-plan", clip])?;
        let index = plan["anchor_index"]
            .as_u64()
            .context("Missing clip marker")? as usize;
        ensure!(
            plan["frames"][index]["boundary"] == anchor
                && plan["event_boundary"] == anchor
                && plan["frames"][index]["offset_ticks"] == 0
                && plan["take"] == trail["take"],
            "Motion recipe {clip} drifted"
        );
    }
    let start_path = out.join("trail entry.json");
    let start = start_path
        .to_str()
        .context("Expected Unicode output path")?;
    let late_path = out.join("delayed gather.json");
    let late = late_path.to_str().context("Expected Unicode output path")?;
    let departure = journey(&["--brief", "cold-signal.json", "entry", start])?;
    let delayed = journey(&["--save", "original.json", "branch", "harvest.json", late])?;
    let actual = journey(&["--save", late, "inspect", "smithy"])?;
    let sample_path = out.join("source pickup.json");
    let sample = sample_path
        .to_str()
        .context("Expected Unicode output path")?;
    let extract = journey(&[
        "--save",
        "original.json",
        "extract",
        "0",
        "gather",
        "-1",
        "25",
        sample,
    ])?;
    ensure!(
        extract["from"] == 136
            && extract["steps"] == 3
            && serde_json::from_slice::<Value>(&fs::read(sample)?)?
                == serde_json::from_slice::<Value>(&fs::read(dir.join("gather.json"))?)?,
        "Installed extraction diverged"
    );
    let diff = journey(&["--save", "original.json", "diff", sample, "harvest.json"])?;
    ensure!(
        diff["left"]["report"]["end"]["trace"] == trail["take"]["trace"]
            && diff["right"]["report"] == delayed
            && diff["inputs"]["after"]["different_by_seat"] == json!([148, 0, 0, 0])
            && diff["milestones"].as_array().is_some_and(|rows| rows
                .iter()
                .any(|r| r["event"] == "forge" && r["delta"] == 24)),
        "Installed decision comparison diverged"
    );
    ensure!(
        departure["entry"] == 0
            && journey(&["--save", start, "inspect", "trailhead"])?["trace"] == departure["trace"]
            && delayed["first_changed_input"] == 136
            && delayed["manual"]["interactions"]["gathered"] == 1
            && actual["boundary"] == 402
            && actual["expedition"]["camp"]["gear"] == true
            && delayed["end"]["trace"] == actual["take"]["trace"]
            && delayed["end"]["stage"] == "won",
        "Installed trail takeover diverged"
    );
    for (shot, boundary, slot) in [("attack", 965, 0), ("recoil", 1020, 3)] {
        let clip = inspect(
            "fighters.json",
            &[
                "--brief",
                "cold-signal.json",
                "clip-plan",
                &format!("{shot}.json"),
            ],
        )?;
        let pose = inspect(
            "fighters.json",
            &["--save", "original.json", "inspect", shot],
        )?;
        ensure!(
            clip["anchor_boundary"] == boundary
                && clip["subject"]["slot"] == slot
                && pose["boundary"] == boundary
                && pose["fighter_pose"]["slot"] == slot
                && pose["fighter_pose"]["boots_m"]
                    .as_array()
                    .is_some_and(|points| points.len() == 2)
                && pose["fighter_pose"]["head_m"].is_array()
                && pose["fighter_pose"]["blade_tip_m"].is_array(),
            "Installed {shot} view missed its subject"
        );
    }
    for (shot, boundary, count) in [("sweep", 1020, 76), ("slam", 1230, 52)] {
        let recipe = format!("{shot}.json");
        let clip = inspect(
            "guardian.json",
            &["--brief", "cold-signal.json", "clip-plan", &recipe],
        )?;
        let pose = inspect(
            "guardian.json",
            &["--save", "original.json", "inspect", shot],
        )?;
        let plain = query(&["--save", "original.json", "inspect", &boundary.to_string()])?;
        let i = clip["anchor_index"].as_u64().context("Missing anchor")? as usize;
        ensure!(
            clip["anchor_boundary"] == boundary
                && clip["frame_count"] == count
                && clip["frames"][i]["guardian_motion"] == pose["guardian_motion"]
                && pose["guardian_motion"]["phase"] == "active"
                && pose["guardian_motion"]["phase_tick"] == 0
                && pose["checks"] == plain["checks"]
                && pose["trace"] == plain["trace"]
                && pose["pose"]["joint_sha256"] != plain["pose"]["joint_sha256"],
            "Installed {shot} gesture diverged"
        );
    }
    let cases = out.join("dodge study");
    let escape = inspect(
        "fighters.json",
        &[
            "--save",
            "original.json",
            "evade",
            "recoil",
            "3",
            cases.to_str().context("Expected Unicode output path")?,
        ],
    )?;
    let branch = cases.join("branch.json");
    let checked = query(&[
        "--save",
        branch.to_str().context("Expected Unicode output path")?,
        "explain",
        "1020",
    ])?;
    let replay = inspect(
        cases
            .join("scene.json")
            .to_str()
            .context("Expected Unicode output path")?,
        &[
            "--wind",
            cases
                .join("wind.json")
                .to_str()
                .context("Expected Unicode output path")?,
            "--save",
            branch.to_str().context("Expected Unicode output path")?,
            "inspect",
            "1020",
        ],
    )?;
    ensure!(
        escape["boundary"] == 1020
            && escape["slot"] == 3
            && replay["fighter_pose"]["slot"] == 3
            && replay["fight"]["members"][3]["hp"] == 100
            && replay["trace"] == checked["trace"]
            && escape["selected"].is_u64()
            && escape["save"]["trace"] == checked["end_trace"]
            && checked["contacts"]
                .as_array()
                .is_some_and(|hits| hits
                    .iter()
                    .any(|c| c["check"]["candidate"]["target"] == 3
                        && c["check"]["result"] == "dodged"))
            && cases.join("index.html").is_file()
            && fs::read(cases.join("original.json"))? == fs::read(dir.join("original.json"))?
            && serde_json::from_slice::<Value>(&fs::read(cases.join("report.json"))?)? == escape,
        "Installed escape replay diverged"
    );
    let plan = query(&["--brief", "cold-signal.json", "plan"])?;
    let hit = query(&["--save", "original.json", "inspect", "flare"])?;
    let seed_path = out.join("court entry.json");
    let seed = seed_path.to_str().context("Expected Unicode output path")?;
    let saved = query(&["--brief", "cold-signal.json", "entry", seed])?;
    let begin = query(&["--save", seed, "plan"])?;
    ensure!(
        begin["take"]["stage"] == "encounter"
            && saved["entry"] == 901
            && begin["take"]["trace"] == saved["trace"]
            && begin["take"]["expedition_end"] == saved["entry"],
        "Installed party entry diverged"
    );
    ensure!(
        plan == query(&["--save", "original.json", "plan"])?
            && hit == query(&["--brief", "cold-signal.json", "inspect", "flare"])?
            && hit["take"] == plan["take"]
            && hit["boundary"] == 965
            && hit["fight"]["boss"]["hp"] == 483
            && hit["checks"][0]["candidate"]["damage"] == 42
            && hit["checks"][0]["result"] == "hit"
            && hit["impacts"][0]["kind"] == "crown"
            && hit["pose"]["vertices"].as_u64().is_some_and(|v| v > 0),
        "Installed rendering inputs diverged"
    );
    for (plan, hp, tick) in [("commit", 76, 1624), ("evade", 100, 1635)] {
        let script = format!("{plan}.json");
        let path = out.join(format!("{plan} replay.json"));
        let path = path.to_str().context("Expected Unicode output path")?;
        let report = query(&["--save", "original.json", "branch", &script, path])?;
        let event = query(&["--save", path, "inspect", "1020"])?;
        let decision = query(&["--save", path, "explain", "1020"])?;
        let defence = &decision["defence"][3];
        ensure!(
            decision["trace"] == event["trace"]
                && decision["end_trace"] == report["end"]["trace"]
                && decision["contacts"][3]["check"] == event["checks"][3]
                && decision["contacts"][3]["hp_removed"] == 100 - hp
                && defence["last_attempt"]["input"] == 1016
                && defence["last_attempt"]["accepted"] == (plan == "evade")
                && (plan == "evade" || defence["last_attempt"]["blocked"]["reason"] == "swing"),
            "Installed contact explanation diverged"
        );
        ensure!(
            report["end"]["boundary"] == tick
                && report["end"]["stage"] == "won"
                && report["end"]["rewards"] == json!([1, 1, 1, 1])
                && report["anchor"]["boundary"] == 1020
                && report["anchor"]["branch"]["hp"] == hp
                && event["fight"]["members"][3]["hp"] == hp
                && event["take"]["trace"] == report["end"]["trace"],
            "Installed branch {plan} diverged"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn separate_stage_and_fresh_destinations() {
        let valid = |args: &[&str]| {
            matches!(
                request(&args.iter().map(OsString::from).collect::<Vec<_>>()),
                Ok((_, Product::Bellback))
            )
        };
        assert!(valid(&["--bellback", "new folder"]));
        assert!(!valid(&["--bellback", "--studio"]));
        assert!(!valid(&["--bellback", "--timber-crossing", "folder"]));
        assert!(!valid(&["--bellback", ""]));
        for (name, args) in LAUNCH {
            let text = script(name, args);
            assert!(text.contains("DisableDelayedExpansion"));
            assert!(text.contains(
                if matches!(
                    name,
                    "Journey"
                        | "Field Album"
                        | "Harvest Study"
                        | "Motion"
                        | "Gather"
                        | "Hike"
                        | "Hike Join"
                        | "Hike Host"
                        | "Hike Partner"
                ) {
                    ".\\taktvale-bellback.exe --scene trail.json "
                } else if matches!(name, "Attack" | "Recoil" | "Escape") {
                    ".\\taktvale-bellback.exe --scene fighters.json "
                } else if matches!(name, "Guardian" | "Sweep" | "Slam") {
                    ".\\taktvale-bellback.exe --scene guardian.json "
                } else {
                    ".\\taktvale-bellback.exe --scene dusk.json "
                }
            ));
            assert_eq!(
                text.contains("--save original.json"),
                matches!(
                    name,
                    "Watch Original" | "Counter" | "Harvest Study" | "Escape"
                )
            );
        }
    }
}
