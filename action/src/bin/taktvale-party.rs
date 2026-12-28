//! Local co-op harness, dedicated host and recording inspector.
#[path = "party/campaign.rs"]
mod campaign;
#[path = "party/crossing.rs"]
mod crossing;
#[path = "party/frontier.rs"]
mod frontier;
#[path = "party/route.rs"]
mod route;
#[path = "party/wilds.rs"]
mod wilds;
use serde_json::{Value, json};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};
use taktvale_action::{
    hunt::{Hunt, MAX_BYTES, MAX_TICKS, SAMPLE, Script},
    party::{Client, Host, Timeline},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn script(path: &Path) -> Result<Script> {
    let mut bytes = vec![];
    File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(Script::read(&bytes)?)
}

fn source(args: &[String]) -> Result<Timeline> {
    match args {
        [] => Ok(Timeline::new(Script::read(SAMPLE.as_bytes())?)?),
        [flag] if flag == "--soak" => {
            let mut s = Script::read(SAMPLE.as_bytes())?;
            s.ticks = MAX_TICKS;
            s.repeat = true;
            Ok(Timeline::new(s)?)
        }
        [flag, path] if flag == "--scene" => Ok(Timeline::new(script(Path::new(path))?)?),
        [flag, path] if flag == "--resume" => Ok(Timeline::load(Path::new(path))?),
        _ => Err("Expected --scene FILE, --resume FILE or --soak".into()),
    }
}

fn bot(port: u16, slot: u8, timeline: Timeline) -> Result<Value> {
    let mut c = Client::connect(timeline, port, slot)?;
    while !c.timeline().complete() {
        c.advance(None)?;
    }
    Ok(
        json!({"slot":slot,"binding":c.binding(),"trace":c.timeline().digest(),
        "summary":c.timeline().summary(),"traffic":c.traffic()}),
    )
}

#[derive(Default)]
struct Guests(Vec<(u8, Child)>);
impl Guests {
    fn add(&mut self, port: u16, slot: u8, file: &Path) -> Result<()> {
        self.0.push((
            slot,
            Command::new(env::current_exe()?)
                .arg("bot")
                .arg(port.to_string())
                .arg(slot.to_string())
                .arg("--scene")
                .arg(file)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()?,
        ));
        Ok(())
    }
    fn collect(&mut self, t: &Timeline) -> Result<Vec<Value>> {
        let mut verified = Vec::new();
        while let Some((slot, child)) = self.0.pop() {
            let result = child.wait_with_output()?;
            if !result.status.success() {
                return Err(format!("Guest {slot} failed").into());
            }
            let v: Value = serde_json::from_slice(&result.stdout)?;
            if v["slot"] != slot
                || v["trace"] != t.digest()
                || v["summary"] != json!(t.summary())
                || v["traffic"]["receipts"] != 1
            {
                return Err("Guest diverged".into());
            }
            verified.push(v);
        }
        verified.reverse();
        Ok(verified)
    }
}
impl Drop for Guests {
    fn drop(&mut self) {
        for (_, child) in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn period(ticks: u32) -> Duration {
    Duration::from_nanos(u64::from(ticks) * 1_000_000_000 / 60)
}
fn play(h: &mut Host, paced: bool, hosted: bool) -> Result<Value> {
    h.wait_for_players(taktvale_action::party::LOBBY_BUDGET)?;
    let first = h.timeline().boundary();
    let mut times = Vec::with_capacity((h.timeline().hunt().script().ticks - first) as usize);
    let mut missed = 0;
    let epoch = Instant::now();
    while !h.timeline().complete() {
        if paced {
            let wait = period(h.timeline().boundary() - first).saturating_sub(epoch.elapsed());
            thread::sleep(wait);
        }
        let now = Instant::now();
        let local = hosted.then(|| h.timeline().hunt().scripted().commands[0]);
        h.advance(local)?;
        times.push(now.elapsed().as_nanos() as u64);
        if paced && epoch.elapsed() > period(h.timeline().boundary() - first) {
            missed += 1
        }
    }
    if paced {
        thread::sleep(period(h.timeline().boundary() - first).saturating_sub(epoch.elapsed()));
    }
    let elapsed = epoch.elapsed();
    times.sort_unstable();
    let percentile = |p: usize| times[(times.len() * p).div_ceil(100) - 1];
    Ok(
        json!({"paced":paced,"first":first,"ticks":times.len(),"elapsed_ms":elapsed.as_millis(),
        "missed":if paced{Some(missed)}else{None},"p50_ns":percentile(50),"p95_ns":percentile(95),
        "p99_ns":percentile(99),"max_ns":percentile(100)}),
    )
}

fn write_new(path: &Path, data: &Value) -> io::Result<()> {
    let mut f = File::create_new(path)?;
    writeln!(f, "{data}")?;
    f.sync_all()
}

struct Session<'a> {
    hosted: bool,
    lab: bool,
    port: u16,
    seats: u8,
    output: &'a Path,
    paced: bool,
}

fn serve(options: Session<'_>, timeline: Timeline) -> Result<Value> {
    let Session {
        hosted,
        lab,
        port,
        seats,
        output,
        paced,
    } = options;
    if !(2..=4).contains(&seats) || timeline.complete() {
        return Err("Expected 2 through 4 seats and unfinished script".into());
    }
    let mask = ((1_u8 << seats) - 1) & !u8::from(hosted);
    let spec = timeline.hunt().script();
    if spec
        .offline
        .iter()
        .any(|r| mask & (1 << r.slot) != 0 && r.tick + r.ticks >= spec.ticks)
    {
        return Err("Remote seats must return before the final tick".into());
    }
    let mut offline = if lab {
        let mut replay = Timeline::new(spec.clone())?;
        for tick in 0..timeline.boundary() {
            replay.commit(timeline.orders(tick)?)?;
        }
        Some(replay)
    } else {
        None
    };
    let mut authority = Host::bind(timeline, port, mask, lab)?;
    fs::create_dir(output)?;
    let scene = output.join("encounter.json");
    write_new(&scene, &json!(authority.timeline().hunt().script()))?;
    let mut helpers = Guests::default();
    if lab {
        for slot in 0..seats {
            if mask & (1 << slot) != 0 {
                helpers.add(authority.port()?, slot, &scene)?;
            }
        }
    } else {
        eprintln!(
            "Waiting on 127.0.0.1:{} for {seats} invited players",
            authority.port()?
        );
    }
    let timing = play(&mut authority, paced, hosted)?;
    let t = authority.timeline();
    let guests = helpers.collect(t)?;
    let record = output.join("session.tvh");
    t.save(&record)?;
    let replay = Timeline::load(&record)?;
    if replay.digest() != t.digest() || replay.hunt().state() != t.hunt().state() {
        return Err("Recording diverged".into());
    }
    let traffic = authority.traffic();
    if let Some(sim) = &mut offline {
        while !sim.complete() {
            sim.commit(sim.hunt().scripted())?;
        }
        if sim.digest() != t.digest()
            || sim.hunt().state() != t.hunt().state()
            || traffic.receipts != mask.count_ones()
        {
            return Err("Offline or guest comparison failed".into());
        }
    }
    let report = json!({"version":1,
        "build":{"source":env!("ACTION_SOURCE"),"rustc":env!("ACTION_RUSTC"),"target":env!("ACTION_TARGET"),"profile":env!("ACTION_PROFILE")},
        "mode":if hosted{"player"}else{"dedicated"},"lab":lab,"seats":seats,
        "trace":t.digest(),"summary":t.summary(),"timing":timing,"traffic":traffic,"replayed":true,
        "offline_trace":offline.as_ref().map(Timeline::digest),"recording_bytes":record.metadata()?.len(),"guests":guests});
    write_new(&output.join("report.json"), &report)?;
    Ok(report)
}

fn replay(path: &Path, tick: Option<&str>) -> Result<Value> {
    let t = Timeline::load(path)?;
    let mut report = json!({"version":1,"trace":t.digest(),"complete":t.complete(),"summary":t.summary(),"final":t.hunt().state()});
    if let Some(tick) = tick {
        let tick = tick.parse()?;
        let orders = t.orders(tick)?;
        let mut h = Hunt::new(t.hunt().script().clone())?;
        for i in 0..tick {
            h.step(t.orders(i)?)?;
        }
        let before = *h.state();
        let (events, checks) = h.inspect(orders)?;
        report["frame"] = json!({"tick":tick,"orders":orders,"before":before,"after":h.state(),"events":events,"checks":checks});
    }
    Ok(report)
}

fn observe(args: &[String]) -> Result<Value> {
    use taktvale_action::replication::{Game, Subscriber, Subscription};
    let [game, port, seat, bytes, count] = args else {
        return Err("Expected observe emberford|alder PORT SEAT BYTES SAMPLES".into());
    };
    let game = match game.as_str() {
        "emberford" => Game::Emberford,
        "alder" => Game::Alder,
        _ => return Err("Unknown observation game".into()),
    };
    let count: u32 = count.parse()?;
    if !(1..=36_000).contains(&count) {
        return Err("Expected 1 to 36000 observation samples".into());
    }
    let seat = seat.parse()?;
    let sub = Subscription::new(game, seat, bytes.parse()?)?;
    let (mut reader, first) = Subscriber::connect(port.parse()?, sub)?;
    let mut output = io::stdout().lock();
    let mut payload = 0;
    let mut samples = 0;
    let mut ended = false;
    for i in 0..count {
        let sample = if i == 0 { first } else { reader.poll()? };
        payload += sample.payload_bytes;
        let view = sample.update.map(|_| reader.view());
        serde_json::to_writer(&mut output, &json!({"sample":sample, "view":view}))?;
        output.write_all(b"\n")?;
        output.flush()?;
        samples += 1;
        if sample.ended {
            ended = true;
            break;
        }
    }
    Ok(json!({"game":game, "seat":seat, "samples":samples, "ended":ended, "payload_bytes":payload}))
}

fn run(args: &[String]) -> Result<Value> {
    match args{
        [op,rest @ ..] if op=="observe"=>observe(rest),
        [op,rest @ ..] if op=="frontier"=>frontier::run(rest),
        [op,rest @ ..] if op=="campaign"=>campaign::run(rest),
        [op,rest @ ..] if op=="crossing"=>crossing::run(rest),
        [op,rest @ ..] if op=="route"=>route::run(rest),
        [op,rest @ ..] if op=="wilds"=>wilds::run(rest),
        [op,mode,seats,out,tail @ ..] if op=="lab"=>{
            let hosted=match mode.as_str(){"player"=>true,"dedicated"=>false,_=>return Err("Expected player or dedicated".into())};
            let (paced,src)=if tail.first().is_some_and(|s|s=="--paced"){(true,&tail[1..])}else{(false,tail)};
            serve(Session{hosted,lab:true,port:0,seats:seats.parse()?,output:Path::new(out),paced},source(src)?)
        }
        [op,port,seats,out,src @ ..] if op=="serve"=>{
            serve(Session{hosted:false,lab:false,port:port.parse()?,seats:seats.parse()?,output:Path::new(out),paced:true},source(src)?)
        }
        [op,port,slot,src @ ..] if op=="bot"=>bot(port.parse()?,slot.parse()?,source(src)?),
        [op,file,tail @ ..] if op=="replay"&&tail.len()<=1=>replay(Path::new(file),tail.first().map(String::as_str)),
        _=>Err("Expected lab player|dedicated SEATS NEW_DIR [--paced] [SOURCE], serve PORT SEATS NEW_DIR [SOURCE], bot PORT SLOT [SOURCE], replay FILE [TICK], route PLAN STAGE [save SLICES NEW_FILE | resume FILE], crossing PLAN OPERATION, wilds PLAN OPERATION, observe emberford|alder PORT SEAT BYTES SAMPLES or campaign help".into())
    }
}

fn main() -> Result<ExitCode> {
    let args: Vec<_> = env::args().skip(1).collect();
    match run(&args) {
        Ok(result) => {
            println!("{result}");
            Ok(
                if args.first().is_some_and(|a| a == "campaign") && result["ok"] == false {
                    ExitCode::from(3)
                } else {
                    ExitCode::SUCCESS
                },
            )
        }
        Err(e)
            if args.first().is_some_and(|op| {
                matches!(op.as_str(), "route" | "crossing" | "wilds" | "campaign")
            }) || matches!(args.as_slice(), [group, op, ..] if group == "frontier" && op == "regions") =>
        {
            let message = e.to_string().chars().take(1024).collect::<String>();
            println!(
                "{}",
                json!({"version":1,"ok":false,"error":args[0],"message":message})
            );
            Ok(ExitCode::FAILURE)
        }
        Err(e) => Err(e),
    }
}
