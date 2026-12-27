//! Verify two players and their read-only projections against a fresh remote room.
//! See docs/online-observations.md for the host command and timing boundaries.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::{Ipv4Addr, SocketAddrV4},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use taktvale_action::{
    camp::{
        self, Camp, Input, Item, Task,
        store::session::{Client, Outcome, Role, Update},
    },
    frontier::{
        Mission, SAMPLE,
        crew::{Guest, Log},
    },
    replication::{Game, Source, Subscription},
};

const BUDGETS: [usize; 2] = [512, 160];
// A guest can finish playing before we start draining its observer's rows.
const MAX_REPLIES: usize = 4096;

struct Process {
    name: String,
    p: Child,
    rx: Receiver<Value>,
}
impl Process {
    fn spawn(name: &str, c: &mut Command) -> Self {
        let mut p = c
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = p.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(MAX_REPLIES + 1);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let row = serde_json::from_str(&line).expect("Expected status JSON");
                if tx.send(row).is_err() {
                    break;
                }
            }
        });
        Self {
            name: name.into(),
            p,
            rx,
        }
    }
    fn row(&mut self) -> Value {
        self.rx
            .recv_timeout(Duration::from_secs(45))
            .unwrap_or_else(|e| panic!("{} read {e}", self.name))
    }
    fn check(&mut self, name: &str) -> Value {
        let msg = self.row();
        assert_eq!(msg["event"], name, "{} status", self.name);
        msg
    }
    fn finish(&mut self) {
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some(status) = self.p.try_wait().unwrap() {
                assert!(status.success(), "{} exited with {status}", self.name);
                break;
            }
            assert!(Instant::now() < until, "{} not stopped", self.name);
            thread::sleep(Duration::from_millis(10))
        }
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        if self.p.try_wait().ok().flatten().is_none() {
            let _ = self.p.kill();
            let _ = self.p.wait();
        }
    }
}
struct Config<'a> {
    program: &'a str,
    keys: &'a str,
    out: &'a str,
    game: &'a str,
    name: &'a str,
    via: bool,
    full: bool,
    count: usize,
}
impl Config<'_> {
    fn exe(&self) -> Command {
        Command::new(self.program)
    }
    fn mode(&self) -> &str {
        if self.via { "--relay" } else { "--direct" }
    }
    fn observe(&self, end: &str, seat: usize) -> (Process, Value) {
        let mut c = self.exe();
        let polls = if self.game == "emberford" {
            MAX_REPLIES
        } else {
            self.count
        };
        c.args([
            "observe",
            &format!("{}/{}/observer-{seat}", self.keys, self.game),
            self.mode(),
            end,
            &BUDGETS[seat - 1].to_string(),
            &polls.to_string(),
        ]);
        if self.full {
            c.arg("--full");
        }
        let mut p = Process::spawn("observe", &mut c);
        let row = p.check("observation");
        assert_eq!(row["seat"], seat);
        assert_eq!(row["view"]["at"], 0);
        (p, row)
    }
    fn player(&self, end: &str, seat: usize) -> (Process, SocketAddrV4) {
        let mut p = Process::spawn(
            "join",
            self.exe().args([
                "join",
                &format!("{}/{}/player-{seat}", self.keys, self.game),
                self.mode(),
                end,
            ]),
        );
        let row = p.check("waiting");
        assert_eq!(row["seat"], seat);
        (
            p,
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, row["port"].as_u64().unwrap() as u16),
        )
    }
}
fn snapshots(src: Source) -> [Value; 2] {
    let game = match src {
        Source::Alder(_, _) => Game::Alder,
        Source::Emberford(_) => Game::Emberford,
    };
    std::array::from_fn(|n| {
        serde_json::to_value(
            Subscription::new(game, n as u8 + 1, BUDGETS[n])
                .unwrap()
                .project(src)
                .unwrap(),
        )
        .unwrap()
    })
}
// Retain both expected projections at every committed boundary. Polls can skip ticks.
fn travel(cfg: &Config<'_>, end: &str) -> (Value, Vec<[Value; 2]>) {
    let mut links = vec![];
    let count = cfg.count;
    for seat in 1..=2 {
        let (mut link, addr) = cfg.player(end, seat);
        let mut guest = Guest::connect_buffered(
            Log::new(Mission::read(SAMPLE.as_bytes()).unwrap()).unwrap(),
            addr.port(),
            (seat - 1) as u8,
        )
        .unwrap();
        assert_eq!(guest.log().boundary(), 0);
        links.push(thread::spawn(move || {
            let mut states = vec![];
            for i in 0..=count {
                assert_eq!(guest.log().boundary(), i as u32);
                if seat == 1 {
                    states.push(snapshots(Source::Emberford(guest.log().game())));
                }
                if i != count {
                    assert_eq!(guest.advance(None).unwrap().players, 3);
                }
            }
            assert!(guest.paused() || guest.log().done());
            let save = guest.log().save();
            assert_eq!(save.verify().unwrap().save(), save);
            let state = guest.log().game().digest();
            link.check("closed");
            link.finish();
            (save, state, states)
        }));
    }
    let (b, _, _) = links.pop().unwrap().join().unwrap();
    let (a, state, images) = links.pop().unwrap().join().unwrap();
    assert_eq!(a, b);
    let sha = format!("{:x}", Sha256::digest(serde_json::to_vec(&a).unwrap()));
    (json!({"state":state,"sha256":sha,"cursor":count}), images)
}

// A live clock can commit work between the two builders. Replay the complete
// ordered delivery stream seen by the first builder, including clock advances.
struct Exact {
    map: Camp,
    images: Vec<[Value; 2]>,
}
impl Exact {
    fn new() -> Self {
        let map = Camp::new(camp::Plan::read(camp::SAMPLE.as_bytes()).unwrap().map).unwrap();
        let first = snapshots(Source::Alder(&map, 0));
        Self {
            map,
            images: vec![first],
        }
    }
    fn update(&mut self, client: &Client, answer: Update) {
        for (input, reply) in answer.inputs {
            assert_eq!(self.map.apply(input), reply);
            self.images.push(snapshots(Source::Alder(
                &self.map,
                self.images.len() as u64,
            )));
        }
        assert_eq!(self.images.len() as u64, client.replica().cursor() + 1);
        assert_eq!(&self.map, client.replica().camp());
    }
}
fn order(client: &mut Client, id: u32, task: Task) -> Update {
    let input = Input::Issue(client.replica().camp().next(id, task).unwrap());
    let result = client.submit(input).unwrap();
    assert_eq!(result.outcome, Outcome::Applied);
    result
}
fn settle(cfg: &Config<'_>, end: &str) -> (Value, Vec<[Value; 2]>) {
    let (mut a, a1) = cfg.player(end, 1);
    let mut one = Client::join(a1, Role::Builder(1)).unwrap();
    let mut history = Exact::new();
    assert_eq!(one.replica().cursor(), 0);
    let (mut b, a2) = cfg.player(end, 2);
    let mut two = Client::join(a2, Role::Builder(2)).unwrap();
    let race = cfg.game == "race";
    let moves = if race {
        vec![
            (1, Task::Gather(100)),
            (2, Task::Gather(101)),
            (2, Task::Gather(100)),
            (2, Task::Gather(100)),
            (2, Task::Craft(Item::Board)),
            (2, Task::Craft(Item::Axe)),
            (2, Task::Gather(100)),
            (2, Task::Gather(100)),
            (2, Task::Craft(Item::Board)),
            (2, Task::Craft(Item::Board)),
        ]
    } else {
        (0..32)
            .map(|i| {
                // Finish off the repeated path so even a slow reader needs a
                // new projection to agree with the end of the script.
                let step = if i >= 30 {
                    [0, 1]
                } else {
                    [if i % 4 < 2 { 1 } else { -1 }, 0]
                };
                (i % 2 + 1, Task::Walk(step))
            })
            .collect()
    };
    let t0 = Instant::now();
    for (i, (player, task)) in moves.iter().enumerate() {
        let due = t0 + Duration::from_millis(if race { 150 } else { 110 }) * (i as u32);
        if let Some(left) = due.checked_duration_since(Instant::now()) {
            thread::sleep(left);
        }
        let update = if *player == 1 {
            order(&mut one, 1, *task)
        } else {
            let _ = order(&mut two, 2, *task);
            one.sync().unwrap()
        };
        history.update(&one, update);
    }
    let a2 = two.sync().unwrap();
    let a1 = one.sync().unwrap();
    assert_eq!(a1.race, a2.race);
    if race {
        assert_eq!(a1.race.unwrap().winner, Some(2));
    }
    history.update(&one, a1);
    for i in 0..6 {
        if one.replica().tip() == two.replica().tip() {
            break;
        }
        assert!(i < 5);
        two.sync().unwrap();
        let ans = one.sync().unwrap();
        history.update(&one, ans);
    }
    assert_eq!(one.replica().tip(), two.replica().tip());
    assert!(history.map.ledger().balanced);
    let stamp = json!({
        "state": history.map.digest(), "cursor": one.replica().cursor(),
        "tip": one.replica().tip(), "orders": moves.len(),
        "winner": a2.race.map(|v| v.winner)
    });
    drop(one);
    drop(two);
    a.check("closed");
    b.check("closed");
    a.finish();
    b.finish();
    (stamp, history.images)
}
fn summary(cfg: &Config<'_>, peer: (Process, Value), i: usize, states: &[[Value; 2]]) -> Value {
    let (mut p, first) = peer;
    let mut rows = vec![first];
    let mut v = p.row();
    while v["event"] == "observation" {
        rows.push(v);
        v = p.row();
    }
    assert_eq!(v["event"], "observed");
    p.finish();
    assert_eq!(v["samples"], rows.len());
    assert_eq!(v["ended"], cfg.game == "emberford");
    assert_eq!(v["skipped"], 0);
    assert_eq!(v["full"], cfg.full);
    assert_eq!(v["relayed"], cfg.via);
    assert_eq!(v["budget"], BUDGETS[i]);
    assert_eq!(v["seat"], i + 1);
    if cfg.game != "emberford" {
        assert_eq!(rows.len(), cfg.count);
    }
    let mut bytes = 0;
    let mut full = 0;
    let mut previous = 0;
    let mut totals = (0, 0);
    for row in &rows {
        assert_eq!(row["seat"], i + 1);
        let tx = row["transport"]["sent"].as_u64().unwrap();
        let rx = row["transport"]["received"].as_u64().unwrap();
        assert!(tx > totals.0 && rx > totals.1);
        totals = (tx, rx);
        let index = row["view"]["at"].as_u64().unwrap() as usize;
        assert!(index >= previous);
        previous = index;
        assert_eq!(row["view"], states[index][i]);
        let n = row["sample"]["payload_bytes"].as_u64().unwrap();
        let image = 42 + 22 * states[index][i]["actors"].as_array().unwrap().len();
        assert!(n <= image as u64 && image <= BUDGETS[i]);
        full += image;
        bytes += n;
    }
    let last = &rows.last().unwrap()["view"];
    assert_eq!(last["phase"], states.last().unwrap()[i]["phase"]);
    assert_eq!(last["actors"], states.last().unwrap()[i]["actors"]);
    if cfg.game != "emberford" {
        let changed = |a: &Value, b: &Value| a["actors"] != b["actors"] || a["phase"] != b["phase"];
        let required = states
            .windows(2)
            .rposition(|w| changed(&w[0][i], &w[1][i]))
            .expect("Expected a visible order")
            + 1;
        assert!(
            previous >= required,
            "Observer stopped before the last change"
        );
        assert!(rows.iter().any(|r| changed(&r["view"], &states[0][i])));
    }
    if cfg.full {
        assert_eq!(v["images"], rows.len());
        assert_eq!(v["payload_bytes"], v["full_view_bytes"]);
    }
    assert_eq!(v["payload_bytes"], bytes);
    assert_eq!(v["full_view_bytes"], full);
    assert_eq!(v["transport"], rows.last().unwrap()["transport"]);
    assert_eq!(v["framing_bytes"], 22 * rows.len());
    assert!(
        v["transport"]["received"].as_u64().unwrap()
            >= v["setup"]["received"].as_u64().unwrap() + bytes
    );
    let mut timings = rows
        .iter()
        .skip(1)
        .map(|r| r["elapsed_us"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert!(!timings.is_empty());
    timings.sort_unstable();
    for q in [50, 95, 99] {
        let rank = (timings.len() * q).div_ceil(100) - 1;
        v[format!("p{q}_us")] = json!(timings[rank]);
    }
    v["rows_verified"] = json!(rows.len());
    v["last_visible"] = json!(previous);
    let out = Path::new(cfg.out).join(format!("{}-{}.json", cfg.name, i + 1));
    write(out, &json!({"stats":v,"rows":rows}));
    v
}
fn write(out: impl AsRef<Path>, data: &Value) {
    let mut f = fs::File::create_new(out).unwrap();
    f.write_all(&serde_json::to_vec(data).unwrap()).unwrap()
}
fn main() {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [program, keys, out, name, game, method, addr, mode, n] = &args[..] else {
        panic!("online keyroot out name game direct|relay endpoint full|delta n");
    };
    assert!(matches!(game.as_str(), "emberford" | "alder" | "race"));
    assert!(matches!(mode.as_str(), "delta" | "full"));
    assert!(matches!(method.as_str(), "direct" | "relay"));
    assert!(
        !name.is_empty()
            && name.len() <= 64
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    );
    assert!(Path::new(out).is_dir());
    for suffix in ["", "-1", "-2"] {
        assert!(
            !Path::new(out)
                .join(format!("{name}{suffix}.json"))
                .try_exists()
                .unwrap(),
            "Choose a fresh run name"
        );
    }
    let count = n.parse().unwrap();
    // At 20 Hz allow at least the nominal script duration plus a final poll.
    let range = match game.as_str() {
        "emberford" => 2..=Mission::read(SAMPLE.as_bytes()).unwrap().ticks as usize,
        "alder" => 71..=1200,
        "race" => 29..=1200,
        _ => unreachable!(),
    };
    assert!(range.contains(&count), "Expected a count in {range:?}");
    let cfg = Config {
        program,
        keys,
        out,
        game,
        name,
        via: method == "relay",
        full: mode == "full",
        count,
    };
    let mut info = Process::spawn("info", cfg.exe().arg("info"));
    let about = info.check("capabilities");
    info.finish();
    assert_eq!(about["source"], env!("ACTION_SOURCE"));
    assert_eq!(about["observations"], "TVR1");
    let begin = Instant::now();
    let peers = [cfg.observe(addr, 1), cfg.observe(addr, 2)];
    let start = Instant::now();
    let (exact, states) = if game == "emberford" {
        travel(&cfg, addr)
    } else {
        settle(&cfg, addr)
    };
    let play_ms = start.elapsed().as_millis();
    let stats = peers
        .into_iter()
        .enumerate()
        .map(|(i, peer)| summary(&cfg, peer, i, &states))
        .collect::<Vec<_>>();
    let elapsed = begin.elapsed().as_millis();
    let report = json!({
        "source": about["source"], "name": cfg.name, "controls": exact,
        "elapsed_ms": elapsed, "play_ms": play_ms, "samples": stats,
        "mode": mode, "method": method, "game": cfg.game
    });
    write(
        Path::new(cfg.out).join(format!("{}.json", cfg.name)),
        &report,
    );
    println!("{report}");
}
