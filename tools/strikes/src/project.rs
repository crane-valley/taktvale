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
use taktvale_action::frontier::{
    Journal, compose,
    crew::{Placement, Recording},
    world::MAX_WORLD_SAVE,
};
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

#[derive(Clone)]
pub struct Original {
    tape: Recording,
    placement: Option<Placement>,
}

impl Original {
    fn checked(tape: Recording) -> Result<Self> {
        let placement = match &tape {
            Recording::Local(plain) => {
                plain.verify().map_err(Error::msg)?;
                None
            }
            Recording::Placed(world) => {
                let log = world.verify().map_err(Error::msg)?;
                Some(Placement {
                    anchor: log.anchor(),
                    first_tick: log.first_tick(),
                })
            }
        };
        Ok(Self { tape, placement })
    }

    fn read(path: &Path) -> Result<Self> {
        Self::checked(Recording::read(&read(path, MAX_WORLD_SAVE)?)?)
    }

    fn clocks(&self, report: &mut Value, after: Option<&Recording>, boundary: Option<u32>) {
        if let (Recording::Placed(before), Some(place)) = (&self.tape, self.placement) {
            let mut stamps = json!({"before":before.summary()});
            if let Some(Recording::Placed(v)) = after {
                stamps["after"] = v.summary();
            }
            // Every reported contact belongs to the verified shared input prefix.
            if let Some(t) = boundary {
                stamps["world_tick"] = json!((place.first_tick.0 + u64::from(t)).to_string());
            }
            report["world"] = stamps;
        }
    }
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

pub fn recording(original: Option<&Path>) -> Result<Original> {
    if let Some(file) = original {
        return Original::read(file);
    }
    let b = compose::example().map_err(Error::msg)?;
    let save = compose::compose(b.mission, &b.sheet)
        .map_err(|e| anyhow!("Guide failed: {}", json!(e)))?
        .save;
    Original::checked(Recording::Local(save))
}

pub fn edge(attack: Attack, out: &Path, before: Original) -> Result<Value> {
    let edge = crate::edge::find(before.tape.local(), attack)?;
    let mut result = json!({"ok":true,"version":1,"attack":attack,"edge":edge});
    before.clocks(&mut result, None, Some(edge.boundary));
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
    pretty(&out.join("edge.json"), &result)?;
    Ok(result)
}

pub fn init(
    attack: Attack,
    out: &Path,
    before: Original,
    edit: Option<(usize, i64)>,
) -> Result<Value> {
    let weapon = attack.current(&before.tape.local().mission.weapons);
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
    write(
        &out.join("original.json"),
        &serde_json::to_vec(&before.tape)?,
    )?;
    pretty(&out.join("strike.json"), &track)?;
    let mut result = json!({"ok":true,"version":1,"track":track,"samples":count,"source_inputs":before.tape.local().tick});
    before.clocks(&mut result, None, None);
    Ok(result)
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
    let original = Original::read(&project.join("original.json"))?;
    let original_path = track
        .attack
        .current(&original.tape.local().mission.weapons)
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
    let comparison = replay::compare(original.tape.local(), track.attack, baked.path)?;
    let variant = Recording::capture(comparison.after, original.placement)?;
    let first = comparison.report["first_changed_hits"]["boundary"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok());
    report["comparison"] = comparison.report;
    original.clocks(&mut report, Some(&variant), first);
    let guide = compose::Brief {
        mission: variant.local().mission.clone(),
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
        Recording::read(&encoded)? == variant,
        "Variant did not round-trip"
    );
    if original.placement.is_some() {
        let start = Journal::new(guide.mission).map_err(Error::msg)?;
        let entry = Recording::capture(start, original.placement)?;
        write(&out.join("start.json"), &serde_json::to_vec(&entry)?)?;
    }
    write(
        &out.join("before.json"),
        &serde_json::to_vec(&original.tape)?,
    )?;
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
    before: Original,
    input: u32,
    slot: u8,
    zone: taktvale_action::hunt::Zone,
    out: &Path,
) -> Result<Value> {
    let source = before.tape.local();
    let pick = crate::aim::propose(source, slot, input, zone)?;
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
    let edited = Original::read(&baked.join("after.json"))?;
    ensure!(
        before.placement == edited.placement,
        "Placement changed during correction"
    );
    let after = edited.tape.local();
    let corrected = crate::aim::confirm(&pick, source, after)?;
    let mut result = json!({
        "version":1,"ok":true,"proposal":pick,"confirmed":corrected,
        "first_changed_hits":report["comparison"]["first_changed_hits"],
        "source_inputs":source.tick,"common_inputs":after.tick,
        "source_trace":source.trace,"result_trace":after.trace,
        "project":"project/strike.json","recording":"result/after.json",
        "comparison":"result/index.html"
    });
    before.clocks(&mut result, Some(&edited.tape), Some(pick.boundary));
    pretty(&out.join("aim.json"), &result)?;
    Ok(result)
}
