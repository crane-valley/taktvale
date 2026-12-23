//! Publish only the deployed campaign and a bounded scene. The executable
//! commands and all file names in the launchers are independent of both inputs.
use super::*;
use std::io::Read;

pub(super) const BOOK: &str = "Campaign";

pub(in super::super) struct Source {
    pub project: PathBuf,
    pub scene: PathBuf,
}

fn scene(path: &Path) -> Result<Vec<u8>> {
    const LIMIT: u64 = 16 * 1024;
    let file = fs::File::open(path)?;
    ensure!(file.metadata()?.is_file(), "Expected a scene file");
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "Scene exceeds 16 KiB");
    Ok(data)
}

pub(super) fn survey(dir: &Path, book: &str) -> Result<Value> {
    let output = payload::client(dir, PARTY)
        .current_dir(dir)
        .env_remove("TAKTVALE_DXC")
        .args(["campaign", "check", book])
        .output()?;
    survey_result(output.status.code(), &output.stdout)
}

// A shortage on one path gives the survey exit code 3 even if another
// path delivers. Import, drill and the chosen playthrough must still exit 0.
fn survey_result(code: Option<i32>, data: &[u8]) -> Result<Value> {
    let check: Value = serde_json::from_slice(data).context("Missing campaign survey")?;
    ensure!(
        matches!(
            (code, check["ok"].as_bool()),
            (Some(0), Some(true)) | (Some(3), Some(false))
        ) && check["paths"].is_array(),
        "Campaign survey failed (exit {code:?})"
    );
    Ok(check)
}

pub(super) fn route(check: &Value) -> Result<Vec<&str>> {
    let paths = check["paths"].as_array().context("Missing routes")?;
    let path = paths
        .iter()
        .find(|p| p["complete"] == true)
        .context("The guide could not complete a route. Check costs and delivery conditions.")?;
    let ids = path["path"].as_array().context("Missing rehearsal route")?;
    ensure!(!ids.is_empty(), "Missing first chapter");
    ids.iter()
        .map(|v| v.as_str().context("Invalid chapter ID"))
        .collect()
}

impl Source {
    pub fn install(&self, root: &Path, stage: &Path) -> Result<Value> {
        ensure!(self.project.is_file(), "Expected a campaign project file");
        let data = scene(&self.scene)?;
        let input = self.project.canonicalize()?;
        let project = input.to_str().context("Expected a UTF-8 project path")?;
        let sample = invoke(stage, PARTY, &["campaign", "import", project, BOOK])?;
        fs::write(stage.join("trail.json"), data)?;
        let start = invoke(
            stage,
            PLAYER,
            &["road", "inspect", BOOK, "--scene", "trail.json"],
        )?;
        let check = survey(stage, BOOK)?;
        let path = route(&check)?;
        ensure!(
            sample["head"] == start["head"]
                && start["head"] == check["head"]
                && start["board"]["selected"] == path[0],
            "Starting camp differs"
        );
        fs::copy(
            root.join("viewer/examples/playkit/CAMPAIGN.md"),
            stage.join("README.md"),
        )?;
        fs::write(stage.join("Start.cmd"), launcher(false, true))?;
        fs::write(stage.join("Next journey.txt"), launcher(true, true))?;
        Ok(
            json!({"id":start["campaign"],"title":start["title"],"source":"Campaign/campaign.json",
            "scene":"trail.json","launch":"Start.cmd","tools":[PLAYER,PARTY],
            "paths":check["paths"].as_array().context("Missing routes")?.len(),
            "completed_paths":check["completed_paths"],"rehearsal_route":path.join(",")}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn survey_exits_must_match_the_document() {
        let success = br#"{"ok":true,"paths":[]}"#;
        let partial = br#"{"ok":false,"paths":[]}"#;
        assert!(survey_result(Some(0), success).is_ok());
        assert!(survey_result(Some(3), partial).is_ok());
        assert!(survey_result(Some(3), success).is_err());
        assert!(survey_result(Some(0), partial).is_err());
        assert!(survey_result(Some(1), partial).is_err());
        assert!(survey_result(None, success).is_err());
        assert!(survey_result(Some(3), br#"{"ok":false,"error":"input"}"#).is_err());
    }

    #[test]
    fn project_and_scene_are_explicit_and_stay_out_of_commands() {
        let mut args = [
            "--campaign",
            "Sea & Sun.json",
            "--scene",
            "Autumn (4).json",
            "Fresh Kit",
        ]
        .map(std::ffi::OsString::from);
        let (output, Product::Road(Some(source))) = request(&args).unwrap() else {
            panic!("Expected an authored road")
        };
        assert_eq!(output, Path::new("Fresh Kit"));
        assert_eq!(source.project, Path::new("Sea & Sun.json"));
        assert_eq!(source.scene, Path::new("Autumn (4).json"));
        for resume in [false, true] {
            let text = launcher(resume, true);
            assert!(text.contains(r#"road play "Campaign" "%out%" --scene trail.json"#));
            assert_eq!(text.contains(r#"--resume "%~dp0.""#), resume);
            assert!(!text.contains("The Beacon Road"));
            assert!(!text.contains("road practice"));
            assert!(text.contains("DisableDelayedExpansion"));
        }
        assert!(request(&args[..4]).is_err());
        for index in [1, 2, 3, 4] {
            let original = std::mem::replace(&mut args[index], "--wrong".into());
            assert!(request(&args).is_err());
            args[index] = original;
        }
    }
    #[test]
    fn choose_the_first_complete_route_even_when_another_road_is_blocked() {
        let mut survey = json!({"ok":false,"paths":[{"complete":false,"path":["pier","ridge"]},
         {"complete":true,"path":["pier","port"]},{"complete":true,"path":["pier","bay"]}]});
        assert_eq!(route(&survey).unwrap(), ["pier", "port"]);
        survey["paths"] = json!([{"complete":true,"path":["only"]}]);
        assert_eq!(route(&survey).unwrap(), ["only"]);
        for paths in [
            json!([]),
            json!([{"complete":false}]),
            json!([{"complete":true,"path":[]}]),
        ] {
            survey["paths"] = paths;
            assert!(route(&survey).is_err());
        }
    }
}
