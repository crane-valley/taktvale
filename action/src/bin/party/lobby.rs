//! Local headless host and one-seat guest for Timber Crossing.
use super::{Result, Value, load};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::Path,
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};
use taktvale_action::crossing::{
    Action, CrossingView, Host, Live, MAX_BYTES, MAX_TAKE_BYTES, MAX_TICKS, Mission, Take,
    lobby::{Lobby, Party},
};

const WAIT: Duration = Duration::from_secs(30);
const USAGE: &str = "Expected crossing PLAN serve player|dedicated PORT SEATS [--start TICK | --resume] [--stop TICK] [--orders PATH] [--save NEW.json] [--rate 1..30], or crossing PLAN join PORT SEAT [--start TICK | --resume] [--orders PATH] [--save NEW.json]";

enum Role {
    Serve {
        host: Host,
        port: u16,
        guests: Vec<u8>,
    },
    Join {
        port: u16,
        seat: u8,
    },
}

fn seat(text: &str) -> Result<u8> {
    let seat = text.parse()?;
    if !(1..=4).contains(&seat) {
        return Err("Choose a seat from 1 through 4".into());
    }
    Ok(seat)
}

fn guest_seats(text: &str, host: Host) -> Result<Vec<u8>> {
    let mut seats = BTreeSet::new();
    for s in text.split(',') {
        let guest = seat(s)?;
        if host == Host::Player && guest == 1 {
            return Err("A player host owns seat 1".into());
        }
        if !seats.insert(guest) {
            return Err("Duplicate crossing guest seat".into());
        }
    }
    Ok(seats.into_iter().collect())
}

impl Role {
    fn parse<'a>(op: &str, args: &'a [String]) -> Result<(Self, &'a [String])> {
        match (op, args) {
            ("serve", [role, port, seats, rest @ ..]) => {
                let host = match role.as_str() {
                    "player" => Host::Player,
                    "dedicated" => Host::Dedicated,
                    _ => return Err("Choose player or dedicated".into()),
                };
                Ok((
                    Self::Serve {
                        host,
                        port: port.parse()?,
                        guests: guest_seats(seats, host)?,
                    },
                    rest,
                ))
            }
            ("join", [port, slot, rest @ ..]) => {
                let port = port.parse()?;
                if port == 0 {
                    return Err("Join requires a nonzero port".into());
                }
                Ok((
                    Self::Join {
                        port,
                        seat: seat(slot)?,
                    },
                    rest,
                ))
            }
            _ => Err(USAGE.into()),
        }
    }
}

#[derive(Default)]
struct Options<'a> {
    resume: bool,
    start: Option<u32>,
    stop: Option<u32>,
    orders: Option<&'a Path>,
    save: Option<&'a Path>,
    rate: Option<u32>,
}

impl<'a> Options<'a> {
    fn parse(role: &Role, args: &'a [String]) -> Result<Self> {
        let mut parsed = Self::default();
        let mut seen = BTreeSet::new();
        let mut args = args.iter().map(String::as_str);
        let host = matches!(role, Role::Serve { .. });
        while let Some(flag) = args.next() {
            if !seen.insert(flag) {
                return Err(format!("Duplicate crossing option {flag}").into());
            }
            let mut value = || -> Result<&'a str> {
                args.next()
                    .filter(|arg| !arg.is_empty() && !arg.starts_with("--"))
                    .ok_or_else(|| format!("Missing value for {flag}").into())
            };
            match flag {
                "--resume" => parsed.resume = true,
                "--start" => parsed.start = Some(value()?.parse()?),
                "--stop" if host => parsed.stop = Some(value()?.parse()?),
                "--rate" if host => {
                    let rate = value()?.parse()?;
                    if !(1..=30).contains(&rate) {
                        return Err(
                            "Crossing rate must be from 1 through 30 turns per second".into()
                        );
                    }
                    parsed.rate = Some(rate);
                }
                "--orders"
                    if !matches!(
                        role,
                        Role::Serve {
                            host: Host::Dedicated,
                            ..
                        }
                    ) =>
                {
                    parsed.orders = Some(Path::new(value()?));
                }
                "--save" => parsed.save = Some(Path::new(value()?)),
                _ => {
                    return Err(
                        format!("Crossing option {flag} is unavailable for this role").into(),
                    );
                }
            }
        }
        if parsed.resume && parsed.start.is_some() {
            return Err("Choose --resume or --start, not both".into());
        }
        Ok(parsed)
    }
}

enum Source {
    Plan(Box<Mission>),
    Resume(Box<Take>),
}

impl Source {
    fn load(path: &str, resume: bool) -> Result<Self> {
        if resume {
            Ok(Self::Resume(Box::new(Take::read(&read(
                Path::new(path),
                MAX_TAKE_BYTES,
            )?)?)))
        } else {
            Ok(Self::Plan(Box::new(load(path)?)))
        }
    }

    fn live(&self, start: Option<u32>) -> Result<Live<'_>> {
        match self {
            Self::Plan(mission) => {
                let mut live = Live::new(mission)?;
                live.guide_to(start.unwrap_or(0))?;
                Ok(live)
            }
            Self::Resume(take) => Ok(take.resume()?),
        }
    }
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("Crossing input file exceeds its size limit".into());
    }
    Ok(bytes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Order {
    tick: u32,
    action: Action,
}

fn orders(
    path: Option<&Path>,
    view: &CrossingView,
    start: u32,
    end: u32,
) -> Result<BTreeMap<u32, Action>> {
    let mut result = BTreeMap::new();
    let Some(path) = path else {
        return Ok(result);
    };
    let bytes = read(path, MAX_BYTES)?;
    let shape: Value = serde_json::from_slice(&bytes)?;
    if !shape.as_array().is_some_and(|rows| {
        (1..=MAX_TICKS as usize).contains(&rows.len()) && rows.iter().all(Value::is_object)
    }) {
        return Err("Crossing orders must be a nonempty bounded array of named objects".into());
    }
    // The typed pass also rejects duplicate fields that the shape pass collapses.
    for order in serde_json::from_slice::<Vec<Order>>(&bytes)? {
        if !(start..end).contains(&order.tick) {
            return Err(
                format!("Crossing order tick {} is outside the session", order.tick).into(),
            );
        }
        if order.action == Action::Tend && view.survival.is_none() {
            return Err("Tend requires crossing survival rules".into());
        }
        if order.action == Action::Haul && view.hauling.is_none() {
            return Err("Haul requires a crossing depot".into());
        }
        if result.insert(order.tick, order.action).is_some() {
            return Err(format!("Duplicate crossing order at tick {}", order.tick).into());
        }
    }
    Ok(result)
}

fn check_save(path: &Path) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        return Err("Expected a new .json take".into());
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if !fs::metadata(parent)?.is_dir() {
        return Err("Crossing save parent must be a directory".into());
    }
    match fs::symlink_metadata(path) {
        Ok(_) => Err("Crossing save destination already exists".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

fn listening(port: u16) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "{}",
        json!({"version":1,"event":"listening","port":port})
    )?;
    out.flush()
}

fn play(
    party: &mut Party<'_>,
    commands: &BTreeMap<u32, Action>,
    rate: Option<u32>,
) -> Result<Value> {
    let interval = rate.map(|rate| Duration::from_nanos(1_000_000_000 / u64::from(rate)));
    let mut due = Instant::now();
    while party.tick() < party.end() {
        if let Some(interval) = interval {
            thread::sleep(due.saturating_duration_since(Instant::now()));
            due = Instant::now() + interval;
        }
        let tick = party.tick();
        party.step(commands.get(&tick).copied())?;
        if party.tick() != tick + 1 {
            return Err("Crossing party did not advance one turn".into());
        }
    }
    Ok(party.report()?)
}

pub(super) fn run(path: &str, op: &str, args: &[String]) -> Result<Value> {
    let (role, args) = Role::parse(op, args)?;
    let options = Options::parse(&role, args)?;
    if let Some(save) = options.save {
        check_save(save)?;
    }
    let source = Source::load(path, options.resume)?;
    let live = source.live(options.start)?;
    let end = options.stop.unwrap_or_else(|| live.end());
    if !(live.tick()..=live.end()).contains(&end) || end == live.tick() {
        return Err(
            "Crossing stop must be after the starting boundary and within the mission".into(),
        );
    }
    let commands = orders(options.orders, &live.view()?, live.tick(), end)?;
    let cancel = AtomicBool::new(false);
    let mut party = match role {
        Role::Serve { host, port, guests } => {
            let lobby = Lobby::bind(port, host, &guests, live, end)?;
            listening(lobby.port())?;
            lobby.accept(WAIT, &cancel)?
        }
        Role::Join { port, seat } => Party::join(port, seat, live, WAIT, &cancel)?,
    };
    if commands
        .keys()
        .any(|t| !(party.tick()..party.end()).contains(t))
    {
        return Err("Crossing orders are outside the joined session".into());
    }

    let played = play(&mut party, &commands, options.rate);
    let saved = options.save.map_or(Ok(()), |path| {
        // Match the player's raw take bytes, without the CLI line terminator.
        let take = serde_json::to_vec(&party.capture()?)?;
        let mut file = File::create_new(path)?;
        file.write_all(&take)?;
        file.sync_all()
    });
    match (played, saved) {
        (Ok(report), Ok(())) => Ok(report),
        (Err(e), Ok(())) => Err(e),
        (Ok(_), Err(e)) => Err(e.into()),
        (Err(e), Err(save)) => {
            Err(format!("{e}. Could not save the accepted crossing take: {save}").into())
        }
    }
}
