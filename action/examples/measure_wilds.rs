//! Single-process observer exercise. All clients read the encoded bytes.
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use taktvale_action::wilds::{
    Body, Leg, Path, Plan, RADIUS, SIDE, World,
    feed::{MAX_PACKET, Replica, View},
};

const TICKS: u32 = 3600;
const DENSITY: u8 = 32;
fn course(count: u8) -> Plan {
    let paths = (0..count)
        .map(|slot| {
            let i = i32::from(slot);
            let start = [
                (i % 8 * 8 - 28) * SIDE + SIDE / 2,
                (i / 8 * 8 - 12) * SIDE + SIDE / 2,
            ];
            let legs = [[512, 0], [-512, 0], [0, -512], [0, 512]]
                .map(|step| Leg { ticks: 900, step })
                .to_vec();
            Path { slot, start, legs }
        })
        .collect();
    Plan {
        version: 1,
        seed: 143,
        radius: RADIUS,
        herd: DENSITY,
        ticks: TICKS,
        paths,
    }
}

#[derive(Default)]
struct Times(Vec<u64>);
impl Times {
    fn record(&mut self, d: Duration) {
        self.0.push(d.as_nanos() as u64);
    }
    fn summary(mut self) -> Value {
        self.0.sort_unstable();
        let n = self.0.len();
        if n == 0 {
            return Value::Null;
        }
        let rank = |f: usize| self.0[(n * f).div_ceil(100) - 1];
        json!({"count":n,"p50":rank(50),"p95":rank(95),"p99":rank(99),"max":rank(100),
            "over_60hz":self.0.iter().filter(|&&v|v>1_000_000_000/60).count()})
    }
}
struct Connection {
    slot: u8,
    rx: Replica,
    sent: Option<View>,
    wire: Vec<u8>,
}
#[derive(Default)]
struct Traffic {
    full: u32,
    delta: u32,
    checks: u32,
    losses: u32,
    repairs: u32,
    bytes: usize,
    equivalent: usize,
    repair_bytes: usize,
    sent_ns: Times,
    receive_ns: Times,
    resync_ns: Times,
}
impl Connection {
    fn send(&mut self, world: &World, log: &mut Traffic) -> Duration {
        let start = Instant::now();
        let next = View::sample(world, self.slot).unwrap();
        let t = world.tick();
        let base = if t.is_multiple_of(60) {
            None
        } else {
            self.sent.as_ref()
        };
        let full = next.encode(base, &mut self.wire).unwrap();
        let mut host = start.elapsed();
        log.sent_ns.record(host);
        if full {
            log.full += 1;
        } else {
            log.delta += 1;
        }
        log.bytes += self.wire.len();
        log.equivalent += next.full_len();
        assert!(self.wire.len() <= next.full_len() && self.wire.len() <= MAX_PACKET);
        if t % 120 == 30 {
            log.losses += 1;
        } else {
            let start = Instant::now();
            if let Err(err) = self.rx.receive(&self.wire) {
                assert_eq!(err, "need_full");
                assert_eq!(t % 120, 36);
                assert_eq!(self.rx.view().unwrap().tick(), t - 12);
                let stamp = Instant::now();
                assert!(next.encode(None, &mut self.wire).unwrap());
                host += stamp.elapsed();
                log.bytes += self.wire.len();
                log.repair_bytes += self.wire.len();
                log.repairs += 1;
                self.rx.receive(&self.wire).unwrap();
                log.resync_ns.record(start.elapsed());
            } else {
                log.receive_ns.record(start.elapsed());
            }
            assert_eq!(self.rx.view(), Some(&next));
            log.checks += 1;
        }
        self.sent = Some(next);
        host
    }
}

fn main() {
    let n = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u8>().ok())
        .unwrap_or(0);
    if !matches!(n, 4 | 8 | 16 | 32) || std::env::args().len() != 2 {
        eprintln!("Usage: measure_wilds 4|8|16|32");
        std::process::exit(2);
    }
    let plan = course(n);
    let mut w = World::new(plan.clone()).unwrap();
    let mut peers = (0..n)
        .map(|slot| Connection {
            slot,
            rx: Replica::new(&w, slot).unwrap(),
            sent: None,
            wire: Vec::with_capacity(MAX_PACKET),
        })
        .collect::<Vec<_>>();
    let mut traffic = Traffic::default();
    let mut tick = Times::default();
    let mut simulation = Times::default();
    let mut publishing = Times::default();
    for t in 0..=TICKS {
        let start = Instant::now();
        if t != 0 {
            w.advance().unwrap();
        }
        let mut host = start.elapsed();
        if t != 0 {
            simulation.record(host);
        }
        if t % 6 == 0 {
            for peer in &mut peers {
                host += peer.send(&w, &mut traffic);
            }
            if t != 0 {
                publishing.record(host);
            }
        }
        if t != 0 {
            tick.record(host);
        }
    }
    assert_eq!(
        traffic.checks + traffic.losses,
        u32::from(n) * (1 + TICKS / 6)
    );
    assert_eq!(traffic.losses, u32::from(n) * 30);
    assert_eq!(traffic.repairs, traffic.losses);
    assert_eq!(w.active_len(), usize::from(n) * 9);
    let state = w.digest();
    let schedule = w.schedule();
    let begin = Instant::now();
    let mut replay = World::new(plan).unwrap();
    replay.advance_to(TICKS).unwrap();
    let replay_ns = begin.elapsed().as_nanos() as u64;
    assert_eq!(replay.digest(), state);
    assert_eq!(replay.schedule(), schedule);
    assert_eq!(replay.counts(), w.counts());
    for p in peers {
        assert_eq!(p.rx.view(), Some(&View::sample(&replay, p.slot).unwrap()));
    }
    let ran = json!({"connections":n,"ticks":TICKS,"state":state,"schedule":schedule,"counts":w.counts(),
        "active":w.active_len(),"sleeping":w.sleeping_len(),
        "body_bytes":(w.active_len()+w.sleeping_len())*usize::from(DENSITY)*size_of::<Body>(),
        "traffic":{"full":traffic.full,"delta":traffic.delta,"checked":traffic.checks,
           "dropped":traffic.losses,"repairs":traffic.repairs,"bytes":traffic.bytes,
           "full_only_bytes":traffic.equivalent,"repair_bytes":traffic.repair_bytes,
           "bytes_per_seat_second":traffic.bytes/(usize::from(n)*60)}});
    println!(
        "{}",
        json!({"results":ran,
        "nanoseconds":{"advance":simulation.summary(),"host":tick.summary(),"publish_tick":publishing.summary(),
         "send":traffic.sent_ns.summary(),"receive":traffic.receive_ns.summary(),
         "resync":traffic.resync_ns.summary(),"replay":replay_ns}})
    );
}
