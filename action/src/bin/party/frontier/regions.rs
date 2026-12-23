use super::{MAX_WORLD_SAVE, Path, Result, Value, json, read};
use taktvale_action::frontier::world::{WorldSave, handoff};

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
        ("bootstrap", [member, group, seed]) => {
            handoff::quorum::bootstrap(root, member, group, world(seed)?)?
        }
        ("serve", [member, group, a, b, c, options @ ..]) => {
            let serve = match options {
                [] => handoff::quorum::serve,
                [flag] if flag == "--auto-failover" => handoff::quorum::serve_auto,
                _ => return Err("Expected optional --auto-failover".into()),
            };
            serve(
                root,
                member,
                group,
                [a.parse()?, b.parse()?, c.parse()?],
                std::io::stdin().lock(),
                std::io::stdout().lock(),
            )?
        }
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
        _ => return Err("Expected bootstrap NEW_DIR MEMBER GROUP WORLD_FILE, serve DIR MEMBER GROUP A B C [--auto-failover], create NEW_DIR WORLD_FILE, inspect DIR, advance DIR WRITER TIP BOUNDARY [--tape WORLD_FILE], offer DIR NEW_FILE, commit DIR WRITER BOUNDARY RECEIPT or export DIR NEW_FILE".into()),
    };
    out["op"] = json!(op);
    out["ok"] = json!(true);
    Ok(out)
}
