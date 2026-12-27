use super::*;
use serde::Deserialize;
use std::{
    io::{BufRead, Write},
    sync::mpsc,
    thread,
};
use taktvale_action::camp::{
    Task,
    brief::{Brief, EXAMPLE},
    store::session::{Client, Clock, Guide, Role, Server, endpoint},
};

fn brief(data: &[u8]) -> Result<Plan> {
    let plan = Brief::read(data)?
        .compose()
        .map_err(|p| format!("Cannot compose settlement {}", json!(p)))?;
    Ok(plan.plan)
}
pub(super) fn source(args: &[String]) -> Result<Plan> {
    match args {
        [name] if name == "--hearthstead" => brief(EXAMPLE.as_bytes()),
        [name] if name == "--sample" => sample(),
        [flag, path] if flag == "--brief" => brief(&read(File::open(path)?)?),
        [path] if !path.starts_with("--") => Ok(Plan::read(&read(File::open(path)?)?)?),
        _ => Err("Expected --hearthstead, --sample, --brief FILE or PLAN".into()),
    }
}
fn emit(value: Value) -> Result<()> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}
pub(super) fn serve(args: &[String]) -> Result<Value> {
    const USAGE: &str = "Expected serve WORLD ADDRESS [--guided|--race] [--observe PORT] [--record NEW_PLAN [--from SOURCE]]";
    let [root, addr, flags @ ..] = args else {
        return Err(USAGE.into());
    };
    let addr = endpoint(addr)?;
    let (clock, flags) = match flags {
        [mode, tail @ ..] if mode == "--guided" => (Clock::Guided, tail),
        [mode, tail @ ..] if mode == "--race" => (Clock::Race, tail),
        _ => (Clock::Live, flags),
    };
    let (observe, flags) = match flags {
        [key, port, rest @ ..] if key == "--observe" => (Some(port.parse()?), rest),
        _ => (None, flags),
    };
    let store = Store::open(Path::new(root))?;
    let recording = match flags {
        [] => None,
        [key, path, from @ ..] if key == "--record" => {
            let path = Path::new(path);
            if path.try_exists()? {
                return Err("Choose a new recording file".into());
            }
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .canonicalize()?;
            if parent.starts_with(Path::new(root).canonicalize()?) || !parent.is_dir() {
                return Err("Choose a recording path outside the settlement".into());
            }
            let plan = match from {
                [] if store.cursor() == 0 => Plan {
                    map: store.camp().map().clone(),
                    inputs: vec![],
                },
                [flag, rest @ ..] if flag == "--from" => source(rest)?,
                _ => return Err("Provide the existing plan prefix with --from SOURCE".into()),
            };
            Some((path, plan))
        }
        _ => return Err(USAGE.into()),
    };
    let mut server = Server::bind(store, addr, clock)?;
    let observations = observe
        .map(|port| server.enable_observations(port, taktvale_action::replication::DEFAULT_GRACE))
        .transpose()?;
    let output = if let Some((path, plan)) = recording {
        server.record(plan)?;
        Some(path)
    } else {
        None
    };
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("settlement-console".into())
        .spawn(move || {
            for line in io::stdin()
                .lock()
                .take(4096)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if line.trim() == "stop" {
                    let _ = tx.send(());
                    break;
                }
            }
        })?;
    server.prepare()?;
    let mut ready = json!({"version":1,"listening":server.local_addr()?.to_string(),"clock":clock,"cursor":server.store().cursor(),"tip":server.store().tip()});
    if let Some(port) = observations {
        ready["observations_port"] = json!(port);
    }
    emit(ready)?;
    server.run(|| rx.try_recv().is_ok())?;
    if let Some(path) = output {
        server.export_recording(path)?;
    }
    Ok(server.store().view())
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Operation {
    Poll(String),
    Order { task: Task },
    Submit(Input),
}
pub(super) fn join(args: &[String]) -> Result<Value> {
    let [addr, seat] = args else {
        return Err("Expected join ADDRESS 1|2|3|4|watch|director".into());
    };
    let role = Role::parse(seat)?;
    let mut peer = Client::join(endpoint(addr)?, role)?;
    emit(
        json!({"version":1,"role":role,"clock":peer.clock(),"update":peer.joined,"current":peer.replica().view()}),
    )?;
    let mut input = io::stdin().lock();
    loop {
        let mut buf = vec![];
        let n = input.by_ref().take(4097).read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if n > 4096 {
            return Err("Expected a command of at most 4096 bytes".into());
        }
        let update = match serde_json::from_slice(&buf)? {
            Operation::Poll(name) if name == "sync" => peer.sync()?,
            Operation::Poll(name) if name == "leave" => break,
            Operation::Poll(_) => return Err("Expected sync or leave".into()),
            Operation::Order { task } => {
                let Role::Builder(id) = role else {
                    return Err("Choose a builder to use a task".into());
                };
                let order = peer
                    .replica()
                    .camp()
                    .next(id, task)
                    .ok_or("Wait for the pending order")?;
                peer.submit(Input::Issue(order))?
            }
            Operation::Submit(input) => peer.submit(input)?,
        };
        emit(json!({"version":1,"role":role,"update":update,"current":peer.replica().view()}))?;
    }
    Ok(json!({"left":role,"cursor":peer.replica().cursor(),"tip":peer.replica().tip()}))
}
pub(super) fn tour(args: &[String]) -> Result<Value> {
    let [addr, stop, source_args @ ..] = args else {
        return Err("Expected tour ADDRESS COUNT SOURCE".into());
    };
    let plan = source(source_args)?;
    let end = if stop == "end" {
        plan.inputs.len()
    } else {
        stop.parse()?
    };
    let report = Guide::join(endpoint(addr)?)?.run(&plan, end)?;
    Ok(serde_json::to_value(report)?)
}
