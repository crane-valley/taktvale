//! Package just the shared campaign, the scene and the two native executables.
use super::*;
use crate::expedition::{TOOL, canonical_id, identity};
use std::ffi::{OsStr, OsString};

pub(super) const GAME: &str = "campaign.tvb";
pub(crate) struct Source {
    path: PathBuf,
    expected: Option<String>,
    scene: PathBuf,
}

fn tool(dir: &Path, args: &[&str]) -> Result<Value> {
    expedition::invoke(dir, TOOL, args)
}

fn survey(dir: &Path, id: &str) -> Result<Value> {
    authored::probe(dir, TOOL, &["book", "survey", GAME, id])
}

fn launch(resume: bool, id: &str, view: &str) -> Result<String> {
    Ok(script(
        resume,
        Some(&format!("--book {GAME} {}", canonical_id(id)?)),
        &format!("--view {} {}", expedition::VIEW, canonical_id(view)?),
    ))
}

impl Source {
    pub fn new(kind: &OsStr, path: PathBuf, args: &[OsString], scene: PathBuf) -> Result<Self> {
        let expected = match (kind.to_str(), args) {
            (Some("campaign"), []) => None,
            (Some("book"), [id]) => {
                Some(canonical_id(id.to_str().context("Invalid campaign ID")?)?.to_string())
            }
            _ => bail!("{USAGE}"),
        };
        Ok(Self {
            path,
            expected,
            scene,
        })
    }

    pub fn install(&self, root: &Path, stage: &Path) -> Result<Value> {
        ensure!(
            self.path.is_file(),
            "Expected a campaign project or a product file"
        );
        let scene = payload::scene(&self.scene)?;
        let input = self.path.canonicalize()?;
        let meta = if let Some(expected) = &self.expected {
            let limit = tool(stage, &["book", "schema"])?["max_bytes"]
                .as_u64()
                .context("Missing book limit")?;
            let data = payload::bounded(&input, u32::try_from(limit)?)?;
            fs::write(stage.join(GAME), data)?;
            tool(stage, &["book", "inspect", GAME, expected])?
        } else {
            tool(
                stage,
                &[
                    "book",
                    "cook",
                    input.to_str().context("Expected a UTF-8 project path")?,
                    GAME,
                ],
            )?
        };
        let id = identity(&meta)?;
        fs::write(stage.join("trail.json"), scene)?;
        let view = expedition::cook_view(stage, Path::new("trail.json"), expedition::VIEW)?;
        let view_id = identity(&view)?;
        let start = invoke(
            stage,
            PLAYER,
            &[
                "road",
                "inspect",
                "--book",
                GAME,
                id,
                "--view",
                expedition::VIEW,
                view_id,
            ],
        )?;
        let original = invoke(
            stage,
            PLAYER,
            &[
                "road",
                "inspect",
                "--book",
                GAME,
                id,
                "--scene",
                "trail.json",
            ],
        )?;
        ensure!(start == original, "Cooked view changes the campaign board");
        let check = survey(stage, id)?;
        let path = authored::route(&check)?;
        ensure!(
            meta["campaign"] == start["campaign"]
                && start["head"] == check["head"]
                && start["board"]["selected"] == path[0],
            "Starting campaign differs"
        );
        let route = path.join(",");
        if self.expected.is_none() {
            let report = tool(
                stage,
                &[
                    "book",
                    "check",
                    input.to_str().context("Expected a UTF-8 project path")?,
                    GAME,
                    id,
                    &route,
                ],
            )?;
            ensure!(
                report["matches"] == true && report["outcome"]["complete"] == true,
                "Campaign replay differs"
            );
        }
        fs::copy(
            root.join("viewer/examples/playkit/CAMPAIGN.md"),
            stage.join("README.md"),
        )?;
        fs::write(stage.join("Start.cmd"), launch(false, id, view_id)?)?;
        fs::write(stage.join("Next journey.txt"), launch(true, id, view_id)?)?;
        Ok(
            json!({"id":start["campaign"],"title":start["title"],"format":meta["format"],
            "product":GAME,"file_blake3_256":id,"scene":"trail.json","view":view,"launch":"Start.cmd",
            "tools":[PLAYER,TOOL],"rehearsal_route":route,"completed_paths":check["completed_paths"]}),
        )
    }
}

pub(crate) fn exercise(dir: &Path, out: &Path) -> Result<()> {
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("kit.json"))?)?;
    let meta = &manifest["campaign_book"];
    let id = identity(meta)?;
    let view_id = identity(&meta["view"])?;
    for (name, resume) in [("Start.cmd", false), ("Next journey.txt", true)] {
        ensure!(
            fs::read_to_string(dir.join(name))? == launch(resume, id, view_id)?,
            "Unexpected launcher"
        );
    }
    let report = survey(dir, id)?;
    let path = authored::route(&report)?;
    ensure!(
        report["campaign"] == meta["id"] && meta["rehearsal_route"] == path.join(","),
        "Installed campaign changed"
    );
    exercise_route(dir, out, Reference::Book(id, view_id), &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_source_paths_out_of_campaign_launchers() {
        let id = "a3".repeat(32);
        let input = |kind: &str, extra: &[&str]| {
            let mut args = vec!["--expedition", kind, "New & changed"];
            args.extend_from_slice(extra);
            args.extend(["--scene", "Scene (edited)", "New kit"]);
            let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
            matches!(request(&args), Ok((_, Product::Book(_))))
        };
        assert!(input("campaign", &[]));
        assert!(input("book", &[&id]));
        assert!(!input("campaign", &[&id]));
        assert!(!input("book", &[]));
        assert!(!input("book", &[&id, &id]));
        assert!(!input("book", &["bad"]));
        for resume in [false, true] {
            let view = "6e".repeat(32);
            let text = launch(resume, &id, &view).unwrap();
            assert!(text.contains(&format!("--view scene.tvv {view}")));
            assert!(!text.contains("trail.json"));
            assert!(text.contains(&format!("road play --book campaign.tvb {id} ")));
            assert_eq!(text.contains("--resume"), resume);
            assert!(!text.contains("changed"));
            assert!(launch(resume, &id, &format!("{view}&")).is_err());
            assert!(launch(resume, &format!("{id}&"), &view).is_err());
            assert!(launch(resume, &id.to_uppercase(), &view).is_err());
        }
    }
}
