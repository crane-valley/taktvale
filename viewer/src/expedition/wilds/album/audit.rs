use super::*;
fn bounded(path: &Path, n: u64) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(path)?.take(n + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= n, "Capture file exceeds size limit");
    Ok(bytes)
}
pub(super) fn load(root: &Path) -> Result<(Value, Album)> {
    let raw = bounded(&root.join("manifest.json"), 262144)?;
    let v: Value = serde_json::from_slice(&raw)?;
    let bytes = bounded(&root.join("world.json"), wilds::MAX_INPUT as u64)?;
    let world = Plan::read(&bytes).map_err(|e| anyhow!(e))?;
    let album = Album::read(&root.join("album.json"))?;
    let slot = serde_json::from_value::<u8>(v["slot"].clone())?;
    ensure!(
        v["version"] == 1
            && v["world"] == json!(world)
            && serde_json::from_value::<Album>(v["album"].clone())? == album,
        "World or camera evidence does not match the manifest"
    );
    if !crate::look::verify(root, &v["lighting"])? {
        crate::forest::trees::verify(root, &v["lighting"])?;
        crate::cover::verify(root, &v["lighting"])?;
    }
    for k in ["binary", "shader"] {
        ensure!(
            v[k].as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())),
            "Invalid digest"
        );
    }
    ensure!(
        v["adapter"].is_string()
            && v["lighting"].is_object()
            && v["models"].is_object()
            && v.get("water").is_some(),
        "Missing presentation settings"
    );
    let rows = v["frames"].as_array().context("Missing shot list")?;
    ensure!(rows.len() == album.cues.len(), "Wrong number of shots");
    world
        .budget(album.cues.last().unwrap().tick)
        .map_err(|s| anyhow!(s))?;
    let mut w = World::new(world.clone()).map_err(|e| anyhow!(e))?;
    let chart = Chart::new(w.position(slot).context("Invalid traveler")?, world.seed);
    for (cue, row) in album.cues.iter().zip(rows) {
        w.advance_to(cue.tick).map_err(|e| anyhow!(e))?;
        let at = w.position(slot).unwrap();
        let view = Snapshot::sample(&w, slot).map_err(|e| anyhow!(e))?;
        let (lens, nearest) = resolve(cue, chart, at, view.actors())?;
        ensure!(
            row["tick"] == cue.tick
                && row["name"] == cue.shot.name
                && row["state"] == w.digest()
                && row["subject"] == subject(cue, view.actors(), &nearest, u64::from(slot) + 1)
                && row["nearest"] == nearest
                && row["at"] == json!(at)
                && row["actors"] == view.actors().len()
                && capture::close(&row["lens"], &lens.record()),
            "Invalid replay evidence at {}",
            cue.shot.name
        );
    }
    Ok((v, album))
}
pub(super) fn compare(a: &Path, b: &Path, portable: bool) -> Result<()> {
    let (x, script) = load(a)?;
    let (y, other) = load(b)?;
    ensure!(other == script, "Cameras differ");
    for key in ["world", "slot", "lighting", "shader", "water", "models"] {
        ensure!(x[key] == y[key], "Mismatched {key}");
    }
    if !portable {
        ensure!(
            x["adapter"] == y["adapter"] && x["binary"] == y["binary"],
            "Strict repeats require the same binary and adapter"
        );
    }
    let mut ok = true;
    let mut summary = Vec::new();
    for (i, cue) in script.cues.iter().enumerate() {
        let read = |root: &Path, v: &Value| {
            capture::read_pixels(
                &root.join(format!("shot-{}.png", cue.shot.name)),
                &v["frames"][i]["pixels"],
                script.size(),
            )
        };
        let (pass, mean, outliers) = capture::errors(&read(a, &x)?, &read(b, &y)?, portable);
        ok &= pass;
        summary.push(json!({"shot":cue.shot.name,"pass":pass,"mean":mean,"outliers":outliers}));
    }
    println!(
        "{}",
        json!({"pass":ok,"portable":portable,"frames":summary})
    );
    ensure!(ok, "Frames exceed the selected tolerance");
    Ok(())
}
