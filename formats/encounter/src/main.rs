mod replay;

use blake3::Hash;
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    process::{self, ExitCode},
};
use taktvale_action::hunt::{Hunt, MAX_BYTES};
use taktvale_encounter::{self as encounter, INDEX_BYTES, Index, MAX_BINARY, Result, Table};

fn input(path: &OsStr, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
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
    let parent = output.parent().ok_or("output_path")?;
    if output.try_exists().map_err(|_| "output_path")? {
        return Err("output_exists");
    }
    let stage = parent.join(format!(".encounter-{}.tmp", process::id()));
    if stage == output {
        return Err("output_path");
    }
    let mut file = File::create_new(&stage).map_err(|_| "stage_create")?;
    let wrote = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = wrote
        .map_err(|_| "stage_write")
        .and_then(|()| fs::hard_link(&stage, output).map_err(|_| "publish_failed"));
    fs::remove_file(&stage).map_err(|_| "stage_cleanup")?;
    result
}

fn id(raw: &OsStr) -> Result<Hash> {
    let text = raw.to_str().ok_or("expected_id")?;
    if text.len() != 64 || !text.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f')) {
        return Err("expected_id");
    }
    Hash::from_hex(text).map_err(|_| "expected_id")
}

fn describe(bytes: &[u8], root: Hash) -> Result<Value> {
    let index = Index::read(bytes.get(..INDEX_BYTES).ok_or("short_index")?, root)?;
    let ranges: Vec<_> = index
        .ranges()
        .iter()
        .map(|r| {
            json!({
                "table":r.table.name(),"offset":r.offset,"bytes":r.len(),"count":r.count,
                "stride":r.stride,"blake3_256":r.digest.to_hex().as_str()
            })
        })
        .collect();
    Ok(
        json!({"version":1,"bytes":bytes.len(),"index_bytes":INDEX_BYTES,
        "index_blake3_256":root.to_hex().as_str(),
        "file_blake3_256":blake3::hash(bytes).to_hex().as_str(),"ranges":ranges}),
    )
}

fn execute() -> Result<(u8, Value)> {
    let args: Vec<_> = env::args_os().skip(1).take(7).collect();
    let names = |tables: Vec<Table>| tables.into_iter().map(Table::name).collect::<Vec<_>>();
    let value = match args.as_slice() {
        [op] if op == "schema" || op == "--help" => json!({
            "version":1,"format":encounter::FORMAT,
            "max_source_bytes":MAX_BYTES,"max_product_bytes":MAX_BINARY,
            "identity":"index_blake3_256",
            "operations":{
                "cook":["source","new_file"],
                "inspect":["file","id"],
                "run":["file","id"],
                "record":["file","id","boundary","new_recording"],
                "check":["source","file","id"],
                "recook":["source","base","base_id","new_file"],
                "update":["base","base_id","revision","revision_id","new_file"]
            },
            "exit":{"0":"ok","2":"error","3":"mismatch","5":"no_defeat"}
        }),
        [op, src, dest] if op == "cook" => {
            let bytes = encounter::cook(&input(src, MAX_BYTES)?)?;
            let value = describe(&bytes, encounter::identity(&bytes)?)?;
            publish(dest, &bytes)?;
            value
        }
        [op, src, prior, old_id, dest] if op == "recook" => {
            let change = encounter::recook(
                &input(src, MAX_BYTES)?,
                &input(prior, MAX_BINARY)?,
                id(old_id)?,
            )?;
            let mut value = describe(&change.bytes, encounter::identity(&change.bytes)?)?;
            value["cook"] = json!({"encoded":names(change.encoded),"reused":names(change.reused)});
            publish(dest, &change.bytes)?;
            value
        }
        [op, file, root, until, dest] if op == "record" => {
            let boundary = until
                .to_str()
                .and_then(|t| t.parse().ok())
                .ok_or("invalid_boundary")?;
            let game = encounter::open(&input(file, MAX_BINARY)?, id(root)?)?;
            let (bytes, report) = replay::record(game, boundary)?;
            publish(dest, &bytes)?;
            report
        }
        [op, file, root] if op == "inspect" || op == "run" => {
            let bytes = input(file, MAX_BINARY)?;
            let root = id(root)?;
            let game = encounter::open(&bytes, root)?;
            if op == "run" {
                let report = replay::run(game)?;
                return Ok((
                    if report["summary"]["defeats"] == 0 {
                        5
                    } else {
                        0
                    },
                    report,
                ));
            }
            let mut value = describe(&bytes, root)?;
            value["encounter"] = json!(game.script());
            value
        }
        [op, src, file, root] if op == "check" => {
            let source = Hunt::read(&input(src, MAX_BYTES)?).map_err(|e| e.code())?;
            let game = encounter::open(&input(file, MAX_BINARY)?, id(root)?)?;
            let result = replay::compare(source, game)?;
            return Ok((if result["matches"] == true { 0 } else { 3 }, result));
        }
        [op, old, old_id, new, new_id, dest] if op == "update" => {
            let root = id(new_id)?;
            let mut old_file = File::open(old).map_err(|_| "base_open")?;
            let mut new_file = File::open(new).map_err(|_| "update_open")?;
            let patch = encounter::update(&mut old_file, id(old_id)?, &mut new_file, root)?;
            let mut value = describe(&patch.bytes, root)?;
            value["read"] = json!({"base_bytes":patch.old_read,"update_bytes":patch.new_read,
                "reused":names(patch.reused),"fetched":names(patch.fetched)});
            publish(dest, &patch.bytes)?;
            value
        }
        _ => return Err("usage"),
    };
    Ok((0, value))
}

fn main() -> ExitCode {
    let (code, value) = execute().unwrap_or_else(|error| (2, json!({"version":1,"error":error})));
    println!("{value}");
    ExitCode::from(code)
}
