//! Headless multiplayer expeditions and independent worker processes.
#[path = "frontier/regions.rs"]
mod regions;
#[path = "frontier/store.rs"]
mod store;
use super::{
    Command, File, Guests, Instant, Path, Read, Result, Session, Stdio, Value, env, fs, json,
    period, thread, write_new,
};
use taktvale_action::{
    frontier::{
        MAX_BYTES, Mission, SAMPLE,
        crew::{Guest, Host, Log, Recording},
        world::MAX_WORLD_SAVE,
    },
    party::LOBBY_BUDGET,
};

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
    Ok(match log.world() {
        Some(placed) => placed.save()?.summary(),
        None => Value::Null,
    })
}

fn report(mut value: Value, log: &Log) -> Result<Value> {
    if log.world().is_some() {
        value["world"] = world(log)?;
    }
    Ok(value)
}

fn source(args: &[String]) -> Result<Log> {
    match args {
        [] => Ok(Log::new(Mission::read(SAMPLE.as_bytes())?)?),
        [flag, path] if flag == "--mission" => Ok(Log::new(Mission::read(&read(
            Path::new(path),
            MAX_BYTES,
        )?)?)?),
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
    let log = source(rest)?;
    if output.is_some_and(Path::exists)
        || limit.is_some_and(|t| t <= log.boundary() || t >= log.game().mission().ticks)
    {
        return Err("Expected a new output and an interior stop".into());
    }
    let mut client = Guest::connect(log, port, slot)?;
    if limit.is_some_and(|t| t <= client.log().boundary()) {
        return Err("Stop already passed".into());
    }
    while !client.log().done() && Some(client.log().boundary()) != limit {
        client.advance(None)?;
    }
    let captured = client.log().recording()?;
    let save = captured.local();
    let result = json!({"slot":slot,"binding":client.binding(),"tick":save.tick,"trace":save.trace,
        "state":save.state,"traffic":client.traffic(),"finished":client.log().done()});
    let result = report(result, client.log())?;
    drop(client);
    if let Some(path) = output {
        persist(path, &captured)?;
    }
    Ok(result)
}

#[derive(Clone, Copy)]
struct Gap {
    slot: u8,
    leave: u32,
    back: u32,
}
impl Guests {
    fn expedition(
        &mut self,
        host: &Host,
        slot: u8,
        source: &Path,
        stop: Option<(u32, &Path)>,
    ) -> Result<()> {
        let mut command = Command::new(env::current_exe()?);
        command
            .args(["frontier", "bot"])
            .arg(host.port()?.to_string())
            .arg(slot.to_string());
        if let Some((at, path)) = stop {
            command
                .arg("--until")
                .arg(at.to_string())
                .arg("--record")
                .arg(path);
        }
        let child = command
            .arg("--resume")
            .arg(source)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        self.0.push((slot, child));
        Ok(())
    }
    fn result(&mut self, slot: u8, log: &Log) -> Result<Value> {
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
            || row["finished"] != log.done()
            || row["world"] != world(log)?
            || row["traffic"]["receipts"] != u32::from(log.done())
        {
            return Err("Expedition guest diverged".into());
        }
        Ok(row)
    }
}

fn serve(session: Session<'_>, gap: Option<Gap>, log: Log, observe: Option<u16>) -> Result<Value> {
    let Session {
        hosted,
        lab,
        port,
        seats,
        output,
        paced,
    } = session;
    let stored = log.stored();
    let mut host = Host::bind(log, port, seats, hosted)?;
    if let Some(port) = observe {
        eprintln!(
            "Observations open on 127.0.0.1:{}",
            host.enable_observations(port, taktvale_action::replication::DEFAULT_GRACE)?
        );
    }
    let start_record = host.log().recording()?;
    let initial = start_record.local();
    if gap.is_some_and(|g| {
        g.slot >= 4
            || host.invited() & (1 << g.slot) == 0
            || g.leave <= initial.tick
            || g.back <= g.leave
            || g.back >= initial.mission.ticks
    }) {
        return Err("Use an invited slot and two increasing interior boundaries".into());
    }
    // Reject unreachable test boundaries before launching any guest.
    let offline = if lab {
        let end = start_record.scripted_end()?;
        if gap.is_some_and(|g| g.back >= end.local().tick) {
            return Err("Rejoin must precede completion".into());
        }
        Some(end)
    } else {
        None
    };
    fs::create_dir(output)?;
    let seed = output.join("start.json");
    let prefix = output.join("left.json");
    persist(&seed, &start_record)?;
    let mut children = Guests::default();
    if lab {
        for i in 0..seats {
            if host.invited() & (1 << i) != 0 {
                children.expedition(
                    &host,
                    i,
                    &seed,
                    gap.filter(|g| g.slot == i)
                        .map(|g| (g.leave, prefix.as_path())),
                )?;
            }
        }
    } else {
        eprintln!(
            "Expedition open on 127.0.0.1:{} for {seats} travelers",
            host.port()?
        );
    }
    host.wait(LOBBY_BUDGET)?;
    let mut guests = vec![];
    let start = Instant::now();
    let mut costs = vec![];
    let mut late = 0;
    let mut late_start = 0;
    let mut slow_turns = 0;
    let mut worst = vec![];
    while !host.log().done() {
        let tick = host.log().boundary();
        if paced {
            thread::sleep(period(tick - initial.tick).saturating_sub(start.elapsed()));
        }
        let now = Instant::now();
        let due = period(tick - initial.tick);
        if let Some(g) = gap {
            if tick == g.leave {
                guests.push(children.result(g.slot, host.log())?);
            } else if tick == g.back {
                children.expedition(&host, g.slot, &prefix, None)?;
                host.wait(LOBBY_BUDGET)?;
            }
        }
        let row = host.advance(None)?;
        if lab {
            let vacant = gap
                .filter(|g| (g.leave..g.back).contains(&tick))
                .map_or(0, |g| 1 << g.slot);
            if row.players != ((1 << seats) - 1) & !vacant {
                return Err("Unexpected control handoff".into());
            }
        }
        let ended = Instant::now();
        let cost = ended.duration_since(now);
        let ns = cost.as_nanos() as u64;
        costs.push(ns);
        if cost > period(1) {
            slow_turns += 1;
        }
        if paced {
            let deadline = period(tick + 1 - initial.tick);
            let began = now.duration_since(start);
            let took = ended.duration_since(start);
            if began >= deadline {
                late_start += 1;
            }
            if took > deadline {
                late += 1;
                worst.push((
                    took - deadline,
                    json!({"tick":tick,"start_lag_ns":began.saturating_sub(due).as_nanos(),
                    "cost_ns":ns,"late_ns":(took-deadline).as_nanos()}),
                ));
                worst.sort_by_key(|s| std::cmp::Reverse(s.0));
                worst.truncate(8);
            }
        }
    }
    let elapsed = start.elapsed();
    let end = host.log().recording()?;
    let network = host.traffic();
    persist(&output.join("save.json"), &end)?;
    if let Some(reference) = offline {
        for i in 0..seats {
            if host.invited() & (1 << i) != 0 {
                guests.push(children.result(i, host.log())?);
            }
        }
        let sum = |key: &str| {
            guests
                .iter()
                .map(|g| g["traffic"][key].as_u64().unwrap())
                .sum::<u64>()
        };
        if end != reference
            || network.receipts != host.invited().count_ones()
            || network.lost != u32::from(gap.is_some())
            || network.catchup != gap.map_or(0, |g| u64::from(g.back - g.leave))
            || sum("sent") != network.received
            || sum("received") != network.sent
        {
            return Err("Expedition replay, receipt or payload mismatch".into());
        }
    }
    costs.sort_unstable();
    let q = |p: usize| costs[(costs.len() * p).div_ceil(100) - 1];
    let timing = json!({"ticks":costs.len(),"paced":paced,"elapsed_ms":elapsed.as_millis(),
        "p50_ns":q(50),"p95_ns":q(95),"p99_ns":q(99),"max_ns":q(100),"late":paced.then_some(late),"started_after_deadline":paced.then_some(late_start),
        "over_60hz":slow_turns,"worst_late":worst.into_iter().map(|s|s.1).collect::<Vec<_>>()});
    let report = report(
        json!({"version":1,"mode":if hosted{"player"}else{"dedicated"},"lab":lab,"seats":seats,
        "stored":stored,"start":initial.tick,"run":host.log().game().report(),"timing":timing,
        "traffic":network,"guests":guests,"replayed":true,"offline_match":lab.then_some(true),
        "build":{"source":env!("ACTION_SOURCE"),"rustc":env!("ACTION_RUSTC"),"target":env!("ACTION_TARGET"),"profile":env!("ACTION_PROFILE")}}),
        host.log(),
    )?;
    write_new(&output.join("report.json"), &report)?;
    Ok(report)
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
            serve(
                Session {
                    hosted,
                    lab: true,
                    port: 0,
                    seats: seats.parse()?,
                    output: Path::new(out),
                    paced,
                },
                gap,
                store::host(rest)?,
                None,
            )
        }
        [op, port, seats, out, rest @ ..] if op == "serve" => {
            let (observe, rest) = match rest {
                [key, address, tail @ ..] if key == "--observe" => (Some(address.parse()?), tail),
                _ => (None, rest),
            };
            serve(
                Session {
                    hosted: false,
                    lab: false,
                    port: port.parse()?,
                    seats: seats.parse()?,
                    output: Path::new(out),
                    paced: true,
                },
                None,
                store::host(rest)?,
                observe,
            )
        }
        [op, ..] if op == "serve" => {
            Err("Expected frontier serve PORT SEATS NEW_DIR [--observe PORT] [SOURCE]".into())
        }
        [op, port, slot, rest @ ..] if op == "bot" => bot(port.parse()?, slot.parse()?, rest),
        [op, rest @ ..] if op == "regions" => regions::run(rest),
        _ => store::run(args),
    }
}
