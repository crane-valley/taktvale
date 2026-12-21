//! Build reference inputs and check the extracted expedition tools without a display.
use super::*;
use payload::client;
use taktvale_action::frontier::{Journal, Mission, Save};

const MISSION: &str = "scenes/emberford.json";
const JOURNEY: &str = "scenes/emberford.run.json";
const TRAIL: &str = "scenes/ridgewater.json";
const PLANS: [(&str, &[&str]); 2] = [
    ("cameras/emberford.json", &["frontier", "shots", MISSION]),
    ("cameras/ridgewater.json", &["wilds", "shots"]),
];

fn expect_json(cmd: &mut Command) -> Result<Value> {
    Ok(serde_json::from_slice(&run(cmd)?)?)
}
fn play(dir: &Path) -> Result<Save> {
    let mission = Mission::read(&fs::read(dir.join(MISSION))?).map_err(anyhow::Error::msg)?;
    let mut log = Journal::new(mission).map_err(anyhow::Error::msg)?;
    while !log.game().finished() {
        log.step(log.game().scripted())
            .map_err(anyhow::Error::msg)?;
    }
    Ok(log.save())
}

pub(super) fn install(stage: &Path) -> Result<()> {
    fs::write(stage.join(JOURNEY), serde_json::to_vec(&play(stage)?)?)?;
    for (path, args) in PLANS {
        let bytes = run(client(stage, "taktvale-3d").args(args))?;
        fs::write(stage.join(path), bytes)?;
    }
    Ok(())
}

pub(super) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let cli = |args: &[&str], input: &str| -> Result<Value> {
        let mut output = expect_json(
            client(dir, "taktvale")
                .args(args)
                .stdin(fs::File::open(dir.join(input))?),
        )?;
        let payload = output.as_object_mut().context("Expected rules response")?;
        ensure!(
            payload.remove("api") == Some(json!(1))
                && payload.remove("status") == Some(json!("ok")),
            "Unexpected rules response"
        );
        Ok(output)
    };
    let lens =
        |args: &[&str]| -> Result<Value> { expect_json(client(dir, "taktvale-3d").args(args)) };
    for (path, args) in PLANS {
        let installed: Value = serde_json::from_slice(&fs::read(dir.join(path))?)?;
        ensure!(
            installed == lens(args)?,
            "Installed camera plan differs for {path}"
        );
    }
    let trip = cli(&["frontier", "run"], MISSION)?;
    let recorded = fs::read(dir.join(JOURNEY))?;
    let save = Save::read(&recorded).map_err(anyhow::Error::msg)?;
    ensure!(
        save == play(dir)? && save.verify().map_err(anyhow::Error::msg)?.game().report() == trip,
        "Packaged expedition recording diverged"
    );
    ensure!(
        trip["stage"] == "won"
            && trip["tick"] == 3791
            && trip["rewards"] == json!([1, 1, 1, 1])
            && trip["survey"]["settlement"]["delivered"] == true,
        "Expected the expedition to return with one seal"
    );
    let angles = lens(&["frontier", "shots", MISSION])?;
    ensure!(
        angles["views"]
            .as_array()
            .is_some_and(|views| views.len() == 8
                && views
                    .iter()
                    .any(|v| v["shot"]["name"] == "contact" && v["boundary"] == 964)),
        "Expedition contact missing"
    );
    let world = out.join("saved expedition");
    let report = out.join("crew report");
    let final_file = out.join("returned party.json");
    let party = |op: &str| {
        let mut cmd = client(dir, "taktvale-party");
        cmd.args(["frontier", op]);
        cmd
    };
    run(party("create").arg(&world).args(["--mission", MISSION]))?;
    run(party("advance").arg(&world).arg("3710"))?;
    let lab = expect_json(
        party("lab")
            .args(["dedicated", "4"])
            .arg(&report)
            .args(["--gap", "2", "3730", "3770", "--world"])
            .arg(&world),
    )?;
    ensure!(
        lab["start"] == 3710
            && lab["run"] == trip
            && lab["stored"] == true
            && lab["offline_match"] == true
            && lab["traffic"]["receipts"] == 4
            && lab["traffic"]["catchup"] == 40,
        "Installed expedition party diverged"
    );
    let retry = expect_json(party("append").arg(&world).arg(JOURNEY))?;
    ensure!(
        retry["committed"] == 0 && retry["run"] == trip,
        "Duplicate recording advanced the expedition"
    );
    run(party("export").arg(&world).arg(&final_file))?;
    ensure!(
        fs::read(&final_file)? == recorded && fs::read(report.join("save.json"))? == recorded,
        "Recovered expedition differs from the recording"
    );
    let wild = cli(&["wilds", "run"], TRAIL)?;
    let last = lens(&["wilds", "scout", "1024", TRAIL])?;
    ensure!(
        wild["tick"] == 1024 && wild["state"].is_string() && last["state"] == wild["state"],
        "Installed wildlife state differs"
    );
    let path = lens(&["wilds", "track", "2148008960", "0,38,111,138,205", TRAIL])?;
    ensure!(
        path["cues"].as_array().is_some_and(|cues| cues.len() == 5
            && cues
                .iter()
                .all(|c| c["shot"]["target"]["anchor"] == "id-2148008960")),
        "Installed wildlife tracking failed"
    );
    Ok(())
}
