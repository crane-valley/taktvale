use super::{
    ACK, FINISH, FULL_PERIOD, HELLO, History, JOIN, LIMIT, START, View, connect, hello, invalid,
    next, receipt, send_parts, valid_tip, write_before,
};
use crate::{
    party::{TURN_BUDGET, address, read_before},
    wilds::{
        Plan, World,
        feed::{Frame, MAX_PACKET},
        sleep::{self, Operation},
    },
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{self, ErrorKind, IoSlice},
    net::{TcpListener, TcpStream},
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub struct Broadcast<'a> {
    pub tip: &'a str,
    pub stop: u32,
    pub directory: &'a Path,
    pub port: u16,
    pub slots: &'a [u8],
}

struct Peer {
    socket: TcpStream,
    slot: u8,
    last: Option<(View, Frame)>,
    history: History,
}

impl Peer {
    fn transmit(
        &mut self,
        view: &View,
        base: Option<&View>,
        scratch: &mut Vec<u8>,
        end: Instant,
    ) -> io::Result<Frame> {
        let frame = view.frame(base, scratch).map_err(invalid)?;
        let len = scratch.len();
        // The RWA1 body already has a tick and checksum. Add only its length.
        let header = (len as u16).to_le_bytes();
        send_parts(
            &mut self.socket,
            &mut [IoSlice::new(&header), IoSlice::new(scratch)],
            end,
        )?;
        self.history.totals.packet(len, frame.full);
        Ok(frame)
    }

    fn send(
        &mut self,
        world: &World,
        first: u32,
        scratch: &mut Vec<u8>,
        end: Instant,
    ) -> io::Result<()> {
        let view = View::sample(world, self.slot).map_err(invalid)?;
        let base = self.last.take();
        let delta = !(world.tick() - first).is_multiple_of(FULL_PERIOD);
        let frame = self.transmit(
            &view,
            if delta {
                base.as_ref().map(|(v, _)| v)
            } else {
                None
            },
            scratch,
            end,
        )?;
        self.last = Some((view, frame));
        Ok(())
    }

    fn confirm(&mut self, scratch: &mut Vec<u8>, end: Instant) -> io::Result<()> {
        let (view, frame) = self.last.take().unwrap();
        let sum = frame.checksum;
        let mut ack = read_before::<ACK>(&mut self.socket, end)?;
        if !frame.full && ack == receipt(view.tick(), None) {
            self.history.totals.requests += 1;
            self.transmit(&view, None, scratch, end)?;
            ack = read_before(&mut self.socket, end)?;
        }
        if ack != receipt(view.tick(), Some(sum)) {
            return Err(invalid("Observer did not confirm the current view"));
        }
        self.history.accept(&view, sum);
        self.last = Some((view, frame));
        Ok(())
    }
}

fn accept(listener: &TcpListener, end: Instant) -> io::Result<TcpStream> {
    while Instant::now() < end {
        match listener.accept() {
            Ok((socket, peer)) if peer.ip().is_loopback() => {
                connect(&socket)?;
                return Ok(socket);
            }
            Ok(_) => return Err(invalid("Observer outside loopback")),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                thread::sleep(Duration::from_millis(2))
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        ErrorKind::TimedOut,
        "Observer join timed out",
    ))
}

struct Group {
    start: u32,
    next: u32,
    peers: Vec<Peer>,
    buffer: Vec<u8>,
}
impl Group {
    fn join(
        world: &World,
        config: &Broadcast<'_>,
        mut slots: BTreeSet<u8>,
        ready: impl FnOnce(u16, u32) -> io::Result<()>,
    ) -> io::Result<Self> {
        let start = world.tick();
        if !(1..=LIMIT).contains(&config.stop.saturating_sub(start)) {
            return Err(invalid("Expected a stream of 1..3600 ticks"));
        }
        let listener = TcpListener::bind(address(config.port))?;
        listener.set_nonblocking(true)?;
        ready(listener.local_addr()?.port(), start)?;
        let mut peers = Vec::with_capacity(slots.len());
        let deadline = Instant::now() + JOIN;
        while !slots.is_empty() {
            let mut socket = accept(&listener, deadline)?;
            let intro =
                read_before::<HELLO>(&mut socket, deadline.min(Instant::now() + TURN_BUDGET))?;
            let slot = intro[4];
            if !slots.remove(&slot) || intro != hello(slot, &world.id, config.tip) {
                return Err(invalid("Unexpected observer, plan or starting tip"));
            }
            peers.push(Peer {
                slot,
                socket,
                last: None,
                history: History::new(),
            });
        }
        peers.sort_unstable_by_key(|p| p.slot);
        let mut welcome = [0; START];
        welcome[..4].copy_from_slice(b"RWL1");
        welcome[4..8].copy_from_slice(&start.to_le_bytes());
        welcome[8..].copy_from_slice(&config.stop.to_le_bytes());
        let end = Instant::now() + TURN_BUDGET;
        for peer in &mut peers {
            write_before(&mut peer.socket, &welcome, end)?;
        }
        Ok(Self {
            start,
            next: start,
            peers,
            buffer: Vec::with_capacity(MAX_PACKET),
        })
    }

    fn show(&mut self, world: &World, stop: u32) -> io::Result<()> {
        if self.next == world.tick() {
            let deadline = Instant::now() + TURN_BUDGET;
            for peer in &mut self.peers {
                peer.send(world, self.start, &mut self.buffer, deadline)?;
            }
            for peer in &mut self.peers {
                peer.confirm(&mut self.buffer, deadline)?;
            }
            self.next = next(self.next, stop);
        }
        Ok(())
    }

    fn finish(self, tip: &str) -> Value {
        let mut done = [0; FINISH];
        done[..4].copy_from_slice(b"RWC1");
        done[4..].copy_from_slice(tip.as_bytes());
        let deadline = Instant::now() + TURN_BUDGET;
        let mut reports = Vec::with_capacity(self.peers.len());
        for mut peer in self.peers {
            // Publication already succeeded. A lost notification cannot roll it back.
            let sent = write_before(&mut peer.socket, &done, deadline).is_ok();
            if sent {
                peer.history.totals.host_bytes += FINISH as u64;
            }
            reports.push(json!({
                "slot":peer.slot,
                "history_sha256":peer.history.digest(),
                "traffic":peer.history.totals,
                "commit_sent":sent
            }));
        }
        Value::Array(reports)
    }
}

/// Validate the saved starting state before listening. An exact retry returns
/// the existing commit without opening a lobby or sending duplicate snapshots.
pub fn broadcast(
    plan: Plan,
    config: Broadcast<'_>,
    ready: impl FnOnce(u16, u32) -> io::Result<()>,
) -> io::Result<Value> {
    if config.slots.is_empty() || config.slots.len() > plan.paths.len() || !valid_tip(config.tip) {
        return Err(invalid("Expected an observer set and a saved wildlife tip"));
    }
    let mut slots = BTreeSet::new();
    for &slot in config.slots {
        if usize::from(slot) >= plan.paths.len() || !slots.insert(slot) {
            return Err(invalid("Use distinct traveler slots from the plan"));
        }
    }
    let mut lobby = Some((slots, ready));
    let mut group = None;
    let mut result = sleep::observed(
        plan,
        config.directory,
        Operation::Advance {
            tip: config.tip,
            stop: config.stop,
        },
        |world| {
            if let Some((slots, ready)) = lobby.take() {
                group = Some(Group::join(world, &config, slots, ready)?);
            }
            group.as_mut().unwrap().show(world, config.stop)
        },
    )?;
    result["observers"] = match group {
        Some(g) => g.finish(result["tip"].as_str().unwrap()),
        None => json!([]),
    };
    Ok(result)
}
