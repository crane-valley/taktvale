use crate::{director, places};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{fs::File, io::Read, path::Path};
use taktvale_action::camp::{
    Camp, MAX_BYTES, Plan, SAMPLE,
    brief::{Brief, EXAMPLE},
};

pub const USAGE:&str = "taktvale-alder plan [SOURCE] | inspect COUNT [SOURCE] | cameras COUNT CAMERAS [SOURCE]
  verify DIR CAMERAS [SOURCE]
Windows x64: [--light day|dusk|night] [--lean] [--clean] [--fps 1..240|unlimited] [--wind PRESET_OR_FILE] [--debug] COMMAND
  startup frame|present [--late-device] [SOURCE]
  demo | play | smoke | record NEW_FILE | new NEW_DIR | capture COUNT NEW_DIR | shots COUNT CAMERAS NEW_DIR   [SOURCE]
  resume WORLD | saved WORLD NEW_DIR [CAMERAS] | compare [--portable] A B
  host ADDRESS NEW_DIR [SOURCE] | host-smoke ADDRESS NEW_DIR [SOURCE] | rehost ADDRESS WORLD
  join ADDRESS 1|2|3|4|watch | join-smoke ADDRESS ROLE | live ADDRESS NEW_DIR [CAMERAS]
SOURCE is --hearthstead, --brief FILE, --fair, a plan file or omitted for the original sample.
With no source, play, new and record start empty. COUNT is a boundary or end.";
const FAIR: &str = include_str!("../../scenes/alder-fair.json");

fn read(path: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_BYTES, "Settlement input too large");
    Ok(bytes)
}

fn compile(bytes: &[u8]) -> Result<Plan> {
    let work = Brief::read(bytes).map_err(anyhow::Error::msg)?;
    match work.compose() {
        Ok(product) => Ok(product.plan),
        Err(problem) => bail!(
            "Settlement step failed: {}",
            serde_json::to_string(&problem)?
        ),
    }
}

pub fn plan(args: &[String]) -> Result<Plan> {
    match args {
        [] => Plan::read(SAMPLE.as_bytes()),
        [s] if s == "--hearthstead" => return compile(EXAMPLE.as_bytes()),
        [s] if s == "--fair" => Plan::read(FAIR.as_bytes()),
        [key, file] if key == "--brief" => return compile(&read(file)?),
        [file] if !file.starts_with("--") => Plan::read(&read(file)?),
        _ => bail!("{USAGE}"),
    }
    .map_err(anyhow::Error::msg)
}

pub fn boundary(text: &str, plan: &Plan) -> Result<usize> {
    let count = if text == "end" {
        plan.inputs.len()
    } else {
        text.parse()?
    };
    ensure!(count <= plan.inputs.len(), "Count exceeds the plan length");
    Ok(count)
}

pub fn simulate(plan: &Plan, count: usize) -> Result<Camp> {
    ensure!(count <= plan.inputs.len(), "Count exceeds the plan length");
    let mut world = Camp::new(plan.map.clone()).map_err(anyhow::Error::msg)?;
    for &step in &plan.inputs[..count] {
        world.apply(step);
    }
    Ok(world)
}

fn verify(dir: &Path, camera: &Path, plan: Plan) -> Result<Value> {
    use crate::capture;
    let capture = capture::manifest(dir)?;
    let count = capture["cursor"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("Missing cursor"))?;
    let world = simulate(&plan, usize::try_from(count)?)?;
    ensure!(
        world.view() == capture["world"],
        "World differs from replay"
    );
    if !capture["plan"].is_null() {
        ensure!(
            serde_json::to_value(plan)? == capture["plan"],
            "Unexpected settlement plan"
        );
    }
    let shots = director::Plan::read(camera)?;
    ensure!(
        director::Plan::load(&capture)?.as_ref() == Some(&shots),
        "Unexpected camera plan"
    );
    let anchors = places::anchors(&world);
    let takes = director::takes(Some(&shots), &anchors, &[], |_| {
        unreachable!("explicit shot list")
    })?;
    director::verify(&capture, &anchors, &takes)?;
    let modes = capture::modes(Some(&shots));
    let images = takes.len() * modes.len();
    ensure!(
        capture["images"]
            .as_object()
            .is_some_and(|obj| obj.len() == images),
        "Unexpected image count"
    );
    for take in takes {
        for &(mode, _) in modes {
            let name = format!("{}-{mode}.png", take.label);
            capture::read_pixels(&dir.join(&name), &capture["images"][&name], shots.size())?;
        }
    }
    Ok(
        json!({"version":1,"cursor":count,"state":world.digest(),"images":images,"adapter":capture["adapter"],"size":shots.size(),"verified":true}),
    )
}

pub fn run(args: &[String]) -> Result<Option<Value>> {
    if let [cmd, dir, file, source @ ..] = args
        && cmd == "verify"
    {
        return Ok(Some(verify(
            Path::new(dir),
            Path::new(file),
            plan(source)?,
        )?));
    }
    let (stop, cameras, source) = match args {
        [cmd, source @ ..] if cmd == "plan" => {
            return Ok(Some(serde_json::to_value(plan(source)?)?));
        }
        [cmd, stop, source @ ..] if cmd == "inspect" => (stop, None, source),
        [cmd, stop, file, source @ ..] if cmd == "cameras" => (stop, Some(file), source),
        _ => return Ok(None),
    };
    let plan = plan(source)?;
    let count = boundary(stop, &plan)?;
    let world = simulate(&plan, count)?;
    let anchors = places::anchors(&world);
    let mut result = json!({"version":1,"cursor":count,"inputs":plan.inputs.len(),"world":world.view(),"anchors":director::bindings(&anchors)});
    if let Some(file) = cameras {
        let cameras = director::Plan::read(Path::new(file))?;
        let takes = director::takes(Some(&cameras), &anchors, &[], |_| {
            unreachable!("explicit shot list")
        })?;
        result["size"] = json!(cameras.size());
        result["diagnostics"] = json!(cameras.diagnostics);
        for take in takes {
            result["cameras"][&take.label] = take.lens.record();
        }
    }
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_brief_preserves_receipts_and_shot_targets() -> Result<()> {
        let plan = plan(&["--hearthstead".into()])?;
        assert_eq!(boundary("end", &plan)?, 83);
        assert!(boundary("84", &plan).is_err());
        let site = simulate(&plan, 83)?;
        assert_eq!(
            site.digest(),
            "15b7654a4174e4e32731cca0bdca1297163ed44fede35705f327b4365b2c969d"
        );
        let mut args = [
            "cameras",
            "end",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../cameras/hearthstead.json"),
            "--hearthstead",
        ]
        .map(String::from);
        let report = run(&args)?.unwrap();
        assert_eq!(report["size"], json!([1920, 1080]));
        assert_eq!(report["cameras"].as_object().unwrap().len(), 2);
        args[1] = "37".into();
        assert!(run(&args).is_err());
        Ok(())
    }

    #[test]
    fn source_is_explicit_and_bounded() -> Result<()> {
        assert!(plan(&["--brief".into()]).is_err());
        assert!(plan(&["--fair".into(), "--hearthstead".into()]).is_err());
        assert!(compile(&vec![0; MAX_BYTES + 1]).is_err());
        assert_eq!(plan(&["--fair".into()])?.inputs.len(), 155);
        assert_eq!(plan(&[])?, Plan::read(SAMPLE.as_bytes()).unwrap());
        Ok(())
    }
}
