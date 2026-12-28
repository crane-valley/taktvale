//! Private play rooms. The command owns its workers for the lifetime of one
//! process. Keep the game listeners private even when the relay is public.
mod identity;
mod link;
mod observe;
mod transport;

pub use observe::{Observer, TransportBytes};

use crate::{
    camp::{
        self, Plan,
        store::{
            Store,
            session::{Clock, Server},
        },
    },
    frontier::{
        self, Mission,
        crew::{Host, Log},
    },
};
use identity::{HOST, Identity, RELAY};
use link::Entrance;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    ffi::OsStr,
    io::{self, BufRead, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize, Clone, Copy, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Game {
    Emberford,
    Alder,
    Race,
}

impl Game {
    fn validate(self, seats: u8) -> io::Result<()> {
        if !(2..=4).contains(&seats) || self == Self::Race && seats != 2 {
            return Err(invalid(
                "Invite two to four players, exactly two for a race",
            ));
        }
        Ok(())
    }
    fn folder(self) -> &'static str {
        match self {
            Self::Emberford => "emberford",
            Self::Alder => "alder",
            Self::Race => "race",
        }
    }
}
fn invalid(msg: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

fn report(value: Value) -> io::Result<()> {
    let mut output = io::stdout().lock();
    writeln!(output, "{value}")?;
    output.flush()
}
fn addresses(endpoint: &str) -> io::Result<Vec<SocketAddr>> {
    let mut usable = Vec::new();
    for addr in endpoint.to_socket_addrs()? {
        let ip = addr.ip().to_canonical();
        if addr.port() != 0 && !ip.is_unspecified() && !ip.is_multicast() && !usable.contains(&addr)
        {
            usable.push(addr);
        }
    }
    if usable.is_empty() {
        return Err(invalid("Use a reachable host and a nonzero port"));
    }
    Ok(usable)
}
fn listener(addr: &str) -> io::Result<TcpListener> {
    TcpListener::bind(
        addr.parse::<SocketAddr>()
            .map_err(|_| invalid("Specify the listening IP and port"))?,
    )
}
fn stop_signal() -> io::Result<Arc<AtomicBool>> {
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    thread::Builder::new()
        .name("play-console".into())
        .spawn(move || {
            for line in io::stdin().lock().lines().map_while(Result::ok) {
                if line.trim() == "stop" {
                    signal.store(true, Ordering::Release);
                    break;
                }
            }
        })?;
    Ok(stop)
}
fn start(game: Game, seats: u8, dir: &Path, observers: bool) -> io::Result<()> {
    identity::provision(game, seats, dir, observers)?;
    if game == Game::Emberford {
        let bytes = serde_json::to_vec(&expedition()?.recording()?)?;
        for n in 1..=seats {
            let path = dir.join(format!("player-{n}")).join("departure.json");
            let mut file = std::fs::File::create_new(path)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
        }
    }
    report(
        json!({"event":"issued","game":game,"seats":seats,"observers":observers,"source":env!("ACTION_SOURCE")}),
    )
}
fn expedition() -> io::Result<Log> {
    Log::new(Mission::read(frontier::SAMPLE.as_bytes()).map_err(invalid)?)
}

fn host(
    id: Arc<Identity>,
    root: &Path,
    resume: bool,
    method: &str,
    addr: &str,
    options: &[String],
) -> io::Result<()> {
    id.require(HOST)?;
    let game = id.game();
    let seats = id.seats();
    let until = match options {
        [] => None,
        [flag, n] if flag == "--until" && game == Game::Emberford => {
            Some(n.parse::<u32>().map_err(invalid)?)
        }
        _ => return Err(invalid("Only Emberford supports --until BOUNDARY")),
    };
    let entrance = match method {
        "--listen" => Entrance::Listen(listener(addr)?),
        "--relay" => Entrance::Relay(addresses(addr)?),
        _ => return Err(invalid("Use --listen or --relay")),
    };
    if let Some(boundary) = until
        && (boundary == 0 || boundary > expedition()?.game().mission().ticks)
    {
        return Err(invalid("Select a boundary within this expedition"));
    }
    let observers = id.routes() > seats;
    let link::Opened {
        admission,
        observations,
        active,
        endpoint,
    } = entrance.open(id)?;
    let stop = stop_signal()?;
    let stopped = || stop.load(Ordering::Acquire) || active.interrupted();
    let ready = |cursor: u64| {
        report(
            json!({"event":"hosting","game":game,"seats":seats,"endpoint":endpoint,
        "relayed":method=="--relay","observers":observers,"cursor":cursor,"source":env!("ACTION_SOURCE")}),
        )
    };
    if !resume {
        std::fs::create_dir(root)?;
    }
    let path = crate::publication::directory(root)?.join(game.folder());
    if game == Game::Emberford {
        let log = if resume {
            Log::open(&path)?
        } else {
            expedition()?.persist(&path)?
        };
        if log.game().mission() != expedition()?.game().mission()
            || log.placement().is_some()
            || until.is_some_and(|n| n <= log.boundary() || n > log.game().mission().ticks)
        {
            return Err(invalid(
                "Expected an unfinished Emberford departure and a later boundary",
            ));
        }
        let mut server = Host::serve(log, seats, false, admission, observations)?;
        ready(u64::from(server.log().boundary()))?;
        let mut launched = false;
        while !stopped() && !server.log().done() && until != Some(server.log().boundary()) {
            if !launched || server.connected() == 0 {
                server.poll()?;
                if !server.ready() {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                }
                launched = true;
            }
            let next = Instant::now() + Duration::from_secs_f64(1. / 60.);
            server.advance_until(None, until)?;
            if let Some(left) = next.checked_duration_since(Instant::now()) {
                thread::sleep(left);
            }
        }
        if !server.log().done() && until != Some(server.log().boundary()) {
            server.pause()?;
        }
        let end = json!({"event":"stopped","game":game,"cursor":server.log().boundary(),
            "state":server.log().game().digest(),"traffic":server.traffic()});
        drop(server);
        stopped_report(end, active)
    } else {
        let sample = Plan::read(camp::SAMPLE.as_bytes()).map_err(invalid)?;
        let store = if resume {
            Store::open(&path)?
        } else {
            Store::create(&path, sample.map)?
        };
        let clock = if game == Game::Race {
            Clock::Race
        } else {
            Clock::Live
        };
        let mut server = Server::serve(store, clock, admission, observations)?;
        server.prepare()?;
        ready(server.store().cursor())?;
        server.run(stopped)?;
        let store = server.store();
        let end = json!({"event":"stopped","game":game,"cursor":store.cursor(),"tip":store.tip(),
            "state":store.camp().digest()});
        drop(server);
        stopped_report(end, active)
    }
}

fn stopped_report(mut end: Value, active: link::Active) -> io::Result<()> {
    if active.interrupted() {
        end["relay_lost"] = json!(true);
    }
    let (players, readers) = active.drain();
    end["transport_errors"] = json!(players.transport_errors);
    if let Some(readers) = readers {
        end["observation_delivery"] = json!(readers);
    }
    if !players.drained {
        eprintln!(
            "The world is saved. Some players may need to reconnect to retrieve the last state."
        );
    }
    end["drained"] = json!(players.drained);
    report(end)
}

fn player(
    id: &Identity,
    dir: &Path,
    port: u16,
    options: &[String],
    buffered: bool,
) -> io::Result<Child> {
    let seat = id.seat()?;
    let exe = std::env::current_exe()?;
    let mut cmd = if id.game() == Game::Emberford {
        let Some((path, flags)) = options.split_first() else {
            return Err(invalid("Give the expedition a new recording path"));
        };
        match flags {
            [] => {}
            [mode] | [mode, _, _] if mode == "--guide" || mode == "--smoke" => {
                if flags.len() == 3 && (flags[1] != "--until" || flags[2].parse::<u32>().is_err()) {
                    return Err(invalid("Expected --until BOUNDARY"));
                }
            }
            _ => {
                return Err(invalid(
                    "Expected a new recording and optional --guide or --smoke",
                ));
            }
        }
        if Path::new(path).try_exists()? {
            return Err(invalid("Choose a new recording file"));
        }
        let mut app = Command::new(sibling(&exe, "taktvale-bellback"));
        app.arg("--save")
            .arg(dir.join("departure.json"))
            .arg("--scene")
            .arg(exe.with_file_name("trail.json"))
            .arg("join")
            .arg(port.to_string())
            .arg((seat - 1).to_string())
            .arg(path);
        if buffered {
            app.arg("--buffered");
        }
        app.args(flags);
        app
    } else {
        let op = match options {
            [] => "join",
            [mode] if mode == "--smoke" => "join-smoke",
            _ => return Err(invalid("Alder Reach saves on the host")),
        };
        let mut app = Command::new(sibling(&exe, "taktvale-alder"));
        app.arg(op)
            .arg(format!("127.0.0.1:{port}"))
            .arg(seat.to_string());
        app
    };
    cmd.stdin(Stdio::null()).spawn()
}
fn sibling(exe: &Path, name: &str) -> PathBuf {
    exe.with_file_name(name)
        .with_extension(OsStr::new(std::env::consts::EXE_EXTENSION))
}
struct Starting(Option<Child>);

impl Drop for Starting {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn relayed(method: &str) -> io::Result<bool> {
    match method {
        "--relay" => Ok(true),
        "--direct" => Ok(false),
        _ => Err(invalid("Use --direct or --relay")),
    }
}

fn join(dir: &Path, method: &str, addr: &str, launch: bool, options: &[String]) -> io::Result<()> {
    let id = Identity::read(dir)?;
    let seat = id.seat()?;
    let endpoint = addresses(addr)?;
    let relayed = relayed(method)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    report(json!({"event":"waiting","game":id.game(),"seat":seat,"port":port}))?;
    let prepared = launch
        .then(|| transport::prepare(&id, &endpoint, relayed))
        .transpose()?;
    // With play the host already holds this slot. Reserve a round trip for
    // the start byte. Bare join has no reservation until the client arrives.
    let deadline = Instant::now()
        + if launch {
            transport::LAUNCH
        } else {
            Duration::from_secs(120)
        };
    let mut app = Starting(if launch {
        Some(player(&id, dir, port, options, relayed)?)
    } else {
        None
    });
    let stream = loop {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Local player did not start in time",
            ));
        }
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if let Some(child) = app.0.as_mut()
            && child.try_wait()?.is_some()
        {
            return Err(invalid("Player stopped before joining"));
        }
        thread::sleep(Duration::from_millis(5));
    };
    drop(listener);
    let remote = match prepared {
        Some(remote) => remote,
        None => transport::prepare(&id, &endpoint, relayed)?,
    };
    let connection = transport::join(remote, stream);
    if let Some(mut child) = app.0.take() {
        let status = child.wait()?;
        connection?;
        if !status.success() {
            return Err(invalid("Player failed"));
        }
    } else {
        connection?
    }
    report(json!({"event":"closed","game":id.game(),"seat":seat}))
}

const USAGE: &str = "Use lobby, info, provision emberford|alder|race SEATS NEW_DIR [--observers], observe OBSERVER_ID --direct HOST:PORT|--relay HOST:PORT BUDGET SAMPLES [--full], relay ID --listen IP:PORT, host|resume ID WORLD --listen IP:PORT|--relay HOST:PORT [--until TICK], join|play ID --direct HOST:PORT|--relay HOST:PORT [NEW_SAVE for Emberford play] [--smoke or --guide [--until TICK]]";

/// Process entry point. A dedicated host or relay owns one room.
pub fn run(args: &[String]) -> io::Result<()> {
    match args {
        [op] if op == "info" => report(json!({"event":"capabilities",
            "source":env!("ACTION_SOURCE"),"games":["emberford","alder","race"],
            "routes":["direct","relay"],"wire":1,"room_versions":[1,2],"observations":"TVR1"})),
        [op] if op == "--help" || op == "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        [op, game, seats, dir, options @ ..] if op == "provision" => {
            let observers = match options {
                [] => false,
                [flag] if flag == "--observers" => true,
                _ => return Err(invalid(USAGE)),
            };
            let game = match game.as_str() {
                "emberford" => Game::Emberford,
                "alder" => Game::Alder,
                "race" => Game::Race,
                _ => return Err(invalid(USAGE)),
            };
            start(
                game,
                seats.parse().map_err(invalid)?,
                Path::new(dir),
                observers,
            )
        }
        [op, dir, method, addr, budget, samples, options @ ..] if op == "observe" => {
            let full = match options {
                [] => false,
                [flag] if flag == "--full" => true,
                _ => return Err(invalid(USAGE)),
            };
            observe::run(
                Path::new(dir),
                addr,
                relayed(method)?,
                budget.parse().map_err(invalid)?,
                samples.parse().map_err(invalid)?,
                full,
            )
        }
        [op, dir, listen, addr] if op == "relay" && listen == "--listen" => {
            let id = Identity::read(Path::new(dir))?;
            id.require(RELAY)?;
            let socket = listener(addr)?;
            report(
                json!({"event":"relaying","endpoint":socket.local_addr()?,"game":id.game(),"seats":id.seats()}),
            )?;
            let stop = stop_signal()?;
            link::relay(id, socket, || stop.load(Ordering::Acquire))?;
            report(json!({"event":"stopped","role":"relay"}))
        }
        [op, dir, path, method, addr, options @ ..] if op == "host" || op == "resume" => host(
            Identity::read(Path::new(dir))?,
            Path::new(path),
            op == "resume",
            method,
            addr,
            options,
        ),
        [op, dir, method, addr, more @ ..] if op == "join" && more.is_empty() || op == "play" => {
            join(Path::new(dir), method, addr, op == "play", more)
        }
        _ => Err(invalid(USAGE)),
    }
}
