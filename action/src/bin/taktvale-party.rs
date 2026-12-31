#[path = "party/campaign.rs"]
mod campaign;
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
    process::ExitCode,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn write_new(path: &Path, data: &Value) -> io::Result<()> {
    let mut f = File::create_new(path)?;
    writeln!(f, "{data}")?;
    f.sync_all()
}

fn observe(args: &[String]) -> Result<Value> {
    use taktvale_host::replication::{Subscriber, Subscription};
    let [game, port, seat, bytes, count] = args else {
        return Err("Expected observe emberford|alder PORT SEAT BYTES SAMPLES".into());
    };
    let scope = match game.as_str() {
        "emberford" => &taktvale_expedition::host::SCOPE,
        "alder" => &taktvale_settlement::host::SCOPE,
        _ => return Err("Unknown observation game".into()),
    };
    let count: u32 = count.parse()?;
    if !(1..=36_000).contains(&count) {
        return Err("Expected 1 to 36000 observation samples".into());
    }
    let seat = seat.parse()?;
    let sub = Subscription::new(scope, seat, bytes.parse()?)?;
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
        [op,rest @ ..] if op=="route"=>route::run(rest),
        [op,rest @ ..] if op=="wilds"=>wilds::run(rest),
        _=>Err("Expected frontier OPERATION, route PLAN STAGE [save SLICES NEW_FILE | resume FILE], wilds PLAN OPERATION, observe emberford|alder PORT SEAT BYTES SAMPLES or campaign help".into())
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
            if args
                .first()
                .is_some_and(|op| matches!(op.as_str(), "route" | "wilds" | "campaign"))
                || matches!(args.as_slice(), [group, op, ..] if group == "frontier" && op == "regions") =>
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
