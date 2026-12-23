mod atlas;
mod book_cli;
mod check;

use serde_json::{Value, json};
use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    process::{self, ExitCode},
};
use taktvale_action::frontier::{
    Journal, MAX_BYTES, Mission,
    compose::{self, Brief},
    crew::Recording,
    world::MAX_WORLD_SAVE,
};
use taktvale_expedition::{self as trip, FORMAT, MAX_PRODUCT, Result};

fn input(path: &OsStr, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| "input_open")?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "input_read")?;
    if bytes.len() > limit {
        return Err("input_limit");
    }
    Ok(bytes)
}

fn publish(path: &OsStr, bytes: &[u8]) -> Result<()> {
    let output = Path::new(path);
    if output.try_exists().map_err(|_| "output_path")? {
        return Err("output_exists");
    }
    let parent = output.parent().ok_or("output_path")?;
    let stage = parent.join(format!(".trip-{}.tmp", process::id()));
    if stage == output {
        return Err("output_path");
    }
    let mut f = File::create_new(&stage).map_err(|_| "stage_create")?;
    let result = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    let published = result
        .map_err(|_| "stage_write")
        .and_then(|()| fs::hard_link(&stage, output).map_err(|_| "publish_failed"));
    fs::remove_file(&stage).map_err(|_| "stage_cleanup")?;
    published
}

fn source(kind: &OsStr, path: &OsStr) -> Result<Recording> {
    if kind == "mission" {
        let mut game = Journal::new(Mission::read(&input(path, MAX_BYTES)?)?)?;
        while !game.game().finished() {
            game.step(game.game().scripted())?;
        }
        return Ok(Recording::Local(game.save()));
    }
    if kind == "brief" {
        let data = input(path, compose::MAX_BRIEF)?;
        let b: Brief = serde_json::from_slice(&data).map_err(|_| "invalid_brief")?;
        if serde_json::from_slice::<Value>(&data).map_err(|_| "invalid_brief")? != json!(&b)
            || serde_json::to_vec(&b.sheet)
                .map_err(|_| "invalid_sheet")?
                .len()
                > compose::MAX_BYTES
        {
            return Err("invalid_brief");
        }
        let trial = compose::compose(b.mission, &b.sheet).map_err(|err| err.code)?;
        return Ok(Recording::Local(trial.save));
    }
    if kind == "save" {
        return Recording::read(&input(path, MAX_WORLD_SAVE)?).map_err(|_| "invalid_save");
    }
    Err("source_kind")
}

fn summarize(recording: &Recording) -> Value {
    let save = recording.local();
    let mut value = json!({"version":1,"mission":save.source,"tick":save.tick,
        "state":save.state,"trace":save.trace});
    if let Recording::Placed(world) = recording {
        value["world"] = world.summary();
    }
    value
}

fn load(path: &OsStr, id: &OsStr) -> Result<trip::Loaded> {
    trip::open(&input(path, MAX_PRODUCT)?, id.to_str().ok_or("invalid_id")?)
}

fn execute() -> Result<(u8, Value)> {
    let args: Vec<_> = env::args_os().skip(1).take(9).collect();
    let value = match args.as_slice() {
        [op] if op == "schema" || op == "--help" => json!({
            "version":1,"format":FORMAT,"max_product_bytes":MAX_PRODUCT,"identity":"file_blake3_256",
            "sources":["mission","brief","save"],"book":book_cli::schema(),
            "operations":{
                "cook":["kind","source","new_file"],"run":["file","id"],
                "check":["kind","source","file","id"],"inspect":["file","id"],
                "export":["file","id","new_save"],"finish":["file","id","new_save"],
                "cut":["file","id","boundary","new_save"]
            },"exit":{"0":"ok","2":"error","3":"mismatch"}
        }),
        [op, rest @ ..] if op == "book" => return book_cli::execute(rest),
        [op, kind, path, new] if op == "cook" => {
            let save = source(kind, path)?;
            let product = trip::cook(&save)?;
            let mut value = summarize(&save);
            value["format"] = json!(FORMAT);
            value["file_blake3_256"] = json!(trip::identity(&product));
            value["bytes"] = json!(product.len());
            publish(new, &product)?;
            value
        }
        [op, path, id] if op == "run" || op == "inspect" => {
            let loaded = load(path, id)?;
            let mut value = summarize(&loaded.recording);
            value["stage"] = json!(loaded.stage);
            value["finished"] = json!(loaded.finished);
            value["camp"] = json!(loaded.camp);
            value["progress"] = json!(loaded.progress);
            value["turns"] = json!({"encoding":loaded.input_encoding,"bytes":loaded.input_bytes});
            if op == "inspect" {
                value["mission_data"] = json!(loaded.recording.local().mission);
            }
            value
        }
        [op, kind, src, path, id] if op == "check" => {
            let loaded = load(path, id)?;
            let original = source(kind, src)?;
            if kind == "save" {
                match &original {
                    Recording::Local(s) => {
                        s.verify()?;
                    }
                    Recording::Placed(s) => {
                        s.verify()?;
                    }
                }
            }
            let result = check::compare(&original, &loaded.recording)?;
            return Ok((if result["matches"] == true { 0 } else { 3 }, result));
        }
        [op, path, id, new] if op == "export" || op == "finish" => {
            let mut record = load(path, id)?.recording;
            if op == "finish" {
                record = record.scripted_end().map_err(|_| "resume_failed")?;
            }
            save(&record, new)?
        }
        [op, path, id, boundary, new] if op == "cut" => {
            let loaded = load(path, id)?;
            let old = loaded.recording.local();
            let end: u32 = boundary
                .to_str()
                .and_then(|v| v.parse().ok())
                .ok_or("invalid_boundary")?;
            if end > old.tick {
                return Err("invalid_boundary");
            }
            let mut journal = Journal::new(old.mission.clone())?;
            for t in 0..end {
                journal.step(old.at(t)?)?;
            }
            let record =
                Recording::capture(journal, loaded.placement).map_err(|_| "invalid_placement")?;
            save(&record, new)?
        }
        _ => return Err("usage"),
    };
    Ok((0, value))
}

fn save(record: &Recording, new: &OsStr) -> Result<Value> {
    let bytes = serde_json::to_vec(record).map_err(|_| "save_failed")?;
    if bytes.len() > MAX_WORLD_SAVE {
        return Err("save_limit");
    }
    publish(new, &bytes)?;
    Ok(summarize(record))
}

fn main() -> ExitCode {
    let (status, reply) = execute().unwrap_or_else(|code| (2, json!({"version":1,"error":code})));
    println!("{reply}");
    ExitCode::from(status)
}
