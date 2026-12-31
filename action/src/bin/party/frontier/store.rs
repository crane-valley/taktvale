use super::*;

pub(super) fn host(args: &[String]) -> Result<Log> {
    match args {
        [k, dir] if k == "--world" => Ok(Log::open(Path::new(dir))?),
        _ => source(args),
    }
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let [op, dir, rest @ ..] = args else {
        return Err(
            "Expected frontier lab, serve, bot, create, inspect, advance, append or export".into(),
        );
    };
    let path = Path::new(dir);
    let mut log = if op == "create" {
        source(rest)?.create(path)?
    } else {
        if !matches!(op.as_str(), "inspect" | "export" | "append" | "advance") {
            return Err("Unknown expedition command".into());
        }
        Log::open(path)?
    };
    let before = log.boundary();
    match (op.as_str(),rest){
        ("inspect",[])|("create",_)=>{}
        ("advance",[to])=>log.advance_to(to.parse()?)?,
        ("append",[file])=>{let longer=recording(Path::new(file))?.restore()?;log.follow(&longer)?;}
        ("export",[file])=>{
            let file=Path::new(file);
            log.export_recording(file)?;
            if recording(file)?.restore()?.recording()?!=log.recording()?{return Err("Export diverged".into());}
        }
        _=>return Err("Expected create NEW_DIR [SOURCE], inspect DIR, advance DIR BOUNDARY, append DIR SAVE or export DIR NEW_FILE".into())
    }
    report(
        json!({"version":1,"op":op,"before":before,"tick":log.boundary(),"finished":log.done(),
    "committed":log.boundary()-before,"run":log.game().report()}),
        &log,
    )
}
