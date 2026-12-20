//! Two to four controlled loopback clients and one recoverable action host.
use serde_json::json;
use std::{
    env,
    io::{self, Read},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    time::Duration,
};
use taktvale_action::{
    Action, Arena, Command, Id, Side,
    session::{Decision, Receipt},
    wire::{Binding, Request, Response, Version},
    world::World,
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    tick: u32,
    slot: u8,
    action: Action,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    version: u8,
    overrides: Vec<Edit>,
}

#[derive(Default)]
struct Trial {
    edits: std::collections::BTreeMap<(u32, u8), Action>,
    frames: Vec<serde_json::Value>,
}

impl Trial {
    fn read(input: impl Read, players: u8) -> io::Result<Self> {
        let mut buffer = Vec::new();
        input.take(16385).read_to_end(&mut buffer)?;
        require(buffer.len() <= 16384, "Script exceeds 16 KiB")?;
        let script: Script = serde_json::from_slice(&buffer)?;
        require(script.version == 1, "Unsupported script version")?;
        let mut trial = Self::default();
        for edit in script.overrides {
            require(edit.tick < END && edit.slot < players, "Edit outside trial")?;
            require(
                trial
                    .edits
                    .insert((edit.tick, edit.slot), edit.action)
                    .is_none(),
                "Repeated edit",
            )?;
        }
        Ok(trial)
    }
}

const WAIT: Duration = Duration::from_secs(5);
const CUT: u32 = 17;
const END: u32 = 64;

fn require(test: bool, why: &'static str) -> io::Result<()> {
    if !test {
        return Err(io::Error::other(why));
    }
    Ok(())
}

// Both endpoints belong to this process. Never take a remote address or a
// client-supplied seat. Drop the ephemeral listener before parsing messages.
fn pair() -> io::Result<(TcpStream, TcpStream)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let client = TcpStream::connect_timeout(&listener.local_addr()?, WAIT)?;
    listener.set_nonblocking(true)?;
    let began = std::time::Instant::now();
    let (host, peer) = loop {
        match listener.accept() {
            Ok(connection) => break connection,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && began.elapsed() < WAIT => {
                std::thread::sleep(Duration::from_millis(1))
            }
            Err(e) => return Err(e),
        }
    };
    require(peer == client.local_addr()?, "Unexpected loopback peer")?;
    for socket in [&host, &client] {
        // An accepted socket can inherit the listener's nonblocking mode.
        socket.set_nonblocking(false)?;
        socket.set_nodelay(true)?;
        socket.set_read_timeout(Some(WAIT))?;
        socket.set_write_timeout(Some(WAIT))?;
    }
    Ok((host, client))
}

fn handshake(stream: &mut TcpStream, seat: &mut Binding, version: Version) -> io::Result<bool> {
    Ok(seat.join(version, Request::receive(stream)?))
}

fn join(
    stream: &mut TcpStream,
    seat: &mut Binding,
    version: Version,
    world: &World,
) -> io::Result<bool> {
    if !handshake(stream, seat, version)? {
        Response::Refused.send(stream)?;
        return Ok(false);
    }
    let state = world.snapshot()?;
    let arena = Arena::load(&state).map_err(|_| io::Error::other("Invalid host snapshot"))?;
    Response::Joined {
        session: world.generation(),
        actor: seat.actor(),
        boundary: arena.tick(),
        state: state.to_vec(),
    }
    .send(stream)?;
    Ok(true)
}

fn host(
    mut world: World,
    version: Version,
    streams: Vec<TcpStream>,
    start: u32,
    end: u32,
) -> io::Result<()> {
    let mut clients = Vec::new();
    for (slot, mut stream) in streams.into_iter().enumerate() {
        let mut seat = Binding::new(Id(slot as u8, 1), 1);
        require(
            join(&mut stream, &mut seat, version, &world)?,
            "Join refused",
        )?;
        clients.push((stream, seat, 0));
    }
    if start != 0 {
        for (stream, seat, _) in &mut clients {
            let (sequence, old) = seat.input(Request::receive(stream)?)?;
            require(
                world.deliver(old)? == Receipt::StaleSession,
                "Stale input accepted",
            )?;
            Response::Stale { sequence }.send(stream)?;
        }
    }
    for _ in start..end {
        for (stream, seat, seq) in &mut clients {
            let (sequence, input) = seat.input(Request::receive(stream)?)?;
            require(
                world.deliver(input)? == Receipt::Queued,
                "Expected queued input",
            )?;
            *seq = sequence;
        }
        let (frame, records) = world.advance()?;
        let accepted: Vec<_> = records
            .into_iter()
            .filter_map(|r| match r.decision {
                Decision::Accepted(action) => Some(Command {
                    actor: r.actor,
                    action,
                }),
                _ => None,
            })
            .collect();
        let state = world.snapshot()?;
        for (stream, _, seq) in &mut clients {
            Response::Committed {
                session: world.generation(),
                sequence: *seq,
                boundary: frame.after.tick(),
                state: state.to_vec(),
                accepted: accepted.clone(),
                events: frame.events.clone(),
            }
            .send(stream)?;
        }
    }
    Ok(())
}

fn request(session: u32, tick: u32, action: Action) -> Request {
    Request::Input {
        session,
        sequence: tick,
        target: tick,
        action,
    }
}

fn play(
    mut sockets: Vec<TcpStream>,
    version: Version,
    arena: &mut Arena,
    epoch: u32,
    end: u32,
    trial: &mut Trial,
) -> io::Result<usize> {
    for (i, client) in sockets.iter_mut().enumerate() {
        Request::Join { version }.send(client)?;
        let Response::Joined {
            actor,
            session,
            boundary,
            state,
        } = Response::receive(client)?
        else {
            return Err(io::Error::other("Missing handshake"));
        };
        require(
            actor == Id(i as u8, 1)
                && session == epoch
                && boundary == arena.tick()
                && state == arena.save(),
            "Handshake mismatch",
        )?;
    }
    if epoch > 1 {
        let boundary = arena.tick();
        for client in &mut sockets {
            request(epoch - 1, boundary, Action::Left).send(client)?;
            require(
                matches!(Response::receive(client)?,Response::Stale{sequence} if sequence==boundary),
                "Old generation survived restart",
            )?;
        }
    }
    let mut count = 0;
    for tick in arena.tick()..end {
        let mut attempted = Vec::new();
        let mut accepted = Vec::new();
        for (i, client) in sockets.iter_mut().enumerate() {
            let actor = Id(i as u8, 1);
            let action = match (tick + i as u32) % 12 {
                0 => Action::Right,
                1 => Action::Left,
                2 => Action::Dodge,
                _ => Action::Attack,
            };
            let action = trial.edits.get(&(tick, i as u8)).copied().unwrap_or(action);
            attempted.push(action);
            request(epoch, tick, action).send(client)?;
            if arena.ready_players().any(|id| id == actor) {
                accepted.push(Command { actor, action });
            }
        }
        let frame = arena
            .step(&accepted)
            .map_err(|_| io::Error::other("Offline step failed"))?;
        for client in &mut sockets {
            let Response::Committed {
                session,
                sequence,
                boundary,
                state,
                accepted: closed,
                events,
            } = Response::receive(client)?
            else {
                return Err(io::Error::other("Missing commit"));
            };
            require(
                session == epoch
                    && sequence == tick
                    && boundary == tick + 1
                    && state == arena.save()
                    && closed == accepted
                    && events == frame.events,
                "Commit mismatch",
            )?;
        }
        trial.frames.push(json!({"tick":tick,"session":epoch,"attempted":attempted,"accepted":accepted,"events":frame.events}));
        count += frame.events.len();
    }
    for mut client in sockets {
        require(
            client.read(&mut [0; 1])? == 0,
            "Unexpected trailing updates",
        )?;
    }
    Ok(count)
}

fn run(dir: &Path, players: u8, mut trial: Trial) -> io::Result<serde_json::Value> {
    require((2..=4).contains(&players), "Expected 2 to 4 players")?;
    let version = Version {
        protocol: 1,
        rules: 1,
        content: u32::from(players),
    };
    let mut arena = Arena::default();
    for slot in 0..players {
        arena
            .spawn(slot, Side::Player, 3 + slot % 2, 3 + slot / 2, 255)
            .unwrap();
    }
    if players < 4 {
        arena.spawn(players, Side::Enemy, 4, 4, 255).unwrap();
    }
    let initial = arena;
    let mut count = 0;
    for (epoch, end) in [(1, CUT), (2, END)] {
        let world = if epoch == 1 {
            World::create(dir, initial)?
        } else {
            World::resume(dir, false)?
        };
        let (mut rejected, mut bad_client) = pair()?;
        Request::Join {
            version: Version {
                rules: 0,
                ..version
            },
        }
        .send(&mut bad_client)?;
        require(
            !join(
                &mut rejected,
                &mut Binding::new(Id(0, 1), 1),
                version,
                &world,
            )? && matches!(Response::receive(&mut bad_client)?, Response::Refused),
            "Incompatible join succeeded",
        )?;
        drop((rejected, bad_client));
        let mut streams = Vec::new();
        let mut clients = Vec::new();
        for _ in 0..players {
            let (server, client) = pair()?;
            streams.push(server);
            clients.push(client);
        }
        let start = arena.tick();
        let worker = std::thread::spawn(move || host(world, version, streams, start, end));
        let outcome = play(clients, version, &mut arena, epoch, end, &mut trial);
        worker
            .join()
            .map_err(|_| io::Error::other("Host failed"))??;
        count += outcome?;
    }
    require(
        !trial.edits.is_empty() || players == 4 || count > 0,
        "No combat observed",
    )?;
    Ok(
        json!({"api":1,"players":players,"transport":"tcp_loopback","restart":CUT,"end":arena.tick(),"joins":2*players,"refused":2,"stale":players,"events":count,"frames":trial.frames,"state":arena.save().as_slice()}),
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [path, count, flags @ ..] = args.as_slice() else {
        return Err("Expected NEW_DIRECTORY PLAYERS [--script]".into());
    };
    let players = count.to_str().ok_or("Invalid count")?.parse()?;
    let trial = match flags {
        [] => Trial::default(),
        [flag] if flag == "--script" => Trial::read(io::stdin().lock(), players)?,
        _ => return Err("Expected optional --script".into()),
    };
    println!("{}", run(Path::new(path), players, trial)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_are_unique_and_bounded() {
        let edit = r#"{"tick":17,"slot":1,"action":"right"}"#;
        let parse = |rows: &str, players| {
            Trial::read(
                format!(r#"{{"version":1,"overrides":[{rows}]}}"#).as_bytes(),
                players,
            )
        };
        assert_eq!(parse(edit, 2).unwrap().edits[&(17, 1)], Action::Right);
        assert!(parse(edit, 1).is_err());
        assert!(parse(&edit.replace("17", "64"), 2).is_err());
        assert!(parse(&format!("{edit},{edit}"), 2).is_err());
        assert!(Trial::read(io::repeat(32), 2).is_err());
    }

    #[test]
    fn interrupted_join_does_not_bind_a_seat() {
        use std::{io::Write, net::Shutdown};
        let (mut host, mut client) = pair().unwrap();
        client.write_all(&[20, 0, b'{']).unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        let mut seat = Binding::new(Id(0, 1), 1);
        let version = Version {
            protocol: 1,
            rules: 1,
            content: 2,
        };
        assert!(handshake(&mut host, &mut seat, version).is_err());
        assert!(seat.input(request(1, 0, Action::Right)).is_err());
    }
}
