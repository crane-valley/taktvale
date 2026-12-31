use super::{MAX_WORLD_SAVE, Path, Result, Value, json, read};
use taktvale_expedition::frontier::world::{WorldSave, handoff};

fn world(file: &str) -> Result<WorldSave> {
    Ok(WorldSave::read(&read(Path::new(file), MAX_WORLD_SAVE)?)?)
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [op, dir, rest @ ..] = args else {
        return Err("Expected regions OP DIR ...".into());
    };
    let root = Path::new(dir);
    let mut out = match (op.as_str(), rest) {
        ("create", [seed]) => handoff::create(root, world(seed)?)?,
        ("inspect", []) => handoff::inspect(root)?,
        ("advance", [writer, tip, until, source @ ..]) => {
            let tape = match source {
                [] => None,
                [key, file] if key == "--tape" => Some(world(file)?),
                _ => return Err("Expected --tape WORLD_FILE".into()),
            };
            handoff::advance(root, writer, tip, until.parse()?, tape.as_ref())?
        }
        ("offer", [file]) => handoff::offer(root, Path::new(file))?,
        ("commit", [writer, boundary, receipt]) => {
            let confirmed = handoff::commit(root, writer, boundary.parse()?, receipt)?;
            json!({"version":1, "confirmed":confirmed})
        }
        ("export", [file]) => handoff::export(root, Path::new(file))?,
        _ => return Err("Expected create NEW_DIR WORLD_FILE, inspect DIR, advance DIR WRITER TIP BOUNDARY [--tape WORLD_FILE], offer DIR NEW_FILE, commit DIR WRITER BOUNDARY RECEIPT or export DIR NEW_FILE".into()),
    };
    out["op"] = json!(op);
    out["ok"] = json!(true);
    Ok(out)
}
