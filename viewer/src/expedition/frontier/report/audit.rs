use super::*;

pub(super) fn check(root: &Path) -> Result<(Save, Story, Value)> {
    let end = verified(&root.join("save.json"))?;
    let record = end.save();
    let plan = Story::read(&root.join("story.json"))?;
    let manifest: Value = serde_json::from_slice(&bounded(&root.join("manifest.json"), 262144)?)?;
    let slot = serde_json::from_value::<usize>(manifest["slot"].clone())?;
    ensure!(
        manifest["version"] == 1
            && serde_json::from_value::<Story>(manifest["story"].clone())? == plan,
        "Changed camera evidence"
    );
    ensure!(
        manifest["adapter"].is_string()
            && manifest["look"].is_object()
            && manifest["look"]["hud"] == plan.hud
            && manifest["models"].is_object()
            && manifest.get("water").is_some(),
        "Missing presentation settings"
    );
    for key in ["binary", "shader"] {
        ensure!(
            manifest[key]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())),
            "Missing digest"
        );
    }
    if manifest["look"].get("look_file").is_some()
        || root.join("look.json").try_exists()?
        || manifest["look"].get("effects").is_some()
        || manifest["look"].get("cover").is_some()
        || root.join("effects.json").try_exists()?
    {
        clip::verify_recipes(root, &manifest)?;
    }
    let frames = manifest["frames"].as_array().context("Missing frames")?;
    ensure!(frames.len() == plan.views.len(), "Frame count mismatch");
    let mut rows = frames.iter();
    walk(&record, slot, &plan, |_, cue, _, data| {
        let mut given = rows.next().unwrap()["evidence"].clone();
        ensure!(
            capture::close(&given["lens"], &data["lens"]),
            "Changed camera for {}",
            cue.shot.name
        );
        given["lens"] = data["lens"].clone();
        ensure!(given == data, "Changed state for {}", cue.shot.name);
        Ok(())
    })?;
    ensure!(end.game().report() == manifest["run"], "Changed result");
    Ok((record, plan, manifest))
}
pub(super) fn compare(a: &str, b: &str, portable: bool) -> Result<()> {
    let (left, plan, x) = check(Path::new(a))?;
    let (right, other, y) = check(Path::new(b))?;
    ensure!(
        left == right && plan == other,
        "Different inputs or cameras"
    );
    for key in ["slot", "look", "water", "shader", "models"] {
        ensure!(x[key] == y[key], "Different {key}");
    }
    if !portable {
        ensure!(
            x["adapter"] == y["adapter"] && x["binary"] == y["binary"],
            "Different adapter or executable"
        );
    }
    let mut ok = true;
    let mut result = vec![];
    for (i, v) in plan.views.iter().enumerate() {
        let read = |root: &str, manifest: &Value| {
            capture::read_pixels(
                &Path::new(root).join(format!("shot-{}.png", v.shot.name)),
                &manifest["frames"][i]["pixels"],
                plan.size(),
            )
        };
        let (pass, mean, outliers) = capture::errors(&read(a, &x)?, &read(b, &y)?, portable);
        ok &= pass;
        result.push(json!({"name":v.shot.name,"pass":pass,"mean":mean,"outliers":outliers}));
    }
    println!("{}", json!({"pass":ok,"portable":portable,"frames":result}));
    ensure!(ok, "Frames exceed the selected tolerance");
    Ok(())
}
