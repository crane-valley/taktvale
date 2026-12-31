use super::*;
use serde::Deserialize;
use std::{
    io::{BufRead, Write},
    sync::mpsc,
    thread,
};
use taktvale_host::{publication, replication::DEFAULT_GRACE, socket::port};
use taktvale_settlement::{
    Task,
    brief::{Brief, EXAMPLE},
    host::{Clock, Guest, Host, Role, Tour},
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
    const USAGE: &str =
        "Expected serve WORLD ADDRESS [--guided|--race] [--observe PORT] [--record NEW_PLAN]";
    let [root, addr, flags @ ..] = args else {
        return Err(USAGE.into());
    };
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
    let record = match flags {
        [] => None,
        [key, path] if key == "--record" => {
            if Path::new(path).try_exists()? {
                return Err("Choose a new recording file".into());
            }
            store.plan()?;
            Some(Path::new(path))
        }
        _ => return Err(USAGE.into()),
    };
    let mut host = Host::listen(store, port(addr)?, clock)?;
    let observations = observe
        .map(|port| host.observe(port, DEFAULT_GRACE))
        .transpose()?;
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
    let listening = format!("127.0.0.1:{}", host.port()?);
    let mut ready = json!({"version":1,"listening":listening,"clock":clock,"cursor":host.store().cursor(),"tip":host.store().tip()});
    if let Some(port) = observations {
        ready["observations_port"] = json!(port);
    }
    emit(ready)?;
    host.run(|| rx.try_recv().is_ok())?;
    let (store, _) = host.finish()?;
    if let (Some(path), Some(files)) = (record, store.files()) {
        publication::export(files, path, &serde_json::to_vec(&store.plan()?)?)?;
    }
    Ok(store.view())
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
    let mut peer = Guest::join(port(addr)?, role, &mut None, || false)?;
    emit(
        json!({"version":1,"role":role,"clock":peer.clock(),"race":peer.race(),"current":peer.store().view()}),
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
            Operation::Poll(name) if name == "sync" => peer.request(None)?,
            Operation::Poll(name) if name == "leave" => break,
            Operation::Poll(_) => return Err("Expected sync or leave".into()),
            Operation::Order { task } => {
                let Role::Builder(id) = role else {
                    return Err("Choose a builder to use a task".into());
                };
                let order = peer
                    .camp()
                    .next(id, task)
                    .ok_or("Wait for the pending order")?;
                peer.request(Some(Input::Issue(order)))?
            }
            Operation::Submit(input) => peer.request(Some(input))?,
        };
        emit(json!({"version":1,"role":role,"update":update,"current":peer.store().view()}))?;
    }
    Ok(json!({"left":role,"cursor":peer.store().cursor(),"tip":peer.store().tip()}))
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
    let report = Tour::play(port(addr)?, &plan, end)?;
    Ok(serde_json::to_value(report)?)
}
