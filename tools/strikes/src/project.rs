use crate::{
    path::{self, Attack, Track},
    replay,
};
use anyhow::{Context, Error, Result, anyhow, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};
use taktvale_action::frontier::{MAX_SAVE, Save, compose};
use taktvale_assets::{Description, Graph, Store};

const CONFIG: usize = 16 * 1024;
const SOURCE: usize = 1024 * 1024;

fn file(path: &Path, limit: usize) -> Result<()> {
    let meta =
        fs::symlink_metadata(path).with_context(|| format!("Cannot inspect {}", path.display()))?;
    ensure!(
        meta.is_file() && meta.len() <= limit as u64,
        "Expected a regular file up to {limit} bytes at {}",
        path.display()
    );
    Ok(())
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    file(path, limit)?;
    let mut buf = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut buf)?;
    ensure!(buf.len() <= limit, "File grew beyond its limit");
    Ok(buf)
}

fn save(path: &Path) -> Result<Save> {
    Save::read(&read(path, MAX_SAVE)?).map_err(Error::msg)
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut dest = File::create_new(path)?;
    dest.write_all(bytes)?;
    dest.flush()?;
    Ok(())
}

fn pretty(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    write(path, &bytes)
}

fn directory(path: &Path) -> Result<()> {
    fs::create_dir(path).with_context(|| format!("Choose a new directory: {}", path.display()))
}

pub fn recording(original: Option<&Path>) -> Result<Save> {
    let before = if let Some(file) = original {
        save(file)?
    } else {
        let b = compose::example().map_err(Error::msg)?;
        compose::compose(b.mission, &b.sheet)
            .map_err(|e| anyhow!("Guide failed: {}", json!(e)))?
            .save
    };
    before.verify().map_err(Error::msg)?;
    Ok(before)
}

pub fn edge(attack: Attack, out: &Path, before: Save) -> Result<Value> {
    let edge = crate::edge::find(&before, attack)?;
    directory(out)?;
    init(
        attack,
        &out.join("inside"),
        before.clone(),
        Some((edge.sample, edge.inside_by)),
    )?;
    init(
        attack,
        &out.join("outside"),
        before,
        Some((edge.sample, edge.outside_by)),
    )?;
    let result = json!({"ok":true,"version":1,"attack":attack,"edge":edge});
    pretty(&out.join("edge.json"), &result)?;
    Ok(result)
}

pub fn init(
    attack: Attack,
    out: &Path,
    mut before: Save,
    edit: Option<(usize, i64)>,
) -> Result<Value> {
    let weapon = attack.weapon(&mut before.mission.weapons);
    let mut track = attack.init(weapon);
    if let Some((sample, by)) = edit {
        track.shift_height(sample, by);
    }
    let motion = path::animation(weapon)?;
    let count = weapon.path.len();
    directory(out)?;
    let author = out.join("source");
    directory(&author)?;
    write(&author.join("motion.json"), &motion)?;
    pretty(&author.join("settings.json"), &path::settings())?;
    write(&out.join("original.json"), &serde_json::to_vec(&before)?)?;
    pretty(&out.join("strike.json"), &track)?;
    Ok(json!({"ok":true,"version":1,"track":track,"samples":count,"source_inputs":before.tick}))
}

fn inspect(source: &Path, out: &Path, track: &Track) -> Result<Value> {
    let motion = std::path::absolute(source.join("motion.json"))?;
    let out = std::path::absolute(out)?;
    file(&motion, SOURCE)?;
    let settings = read(&source.join("settings.json"), CONFIG)?;
    // Preserve duplicate fields for the strict description parser.
    let _: serde::de::IgnoredAny = serde_json::from_slice(&settings)?;
    let objects = out.join("objects");
    let assets = out.join("assets");
    directory(&objects)?;
    directory(&assets)?;
    let store = Store::open(&objects)?;
    let (id, _) = store.register(&motion)?;
    let desc = format!(
        r#"{{"version":2,"id":"{}","type":"scene","dependencies":[],"source":{},"settings":{}}}"#,
        track.asset,
        serde_json::to_string(&id)?,
        std::str::from_utf8(&settings)?
    );
    let asset = Description::parse(desc.as_bytes())?;
    write(&assets.join("swing.json"), &serde_json::to_vec(&asset)?)?;
    let graph = Graph::open(&assets)?;
    graph.inspect_space(&track.asset, Some((&store, [0; 3])))
}

pub fn bake(project: &Path, out: &Path, source: Option<&Path>) -> Result<Value> {
    let config = read(&project.join("strike.json"), CONFIG)?;
    let track: Track = serde_json::from_slice(&config)?;
    ensure!(
        serde_json::from_slice::<Value>(&config)? == json!(track),
        "Use named fields in strike.json"
    );
    track.validate()?;
    let mut original = save(&project.join("original.json"))?;
    let original_path = track
        .attack
        .weapon(&mut original.mission.weapons)
        .path
        .clone();
    let default = project.join("source");
    directory(out)?;
    let probe = inspect(source.unwrap_or(&default), out, &track)?;
    let provenance = json!({"id":track.asset,"source":probe["source"],"space":probe["space"]});
    let baked = track.bake(probe)?;
    let changed = (0..original_path.len().max(baked.path.len()))
        .filter(|&i| original_path.get(i) != baked.path.get(i))
        .collect::<Vec<_>>();
    let mut report = json!({"ok":true,"version":1,"asset":provenance,"track":track,"times":baked.times,
        "measured_units":baked.samples,"before_path":original_path,"path":baked.path,"changed_samples":changed});
    let comparison = replay::compare(&original, track.attack, baked.path)?;
    let variant = comparison.after;
    report["comparison"] = comparison.report;
    let guide = compose::Brief {
        mission: variant.mission.clone(),
        sheet: compose::Sheet {
            version: 1,
            cues: vec![],
        },
    };
    let briefing = serde_json::to_vec(&guide)?;
    ensure!(
        briefing.len() <= compose::MAX_BRIEF,
        "Guide exceeds its byte limit"
    );
    let encoded = serde_json::to_vec(&variant)?;
    ensure!(
        Save::read(&encoded).map_err(Error::msg)? == variant,
        "Variant did not round-trip"
    );
    write(&out.join("before.json"), &serde_json::to_vec(&original)?)?;
    write(&out.join("after.json"), &encoded)?;
    write(&out.join("guide.json"), &briefing)?;
    let encoded = serde_json::to_string(&report)?;
    let page = include_str!("arc.html").replace("\r\n", "\n").replacen(
        "__STRIKE_DATA__",
        &encoded.replace('<', "\\u003c"),
        1,
    );
    write(&out.join("index.html"), page.as_bytes())?;
    write(&out.join("report.json"), encoded.as_bytes())?;
    Ok(report)
}

pub fn aim(
    before: Save,
    input: u32,
    slot: u8,
    zone: taktvale_action::hunt::Zone,
    out: &Path,
) -> Result<Value> {
    let pick = crate::aim::propose(&before, slot, input, zone)?;
    directory(out)?;
    let project = out.join("project");
    let baked = out.join("result");
    init(
        pick.attack,
        &project,
        before.clone(),
        Some((pick.sample, pick.by)),
    )?;
    let report = bake(&project, &baked, None)?;
    let after = save(&baked.join("after.json"))?;
    let corrected = crate::aim::confirm(&pick, &before, &after)?;
    let result = json!({
        "version":1,"ok":true,"proposal":pick,"confirmed":corrected,
        "first_changed_hits":report["comparison"]["first_changed_hits"],
        "source_inputs":before.tick,"common_inputs":after.tick,
        "source_trace":before.trace,"result_trace":after.trace,
        "project":"project/strike.json","recording":"result/after.json",
        "comparison":"result/index.html"
    });
    pretty(&out.join("aim.json"), &result)?;
    Ok(result)
}
