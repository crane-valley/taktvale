//! Native process lab. Only the controller advances logical time.
#[path = "session_lab/feedback.rs"]
mod feedback;
use feedback::{Profile, Stream};
#[path = "session_lab/link.rs"]
mod link;
#[path = "session_lab/process.rs"]
mod process;

use process::Endpoint;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::env;
use taktvale_action::prediction::{MAX_AHEAD, Pose};
use taktvale_action::session::{Delivery, Operation, Receipt, Session};
use taktvale_action::{Action, Arena, Command, Event, Id, Side};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const START_OUTAGE: u32 = 72;
const RESUME: u32 = 192;
const FREEZE: u32 = 252;
const SESSION: u32 = 1;
const PAGE: usize = 12;
const MAX_PACKETS: usize = 64;

#[derive(Clone, Serialize, Deserialize)]
enum Update {
    State {
        connection: u32,
        bytes: Vec<u8>,
    },
    Events {
        connection: u32,
        first: usize,
        events: Vec<Event>,
    },
}

#[derive(Serialize, Deserialize)]
enum Request {
    Step(Vec<Delivery>),
    Client {
        now: u32,
        connection: u32,
        lead: u32,
        updates: Vec<Update>,
    },
}
#[derive(Serialize, Deserialize)]
enum Reply {
    Frame {
        accepted: Vec<Command>,
        events: Vec<Event>,
        state: Vec<u8>,
        stale: u32,
        late: u32,
        limited: u32,
    },
    View {
        input: Option<Delivery>,
        first: usize,
        applied: Vec<(usize, Event)>,
        display: Option<Pose>,
        boundary: u32,
        state: Vec<u8>,
    },
}

fn setup(players: u8) -> Arena {
    let mut arena = Arena::default();
    for i in 0..players {
        arena
            .spawn(i, Side::Player, 4 + i % 2, 4 + i / 2, 255)
            .unwrap();
    }
    if players < 4 {
        arena.spawn(players, Side::Enemy, 4, 4, 255).unwrap();
    }
    arena
}

struct Client {
    actor: Id,
    confirmed: Arena,
    cursor: usize,
    generation: u32,
    pending: Vec<(u32, Action)>,
}

impl Client {
    fn update(
        &mut self,
        now: u32,
        connection: u32,
        lead: u32,
        updates: Vec<Update>,
    ) -> Result<Reply> {
        if connection < self.generation || updates.len() > MAX_PACKETS {
            return Err("Invalid client batch".into());
        }
        if connection != self.generation {
            self.pending.clear();
        }
        self.generation = connection;
        let first = self.cursor;
        let mut applied = Vec::new();
        for update in updates {
            match update {
                Update::State {
                    connection: c,
                    bytes,
                } if c == connection => {
                    let arena = Arena::load(&bytes).map_err(|_| "Invalid snapshot")?;
                    if arena.tick() > self.confirmed.tick() {
                        self.confirmed = arena;
                    }
                }
                Update::Events {
                    connection: c,
                    first,
                    events,
                } if c == connection => {
                    if events.len() > PAGE {
                        return Err("Invalid event page".into());
                    }
                    if let Some(offset) = self.cursor.checked_sub(first)
                        && let Some(fresh) = events.get(offset..)
                    {
                        self.cursor += fresh.len();
                        applied.extend(
                            fresh
                                .iter()
                                .cloned()
                                .enumerate()
                                .map(|(i, e)| (first + offset + i, e)),
                        );
                    }
                }
                _ => {}
            }
        }
        let target = now.checked_add(lead).ok_or("Clock overflow")?;
        let start = self.confirmed.tick();
        self.pending.retain(|(t, _)| *t >= start);
        let input = if now < 236
            && (start..start.saturating_add(MAX_AHEAD as u32)).contains(&target)
            && self.confirmed.pose(self.actor).is_some()
        {
            if self.pending.last().is_some_and(|(t, _)| *t >= target) {
                return Err("Repeated target".into());
            }
            let action = match (now + u32::from(self.actor.0)) % 16 {
                0 => Action::Right,
                1 => Action::Left,
                2 => Action::Dodge,
                _ => Action::Attack,
            };
            self.pending.push((target, action));
            Some(Delivery {
                session: SESSION,
                actor: self.actor,
                connection,
                operation: Operation::Input { target, action },
            })
        } else {
            None
        };
        let boundary = self.pending.last().map_or(start, |(t, _)| *t + 1);
        let mut actions = vec![None; (boundary - start) as usize];
        for &(tick, action) in &self.pending {
            actions[(tick - start) as usize] = Some(action);
        }
        let display = self
            .confirmed
            .preview_local(self.actor, &actions)
            .map_err(|_| "Invalid prediction")?;
        Ok(Reply::View {
            display,
            boundary,
            input,
            first,
            applied,
            state: self.confirmed.save().to_vec(),
        })
    }
}

enum Role {
    Server(Session),
    Client(Client),
}

impl Role {
    fn new(players: u8, slot: u8) -> Result<Self> {
        if !(2..=4).contains(&players) || slot > players {
            return Err("Invalid role".into());
        }
        let arena = setup(players);
        Ok(if slot == players {
            Self::Server(Session::new(SESSION, arena))
        } else {
            Self::Client(Client {
                actor: Id(slot, 1),
                confirmed: arena,
                cursor: 0,
                generation: 1,
                pending: vec![],
            })
        })
    }
    fn handle(&mut self, req: Request) -> Result<Reply> {
        match (self, req) {
            (Self::Server(host), Request::Step(batch)) => {
                if batch.len() > MAX_PACKETS {
                    return Err("Admission batch full".into());
                }
                let mut stale = 0;
                let mut late = 0;
                let mut limited = 0;
                for input in batch {
                    match host.deliver(input) {
                        Receipt::StaleConnection => stale += 1,
                        Receipt::Late => late += 1,
                        Receipt::RateLimited => limited += 1,
                        _ => {}
                    }
                }
                let (frame, records) = host.advance().map_err(|_| "Step failed")?;
                let accepted = records
                    .into_iter()
                    .filter_map(|r| match r.decision {
                        taktvale_action::session::Decision::Accepted(action) => Some(Command {
                            actor: r.actor,
                            action,
                        }),
                        _ => None,
                    })
                    .collect();
                Ok(Reply::Frame {
                    accepted,
                    events: frame.events,
                    state: host.snapshot().to_vec(),
                    stale,
                    late,
                    limited,
                })
            }
            (
                Self::Client(c),
                Request::Client {
                    now,
                    connection,
                    lead,
                    updates,
                },
            ) => c.update(now, connection, lead, updates),
            _ => Err("Unexpected request".into()),
        }
    }
}

fn check_events(
    applied: &mut Vec<Event>,
    first: usize,
    page: Vec<Event>,
    expected: &[Event],
) -> Result<()> {
    if first != applied.len() {
        return Err(format!("Expected cursor {}, got {first}", applied.len()).into());
    }
    for (offset, event) in page.iter().enumerate() {
        let index = first + offset;
        if expected.get(index) != Some(event) {
            return Err(format!(
                "Event {index}: expected {:?}, got {event:?}",
                expected.get(index)
            )
            .into());
        }
    }
    applied.extend(page);
    Ok(())
}

// Independent countdown model for this fixture's one-tick wind-up.
fn reference(view: Arena, actor: Id, pending: &[(u32, Action)], end: u32) -> Option<Pose> {
    let mut pose = view.pose(actor)?;
    for tick in view.tick()..end {
        if pose.recovery == 0
            && pose.dodge == 0
            && let Some((_, action)) = pending.iter().find(|(t, _)| *t == tick)
        {
            match action {
                Action::Left => pose.x = pose.x.saturating_sub(1),
                Action::Right => pose.x = (pose.x + 1).min(15),
                Action::Up => pose.y = pose.y.saturating_sub(1),
                Action::Down => pose.y = (pose.y + 1).min(15),
                Action::Attack => pose.recovery = 4,
                Action::Dodge => pose.dodge = 2,
            }
        }
        pose.recovery = pose.recovery.saturating_sub(1);
        pose.dodge = pose.dodge.saturating_sub(1);
    }
    Some(pose)
}
struct Peer {
    pending: Vec<(u32, Action)>,
    endpoint: Endpoint,
    stream: Stream,
    up: link::Link<Delivery>,
    down: link::Link<Update>,
    applied: Vec<Event>,
    view: Arena,
    connection: u32,
}

fn run(
    mode: &str,
    players: u8,
    rtt: u32,
    loss: u32,
    trace: bool,
    profile: Profile,
) -> Result<serde_json::Value> {
    let feedback = profile != Profile::Original;
    let local = mode == "player";
    if let Profile::Capture { slot, .. } = profile
        && slot >= players as usize
    {
        return Err("Unknown seat".into());
    }
    if !matches!(mode, "player" | "dedicated")
        || !(2..=4).contains(&players)
        || !matches!(rtt, 0 | 80 | 160)
        || !matches!(loss, 0 | 2 | 5)
    {
        return Err("Invalid trial parameters".into());
    }
    let lead = ((rtt / 2 + 20) * 60).div_ceil(1000) + 2;
    let mut host = Endpoint::new(players, players, local)?;
    let mut oracle = setup(players);
    let mut peers = Vec::new();
    for slot in 0..players {
        peers.push(Peer {
            endpoint: Endpoint::new(players, slot, local)?,
            stream: Stream::new(slot),
            up: link::Link::new(11 + u32::from(slot)),
            down: link::Link::new(37 + u32::from(slot)),
            applied: Vec::new(),
            view: oracle,
            pending: Vec::new(),
            connection: 1,
        });
    }
    let mut trace_rows = Vec::new();
    let mut predictions = Vec::new();
    let mut digest = Sha256::new();
    let mut history = vec![oracle];
    let mut event_ticks = vec![];
    let mut confirmed = Vec::new();
    let mut accepted_count = 0;
    let mut stale_count = 0;
    let mut late_count = 0;
    let mut limited_count = 0;
    let mut resume_cursor = 0;
    let mut recovered = None;
    let mut closed = None;
    for now in 0..=FREEZE + 120 {
        let mut batch = Vec::new();
        for (slot, peer) in peers.iter_mut().enumerate() {
            let actor = Id(slot as u8, 1);
            let interrupted = slot == 1;
            let down = interrupted && (START_OUTAGE..RESUME).contains(&now);
            if interrupted && (now == START_OUTAGE || now == RESUME) {
                batch.push(Delivery {
                    session: SESSION,
                    actor,
                    connection: 1,
                    operation: if down {
                        Operation::Disconnect
                    } else {
                        Operation::Reconnect
                    },
                });
                if !down {
                    resume_cursor = confirmed.len();
                    peer.connection = 2;
                    peer.pending.clear();
                    batch.push(Delivery {
                        session: SESSION,
                        actor,
                        connection: 1,
                        operation: Operation::Input {
                            target: now,
                            action: Action::Left,
                        },
                    });
                }
            }
            let mut updates = peer.down.receive(now);
            if down {
                updates.clear();
            }
            let Reply::View {
                display,
                boundary,
                input,
                first,
                applied,
                state,
            } = peer.endpoint.request(Request::Client {
                now,
                connection: peer.connection,
                lead,
                updates,
            })?
            else {
                return Err("Missing client view".into());
            };
            if applied
                .iter()
                .enumerate()
                .any(|(i, (index, _))| *index != first + i)
            {
                return Err(format!("Tick {now}, slot {slot}: wrong event number").into());
            }
            let duplicate = matches!(profile,Profile::Capture{slot:s,duplicate:true} if s==slot);
            peer.stream
                .present(now, peer.connection, &applied, duplicate);
            let applied: Vec<_> = applied.into_iter().map(|(_, e)| e).collect();
            if trace {
                trace_rows.push(json!({"tick":now,"slot":slot,"connection":peer.connection,"cursor":first,"applied":applied,"pose":display,"predicted_boundary":boundary,"input":input}));
            }
            check_events(&mut peer.applied, first, applied, &confirmed).map_err(|err| {
                format!(
                    "Tick {now}, slot {slot}, generation {}: {err}",
                    peer.connection
                )
            })?;
            if feedback {
                if !down {
                    peer.stream
                        .acks
                        .send(now, rtt, loss, (peer.connection, peer.applied.len()))?;
                }
                for ack in peer.stream.acks.receive(now) {
                    if !down {
                        peer.stream.receive(peer.connection, ack)?;
                    }
                }
                if trace {
                    trace_rows.push(json!({"tick":now,"slot":slot,"acknowledged":peer.stream.next,"published":peer.stream.sent}));
                }
            }
            let view = Arena::load(&state).map_err(|_| "Invalid client state")?;
            if view.tick() < peer.view.tick() || history.get(view.tick() as usize) != Some(&view) {
                return Err("Incorrect confirmed state".into());
            }
            peer.pending.retain(|(t, _)| *t >= view.tick());
            if let Some(Delivery {
                operation: Operation::Input { target, action },
                ..
            }) = input
            {
                if target != now + lead || target < view.tick() || target - view.tick() >= 24 {
                    return Err("Target out of range".into());
                }
                peer.pending.push((target, action));
            }
            let end = peer.pending.last().map_or(view.tick(), |(t, _)| *t + 1);
            if end != boundary || display != reference(view, actor, &peer.pending, end) {
                return Err(format!("Tick {now}, slot {slot}: incorrect pose {display:?} at {boundary}, expected {:?} at {end}",reference(view,actor,&peer.pending,end)).into());
            }
            if end > view.tick() {
                predictions.push((actor, end, display));
            }
            peer.view = view;
            if interrupted
                && now >= RESUME
                && recovered.is_none()
                && view.tick() >= RESUME
                && peer.applied.len() >= resume_cursor
            {
                recovered = Some(now - RESUME);
            }
            if !down && let Some(packet) = input {
                if packet.actor != actor
                    || packet.session != SESSION
                    || packet.connection != peer.connection
                    || !matches!(packet.operation, Operation::Input { .. })
                    || serde_json::to_vec(&packet)?.len() > 256
                {
                    return Err("Invalid seat input".into());
                }
                peer.up.send(now, rtt, loss, packet)?;
            }
            batch.extend(peer.up.receive(now));
        }
        if now < FREEZE {
            if trace {
                trace_rows.push(json!({"tick":now,"arrivals":batch}));
            }
            let Reply::Frame {
                accepted,
                events,
                state,
                stale,
                late,
                limited,
            } = host.request(Request::Step(batch))?
            else {
                return Err("Missing server frame".into());
            };
            if now == RESUME && stale == 0 {
                return Err("Old connection accepted".into());
            }
            stale_count += stale;
            late_count += late;
            limited_count += limited;
            accepted_count += accepted.len();
            let frame = oracle.step(&accepted).map_err(|_| "Invalid accepted log")?;
            if events != frame.events || state != oracle.save() {
                return Err("Offline replay divergence".into());
            }
            if trace {
                trace_rows.push(
                    json!({"tick":now,"accepted":accepted,"first":confirmed.len(),"events":events}),
                );
            }
            digest.update(serde_json::to_vec(&(accepted, &events))?);
            digest.update(&state);
            history.push(oracle);
            event_ticks.extend(std::iter::repeat_n(now, events.len()));
            confirmed.extend(events);
        }
        if now >= FREEZE
            && peers.iter().all(|p| {
                p.view == oracle
                    && p.applied == confirmed
                    && (!feedback || p.stream.next == confirmed.len())
            })
        {
            closed = Some(now - FREEZE);
            break;
        }
        for (slot, peer) in peers.iter_mut().enumerate() {
            if slot == 1 && (START_OUTAGE..RESUME).contains(&now) {
                continue;
            }
            let connection = peer.connection;
            if oracle.tick().is_multiple_of(3) {
                peer.down.send(
                    now,
                    rtt,
                    loss,
                    Update::State {
                        connection,
                        bytes: oracle.save().to_vec(),
                    },
                )?;
            }
            let start = if feedback {
                peer.stream.next
            } else {
                peer.applied.len()
            };
            let pages = if feedback { 2 } else { 1 };
            for first in (start..confirmed.len()).step_by(PAGE).take(pages) {
                let end = (first + PAGE).min(confirmed.len());
                peer.stream.sent = peer.stream.sent.max(end);
                peer.down.send(
                    now,
                    rtt,
                    loss,
                    Update::Events {
                        connection,
                        first,
                        events: confirmed[first..end].to_vec(),
                    },
                )?;
            }
        }
    }
    let resume_ticks = recovered
        .filter(|n| *n <= 120)
        .ok_or("Reconnect deadline missed")?;
    let drain_ticks = closed.ok_or("Confirmed state or event mismatch after drain")?;
    if accepted_count == 0 || (players < 4 && confirmed.is_empty()) {
        return Err("Empty combat workload".into());
    }
    for (slot, peer) in peers.iter().enumerate() {
        if !matches!(profile,Profile::Capture{slot:s,duplicate:true} if slot==s) {
            peer.stream.verify(&confirmed)?;
        }
    }
    if let Profile::Capture { slot, duplicate } = profile {
        return peers[slot].stream.capture(
            slot,
            FREEZE + drain_ticks,
            &event_ticks,
            &confirmed,
            duplicate,
        );
    }
    let corrections = predictions
        .iter()
        .filter(|(actor, end, pose)| history[*end as usize].pose(*actor) != *pose)
        .count();
    let lost: u32 = peers.iter().map(|p| p.up.lost + p.down.lost).sum();
    let copies: u32 = peers.iter().map(|p| p.up.copies + p.down.copies).sum();
    let reordered: u32 = peers
        .iter()
        .map(|p| p.up.reordered + p.down.reordered)
        .sum();
    let mut report = json!({"mode":mode,"players":players,"rtt_ms":rtt,"loss_percent":loss,"lead":lead,
        "trajectory":format!("{:x}",digest.finalize()),"predictions":predictions.len(),"prediction_errors":corrections,
        "lost":lost,"copies":copies,"reordered":reordered,"accepted":accepted_count,
        "late":late_count,"stale":stale_count,"rate_limited":limited_count,
        "confirmed_events":confirmed.len(),"resume_ticks":resume_ticks,"drain_ticks":drain_ticks});
    if feedback {
        let sum = |f: fn(&link::Link<(u32, usize)>) -> u32| {
            peers.iter().map(|p| f(&p.stream.acks)).sum::<u32>()
        };
        report["ack"] = json!({"lost":sum(|l|l.lost),"copies":sum(|l|l.copies),"reordered":sum(|l|l.reordered),
            "cursors":peers.iter().map(|p|p.stream.next).collect::<Vec<_>>()});
    }
    if trace {
        report["trace"] = serde_json::Value::Array(trace_rows);
    }
    Ok(report)
}

fn main() -> Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let profile = if args.first().is_some_and(|arg| arg == "feedback") {
        args.remove(0);
        Profile::Feedback
    } else {
        Profile::Original
    };
    let results = match args.as_slice() {
        [op, players, slot] if op == "worker" => {
            return process::serve(Role::new(players.parse()?, slot.parse()?)?);
        }
        [op, mode, players, rtt, loss, slot] if matches!(op.as_str(),"capture"|"capture-duplicate") && profile==Profile::Feedback => {
            let profile=Profile::Capture{slot:slot.parse()?,duplicate:op=="capture-duplicate"};
            println!("{}",run(mode,players.parse()?,rtt.parse()?,loss.parse()?,false,profile)?);
            return Ok(());
        }
        [op, mode, players, rtt, loss] if op == "trace" => vec![run(
            mode,
            players.parse()?,
            rtt.parse()?,
            loss.parse()?,
            true,profile,
        )?],
        [mode, players, rtt, loss] => {
            vec![run(
                mode,
                players.parse()?,
                rtt.parse()?,
                loss.parse()?,
                false,profile,
            )?]
        }
        [op] if op == "matrix" => {
            let mut results = Vec::new();
            for mode in ["player", "dedicated"] {
                for players in 2..=4 {
                    for rtt in [0, 80, 160] {
                        for loss in [0, 2, 5] {
                            let trial = run(mode, players, rtt, loss, false,profile)
                                .map_err(|err| format!("{mode} {players} {rtt} {loss}: {err}"))?;
                            results.push(trial);
                        }
                    }
                }
            }
            let (player, dedicated) = results.split_at(results.len() / 2);
            for (a, b) in player.iter().zip(dedicated) {
                let mut paired = a.clone();
                paired["mode"] = json!("dedicated");
                if &paired != b {
                    return Err(format!("Host mismatch: {a} vs {b}").into());
                }
            }
            results
        }
        _ => return Err("Expected [feedback] matrix, [feedback] [trace] MODE PLAYERS RTT LOSS or feedback capture[-duplicate] MODE PLAYERS RTT LOSS SLOT".into()),
    };
    let version = if profile == Profile::Original { 1 } else { 2 };
    println!("{}", json!({"version":version,"trials":results}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicates_gaps_and_old_connections_do_not_advance_the_wrong_cursor() {
        let mut c = Client {
            actor: Id(0, 1),
            confirmed: setup(2),
            cursor: 0,
            generation: 1,
            pending: vec![],
        };
        let x = || Event::Death(Id(1, 1));
        let y = || Event::Death(Id(2, 1));
        let page = |connection, first, events| Update::Events {
            connection,
            first,
            events,
        };
        let updates = vec![
            page(1, 0, vec![y()]),
            page(2, 1, vec![y()]),
            page(2, 0, vec![x()]),
            page(2, 0, vec![x()]),
            page(2, 0, vec![x(), y()]),
        ];
        let Reply::View { first, applied, .. } = c.update(9, 2, 5, updates).unwrap() else {
            unreachable!()
        };
        let expected = [x(), y()];
        let mut observed = Vec::new();
        assert_eq!(applied, [(0, x()), (1, y())]);
        check_events(
            &mut observed,
            first,
            applied.into_iter().map(|(_, e)| e).collect(),
            &expected,
        )
        .unwrap();
        assert_eq!(observed, expected);
        assert!(check_events(&mut observed, 2, vec![y()], &expected).is_err());
        assert!(check_events(&mut Vec::new(), 0, vec![x(), x()], &expected).is_err());
        assert!(check_events(&mut Vec::new(), 1, vec![y()], &expected).is_err());
    }

    #[test]
    fn stale_snapshots_cannot_rewind_state_or_bypass_the_lead_limit() {
        let mut c = Client {
            actor: Id(0, 1),
            confirmed: setup(2),
            cursor: 0,
            generation: 1,
            pending: vec![],
        };
        let mut a = c.confirmed;
        let s = |connection, a: Arena| Update::State {
            connection,
            bytes: a.save().to_vec(),
        };
        let old = s(2, a);
        a.step(&[]).unwrap();
        let new = s(2, a);
        a.step(&[]).unwrap();
        let stale = s(1, a);
        let Reply::View { input, .. } = c.update(18, 2, 6, vec![new, old, stale]).unwrap() else {
            unreachable!()
        };
        assert_eq!(c.confirmed.tick(), 1);
        assert!(input.is_some());
        let Reply::View { input, .. } = c.update(19, 2, 6, vec![]).unwrap() else {
            unreachable!()
        };
        assert!(input.is_none());
    }
}
