//! Use the normal packagers, including their fresh extraction and installed checks.
use super::*;
use std::{
    collections::BTreeSet,
    time::{SystemTime, UNIX_EPOCH},
};

impl Case<'_> {
    pub fn package(&self, end: &Value) -> Result<(Value, Files)> {
        let key = format!(
            "{}-{}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
            std::process::id()
        );
        let mut cmd = Command::new(&self.tools.artifacts);
        cmd.arg("project")
            .arg(&self.tools.scratch)
            .arg(&self.tools.checkout)
            .arg("playkit")
            .env("TAKTVALE_STAGE_KEY", &key);
        let (options, view): (&[&str], _) = match self.game {
            Emberford => (&["bellback", "--expedition", "mission"], "--scene"),
            Alder => (&["alder-reach", "--settlement"], "--cameras"),
        };
        let mut receipt = call(
            cmd.args(options)
                .arg(self.dir.join("source.json"))
                .arg(view)
                .arg(self.dir.join("view.json")),
            None,
            0,
        )?;
        let lane = env::var("TAKTVALE_BUILD_LANE")
            .map(|s| format!("-{s}"))
            .unwrap_or_default();
        let folder = self
            .tools
            .scratch
            .join(format!("taktvale-stage-playkit{lane}"))
            .join(format!("product-{key}"));
        let kit = folder.join("Taktvale");
        let files = inventory(&kit)?;
        verify_archive(&folder, &receipt, &files)?;
        let manifest = load(&kit.join("kit.json"))?;
        let mut expected: Files = serde_json::from_value(manifest["files"].clone())?;
        expected.insert("kit.json".to_owned(), hash(&kit.join("kit.json"))?);
        ensure!(expected == files, "Kit inventory changed after extraction");
        let (metadata, pairs): (&Value, &[(&str, &str)]) = match self.game {
            Emberford => (
                &manifest["expedition"],
                &[
                    ("journey.tvx", "journey.tvx"),
                    ("scene.tvv", "scene.tvv"),
                    ("view.json", "scene.json"),
                ],
            ),
            Alder => (
                &manifest["alder_reach"],
                &[
                    ("source.json", "settlement.json"),
                    ("view.json", "cameras.json"),
                ],
            ),
        };
        ensure!(metadata["state"] == end["state"], "Packaged replay differs");
        for (input, name) in pairs {
            ensure!(
                files.get(*name) == Some(&hash(&self.dir.join(input))?),
                "Wrong installed {name}"
            );
        }
        match self.game {
            Emberford => ensure!(
                metadata["trace"] == end["trace"]
                    && metadata["mission"] == end["content"]
                    && metadata["ticks"] == end["position"]["boundary"],
                "Wrong packaged journey"
            ),
            Alder => ensure!(
                metadata["inputs"] == end["position"]["boundary"]
                    && load(&folder.join("settlement-plan.json"))?
                        == load(&self.dir.join("common.json"))?,
                "Wrong packaged settlement"
            ),
        }
        receipt["directory"] = json!(folder);
        save(&self.dir.join("files.json"), &json!(files))?;
        Ok((receipt, files))
    }
}

pub fn retained(case: &Path, receipt: &Value) -> Result<()> {
    let folder = Path::new(string(&receipt["directory"])?);
    let files = inventory(&folder.join("Taktvale"))?;
    ensure!(
        json!(files) == load(&case.join("files.json"))?,
        "Retained kit changed"
    );
    verify_archive(folder, receipt, &files)
}

pub(super) fn verify_archive(folder: &Path, receipt: &Value, files: &Files) -> Result<()> {
    ensure!(
        receipt["installed_checks"] == true
            && receipt["format"] == 1
            && receipt["target"] == "x86_64-pc-windows-msvc"
            && receipt["files"] == files.len(),
        "Incomplete installation checks"
    );
    let name = string(&receipt["archive"])?;
    ensure!(
        name.ends_with(".zip")
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b)),
        "Expected a ZIP archive name"
    );
    let sum = digest(&receipt["sha256"])?;
    let dist = folder.join("dist");
    ensure!(
        hash(&dist.join(name))? == sum
            && fs::read_to_string(dist.join(format!("{name}.sha256")))?
                == format!("{sum}  {name}\n"),
        "Archive digest mismatch"
    );
    Ok(())
}

pub fn compare<'a>(
    game: Game,
    change: Change,
    base: &Files,
    files: &'a Files,
) -> Result<BTreeSet<&'a str>> {
    let mut allowed = BTreeSet::new();
    if change.source() || change.view() {
        allowed.insert("kit.json");
        if let Emberford = game {
            allowed.extend(["Start.cmd", "Play.cmd"]);
        }
    }
    if change.source() {
        allowed.insert(match game {
            Emberford => "journey.tvx",
            Alder => "settlement.json",
        });
    }
    if change.view() {
        match game {
            Emberford => allowed.extend(["scene.json", "scene.tvv"]),
            Alder => allowed.extend(["cameras.json"]),
        }
    }
    ensure!(files.keys().eq(base.keys()), "Kit membership changed");
    let changed: BTreeSet<_> = files
        .iter()
        .filter(|(name, sha)| base.get(*name) != Some(*sha))
        .map(|(name, _)| name.as_str())
        .collect();
    ensure!(
        changed == allowed,
        "Unexpected kit delta {changed:?}, expected {allowed:?}"
    );
    Ok(changed)
}
