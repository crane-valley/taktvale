#[path = "frontier/regions.rs"]
mod regions;
#[path = "frontier/store.rs"]
mod store;
use super::{File, Path, Read, Result, Value, env, fs, json, write_new};
use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
use taktvale_expedition::{
    frontier::{MAX_BYTES, Mission, SAMPLE, world::MAX_WORLD_SAVE},
    host::{Guest, Host, Log, Recording, Timeline, Voyage},
};
use taktvale_host::{replication::DEFAULT_GRACE, socket::LOBBY_BUDGET};

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("Expedition input too large".into());
    }
    Ok(bytes)
}
fn recording(path: &Path) -> Result<Recording> {
    Ok(Recording::read(&read(path, MAX_WORLD_SAVE)?)?)
}

fn world(log: &Log) -> Result<Value> {
    Ok(match log.world().placed() {
        Some(placed) => placed.save()?.summary(),
        None => Value::Null,
    })
}

fn report(mut value: Value, log: &Log) -> Result<Value> {
    if log.world().placed().is_some() {
        value["world"] = world(log)?;
    }
    Ok(value)
}

fn source(args: &[String]) -> Result<Log> {
    match args {
        [] => Ok(Timeline::begin(Mission::read(SAMPLE.as_bytes())?, None)?),
        [flag, path] if flag == "--mission" => {
            let mission = Mission::read(&read(Path::new(path), MAX_BYTES)?)?;
            Ok(Timeline::begin(mission, None)?)
        }
        [flag, path] if flag == "--resume" => Ok(recording(Path::new(path))?.restore()?),
        _ => Err("Use --mission FILE or --resume SAVE".into()),
    }
}
fn persist(path: &Path, save: &Recording) -> Result<()> {
    let mut f = File::create_new(path)?;
    use std::io::Write;
    f.write_all(&serde_json::to_vec(save)?)?;
    f.sync_all()?;
    if recording(path)?.restore()?.recording()? != *save {
        return Err("Recording diverged".into());
    }
    Ok(())
}
fn bot(port: u16, slot: u8, args: &[String]) -> Result<Value> {
    let (limit, rest) = match args {
        [k, n, rest @ ..] if k == "--until" => (Some(n.parse::<u32>()?), rest),
        _ => (None, args),
    };
    let (output, rest) = match rest {
        [k, file, rest @ ..] if k == "--record" => (Some(Path::new(file)), rest),
        _ => (None, rest),
    };
    let mut known = match rest {
        [] => None,
        [k, file] if k == "--resume" => Some(recording(Path::new(file))?.restore()?),
        _ => {
            return Err(
                "Expected frontier bot PORT SLOT [--until TICK] [--record NEW_SAVE] [--resume SAVE]"
                    .into(),
            );
        }
    };
    if output.is_some_and(Path::exists) {
        return Err("Expected a new output".into());
    }
    let mut guest = Guest::join(port, slot, false, &mut known, || false)?;
    if limit.is_some_and(|t| t <= guest.log().boundary() || t >= guest.log().game().mission().ticks)
    {
        return Err("Expected an interior stop after the present turn".into());
    }
    while !guest.ended() && Some(guest.log().boundary()) != limit {
        guest.next(|| None, || false)?;
    }
    let captured = guest.log().recording()?;
    let save = captured.local();
    let result = json!({"slot":slot,"tick":save.tick,"trace":save.trace,"state":save.state,
        "traffic":guest.traffic(),"ended":guest.ended()});
    let result = report(result, guest.log())?;
    drop(guest);
    if let Some(path) = output {
        persist(path, &captured)?;
    }
    Ok(result)
}

fn period(ticks: u32) -> Duration {
    Duration::from_nanos(u64::from(ticks) * 1_000_000_000 / 60)
}

#[derive(Clone, Copy)]
struct Gap {
    slot: u8,
    leave: u32,
    back: u32,
}

#[derive(Default)]
struct Bots(Vec<(u8, Child)>);

impl Bots {
    fn start(&mut self, port: u16, slot: u8, tail: &[&std::ffi::OsStr]) -> Result<()> {
        let child = Command::new(env::current_exe()?)
            .args(["frontier", "bot", &port.to_string(), &slot.to_string()])
            .args(tail)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        self.0.push((slot, child));
        Ok(())
    }

    fn result(&mut self, slot: u8, log: &Log, ended: bool) -> Result<Value> {
        let i = self
            .0
            .iter()
            .position(|(s, _)| *s == slot)
            .ok_or("Missing guest")?;
        let out = self.0.remove(i).1.wait_with_output()?;
        if !out.status.success() {
            return Err("Expedition guest failed".into());
        }
        let row: Value = serde_json::from_slice(&out.stdout)?;
        if row["slot"] != slot
            || row["trace"] != log.game().trace()
            || row["state"] != log.game().digest()
            || row["tick"] != log.boundary()
            || row["ended"] != ended
            || row["world"] != world(log)?
        {
            return Err("Expedition guest diverged".into());
        }
        Ok(row)
    }
}

impl Drop for Bots {
    fn drop(&mut self) {
        for (_, child) in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Session<'a> {
    hosted: bool,
    port: u16,
    seats: u8,
    output: &'a Path,
}

fn gather(host: &mut Host) -> Result<()> {
    let start = Instant::now();
    if !host.gather(|| start.elapsed() >= LOBBY_BUDGET)? {
        return Err("Not every traveler came".into());
    }
    Ok(())
}

fn summary(costs: &mut [u64], first: u32, elapsed: Duration) -> Value {
    costs.sort_unstable();
    let q = |p: usize| costs[(costs.len() * p).div_ceil(100) - 1];
    json!({"first":first,"ticks":costs.len(),"elapsed_ms":elapsed.as_millis(),
        "p50_ns":q(50),"p95_ns":q(95),"p99_ns":q(99),"max_ns":q(100)})
}

fn close(session: &Session<'_>, host: Host, mut extra: Value) -> Result<(Log, Value)> {
    let (log, traffic) = host.finish()?;
    persist(&session.output.join("save.json"), &log.recording()?)?;
    extra["version"] = json!(1);
    extra["mode"] = json!(if session.hosted {
        "player"
    } else {
        "dedicated"
    });
    extra["seats"] = json!(session.seats);
    extra["stored"] = json!(log.stored());
    extra["run"] = json!(log.game().report());
    extra["traffic"] = json!(traffic);
    extra["build"] = json!({"source":env!("ACTION_SOURCE"),"rustc":env!("ACTION_RUSTC"),
        "target":env!("ACTION_TARGET"),"profile":env!("ACTION_PROFILE")});
    Ok((log, extra))
}

fn publish(session: &Session<'_>, log: &Log, value: Value) -> Result<Value> {
    let report = report(value, log)?;
    write_new(&session.output.join("report.json"), &report)?;
    Ok(report)
}

fn lab(session: Session<'_>, paced: bool, gap: Option<Gap>, log: Log) -> Result<Value> {
    let first = log.boundary();
    let end = log.recording()?.scripted_end()?;
    let mut host = Host::listen(log, session.port, session.seats, session.hosted)?;
    let invited = host.invited();
    if gap.is_some_and(|g| {
        g.slot >= 4
            || invited & (1 << g.slot) == 0
            || g.leave <= first
            || g.back <= g.leave
            || g.back >= end.local().tick
    }) {
        return Err("Use an invited slot and two increasing interior boundaries".into());
    }
    fs::create_dir(session.output)?;
    let left = session.output.join("left.json");
    let port = host.port()?;
    let mut bots = Bots::default();
    for slot in (0..4).filter(|slot| invited & (1 << slot) != 0) {
        match gap.filter(|g| g.slot == slot) {
            None => bots.start(port, slot, &[])?,
            Some(g) => {
                let until = g.leave.to_string();
                let tail = ["--until", &until, "--record"].map(std::ffi::OsStr::new);
                bots.start(port, slot, &[&tail[..], &[left.as_os_str()]].concat())?;
            }
        }
    }
    gather(&mut host)?;
    let mut guests = vec![];
    let mut costs = vec![];
    let start = Instant::now();
    while !host.log().done() {
        let tick = host.log().boundary();
        if let Some(g) = gap {
            if tick == g.leave {
                guests.push(bots.result(g.slot, host.log(), false)?);
            } else if tick == g.back {
                bots.start(port, g.slot, &["--resume".as_ref(), left.as_os_str()])?;
                gather(&mut host)?;
            }
        }
        if paced {
            std::thread::sleep(period(tick - first).saturating_sub(start.elapsed()));
        }
        let now = Instant::now();
        let turn = host
            .turn(None, || false)?
            .ok_or("The expedition stopped early")?;
        costs.push(now.elapsed().as_nanos() as u64);
        let away = gap
            .filter(|g| (g.leave..g.back).contains(&tick))
            .map_or(0, |g| 1 << g.slot);
        if turn.players != ((1 << session.seats) - 1) & !away {
            return Err("Unexpected control handoff".into());
        }
    }
    let mut timing = summary(&mut costs, first, start.elapsed());
    timing["paced"] = json!(paced);
    let (log, mut value) = close(&session, host, json!({"lab":true,"timing":timing}))?;
    for slot in (0..4).filter(|slot| invited & (1 << slot) != 0) {
        guests.push(bots.result(slot, &log, true)?);
    }
    let sum = |key: &str| {
        let counts = guests.iter().filter_map(|g| g["traffic"][key].as_u64());
        json!(counts.sum::<u64>())
    };
    let traffic = &value["traffic"];
    if log.recording()? != end
        || traffic["receipts"] != invited.count_ones()
        || traffic["lost"] != u32::from(gap.is_some())
        || traffic["received"] != sum("sent")
        || traffic["sent"] != sum("received")
    {
        return Err("Expedition replay, receipt or payload mismatch".into());
    }
    value["guests"] = json!(guests);
    publish(&session, &log, value)
}

fn serve(session: Session<'_>, observe: Option<u16>, log: Log) -> Result<Value> {
    let first = log.boundary();
    let mut host = Host::listen(log, session.port, session.seats, session.hosted)?;
    if let Some(port) = observe {
        eprintln!(
            "Observations open on 127.0.0.1:{}",
            host.observe(port, DEFAULT_GRACE)?
        );
    }
    fs::create_dir(session.output)?;
    eprintln!(
        "Expedition open on 127.0.0.1:{} for {} travelers",
        host.port()?,
        session.seats
    );
    gather(&mut host)?;
    let start = Instant::now();
    let mut last = start;
    let mut gaps = vec![];
    host.run(
        None,
        || false,
        || None,
        |_, _| {
            let now = Instant::now();
            gaps.push((now - last).as_nanos() as u64);
            last = now;
            Ok(())
        },
    )?;
    let timing = summary(&mut gaps, first, start.elapsed());
    let (log, value) = close(&session, host, json!({"lab":false,"timing":timing}))?;
    publish(&session, &log, value)
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    match args {
        [op, mode, seats, out, rest @ ..] if op == "lab" => {
            let hosted = match mode.as_str() {
                "player" => true,
                "dedicated" => false,
                _ => return Err("Expected player or dedicated".into()),
            };
            let (paced, rest) = if rest.first().is_some_and(|s| s == "--paced") {
                (true, &rest[1..])
            } else {
                (false, rest)
            };
            let (gap, rest) = match rest {
                [k, i, a, b, rest @ ..] if k == "--gap" => (
                    Some(Gap {
                        slot: i.parse()?,
                        leave: a.parse()?,
                        back: b.parse()?,
                    }),
                    rest,
                ),
                _ => (None, rest),
            };
            let session = Session {
                hosted,
                port: 0,
                seats: seats.parse()?,
                output: Path::new(out),
            };
            lab(session, paced, gap, store::host(rest)?)
        }
        [op, port, seats, out, rest @ ..] if op == "serve" => {
            let (observe, rest) = match rest {
                [key, address, tail @ ..] if key == "--observe" => (Some(address.parse()?), tail),
                _ => (None, rest),
            };
            let session = Session {
                hosted: false,
                port: port.parse()?,
                seats: seats.parse()?,
                output: Path::new(out),
            };
            serve(session, observe, store::host(rest)?)
        }
        [op, ..] if op == "serve" => {
            Err("Expected frontier serve PORT SEATS NEW_DIR [--observe PORT] [SOURCE]".into())
        }
        [op, port, slot, rest @ ..] if op == "bot" => bot(port.parse()?, slot.parse()?, rest),
        [op, rest @ ..] if op == "regions" => regions::run(rest),
        _ => store::run(args),
    }
}
