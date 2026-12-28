//! Plan and photograph the views delivered to one wildlife observer.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use taktvale_observer::wilds;
use taktvale_observer::wilds::{
    MAX_INPUT, Plan,
    network::record::{self, Recording},
};
use taktvale_view::{actors, math, mesh};
use terrain as land;
#[path = "../../src/expedition/wilds/fauna.rs"]
mod fauna;

mod album;
mod camera;
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
#[path = "../../src/capture_set.rs"]
mod capture_set;
use camera::brief::Brief;
#[path = "../../src/expedition/blade.rs"]
mod grove;
#[cfg(all(windows, target_arch = "x86_64"))]
mod photo;
mod session;
#[cfg(all(windows, target_arch = "x86_64"))]
#[path = "../../src/stage_startup.rs"]
mod startup;
mod terrain;
#[cfg(all(windows, target_arch = "x86_64"))]
mod viewfinder;

fn bytes(path: &str, limit: usize) -> Result<Vec<u8>> {
    read_limited(Path::new(path), limit)
}

fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= limit, "File exceeds {limit} bytes");
    Ok(data)
}

fn create(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn check_capture(args: &[String]) -> Result<()> {
    ensure!(
        (matches!(args, [op, _, _, _] if op == "photo" || op == "shoot")
            || matches!(args, [op, _, _, _, _] if op == "preview"))
            && !args.iter().any(|s| s == "--debug"),
        "Use photo, shoot or preview with a destination and no --debug"
    );
    Ok(())
}

fn run(args: &[String]) -> Result<Value> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let [op, jobs @ ..] = args
        && op == "captures"
    {
        return capture_set::run(jobs, check_capture, run);
    }
    match args {
        [op] if op == "--help" || op == "help" => {
            return Ok(json!({
                "ok":true,"tool":"taktvale-ridgewater","photography":cfg!(all(windows,target_arch="x86_64")),
                "observation":["reference PLAN SLOT START STOP NEW_FILE","inspect FILE","verify FILE","scout FILE TICK"],
                "assignment":["startup frame|present [--late-device] FILE BRIEF [--resume STEPS]","practice FILE BRIEF STEPS [NEW_JOURNAL]","play FILE BRIEF NEW_JOURNAL [--resume STEPS]","preview FILE BRIEF STEPS NEW_PNG"],
                "example_steps":serde_json::from_str::<Value>(include_str!("../examples/field-trip.json"))?,
                "actions":["first","last","next","previous","change",{"seek":84},{"subject":2148008960u64},"track","cycle","back","orbit_left","orbit_right","higher","lower","wider","closer","reset","shutter","undo","restart"],
                "planning":["compose FILE BRIEF","track FILE ID TICKS_CSV","check FILE SCRIPT [BRIEF]"],
                "capture":["shoot FILE BRIEF NEW_DIRECTORY [--debug]","photo FILE SCRIPT NEW_DIRECTORY [--debug]","captures COMMAND --next COMMAND ..."],
                "review":["audit ALBUM [BRIEF]","compare ORIGINAL RETAKE"],
                "brief":serde_json::from_str::<Value>(include_str!("../examples/river-bank.json"))?,
                "kinds":["hart","hare","boar","traveller"],"motions":["rest","walk","flee"],
                "limits":{"actions":session::LIMIT,"shots":[1,8],"radius_m":[1,37],"min_gap_ticks":[1,36000],"optional_brief_fields":["subject"],"optional_shot_fields":["from","through"]}
            }));
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        [op, params @ ..] if op == "startup" => {
            let (probe, rest) = startup::Probe::parse(params)?;
            let [path, brief, flags @ ..] = rest else {
                bail!("Expected FILE BRIEF [--resume STEPS]");
            };
            let film = Recording::read(&bytes(path, record::MAX_BYTES)?)?;
            return viewfinder::startup(session::Trip::start(&film, brief)?, flags, probe);
        }
        [op, dir, rest @ ..] if op == "audit" && rest.len() <= 1 => {
            let brief = rest
                .first()
                .map(|path| Brief::read(&bytes(path, 4096)?))
                .transpose()?;
            return album::audit(Path::new(dir), brief.as_ref());
        }
        [op, left, right] if op == "compare" => {
            return album::compare(Path::new(left), Path::new(right));
        }
        _ => {}
    }
    if let [op, route, slot, start, stop, file] = args
        && op == "reference"
    {
        let plan = Plan::read(&bytes(route, MAX_INPUT)?).map_err(anyhow::Error::msg)?;
        let data = record::reference(plan, slot.parse()?, start.parse()?, stop.parse()?)?;
        let film = Recording::read(&data)?;
        create(Path::new(file), &data)?;
        return Ok(
            json!({"ok":true,"record":film.summary(),"bytes":data.len(),"sha256":digest(&data)}),
        );
    }
    let [op, path, rest @ ..] = args else {
        bail!("Run taktvale-ridgewater --help for camera, viewfinder and replay commands");
    };
    let data = bytes(path, record::MAX_BYTES)?;
    let film = Recording::read(&data)?;
    match (op.as_str(), rest) {
        ("inspect" | "verify", []) => {
            if op == "verify" {
                film.verify()?;
            }
            let ticks = film.views().iter().map(|v| v.tick()).collect::<Vec<_>>();
            Ok(
                json!({"ok":true,"record":film.summary(),"bytes":data.len(),"sha256":digest(&data),
                "verified_against_plan":op=="verify","ticks":ticks}),
            )
        }
        ("practice", [brief, input, args @ ..]) if args.len() <= 1 => {
            let mut trip = session::Trip::start(&film, brief)?;
            trip.replay(&trip.load(input)?)?;
            if let [path] = args {
                trip.save(Path::new(path), &data)?;
            }
            trip.report()
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        ("play", [brief, journal, flags @ ..]) => {
            let trip = session::Trip::start(&film, brief)?;
            viewfinder::play(trip, &data, Path::new(journal), flags)
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        ("preview", [brief, input, path]) => {
            let mut trip = session::Trip::start(&film, brief)?;
            trip.replay(&trip.load(input)?)?;
            viewfinder::preview(&trip, Path::new(path))
        }
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        ("play" | "preview", _) => bail!("The viewfinder requires Windows x64 and D3D12"),
        ("scout", [tick]) => camera::scout(&film, tick.parse()?),
        ("track", [id, ticks]) => Ok(serde_json::to_value(camera::track(
            &film,
            id.parse()?,
            ticks,
        )?)?),
        ("compose", [path]) => Ok(serde_json::to_value(
            Brief::read(&bytes(path, 4096)?)?.compose(&film)?,
        )?),
        ("check", [script, rest @ ..]) if rest.len() <= 1 => {
            let shots = camera::Script::read(&film, &bytes(script, 16 * 1024)?)?;
            let mut report = shots.inspect(&film)?;
            if let [path] = rest {
                let brief = Brief::read(&bytes(path, 4096)?)?;
                report["assignment"] =
                    brief.check(&film, &shots, report["frames"].as_array().unwrap())?;
            }
            Ok(report)
        }
        ("shoot", [path, dir, flags @ ..]) if flags.is_empty() || flags == ["--debug"] => {
            let source = bytes(path, 4096)?;
            let brief = Brief::read(&source)?;
            let script = brief.compose(&film)?;
            photograph(
                &film,
                &data,
                &script,
                Path::new(dir),
                !flags.is_empty(),
                Some((&brief, &source)),
            )
        }
        ("photo", [script, dir, flags @ ..]) if flags.is_empty() || flags == ["--debug"] => {
            let script = camera::Script::read(&film, &bytes(script, 16 * 1024)?)?;
            photograph(
                &film,
                &data,
                &script,
                Path::new(dir),
                !flags.is_empty(),
                None,
            )
        }
        _ => bail!("Unknown operation or arguments"),
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
use photo::photograph;

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn photograph(
    _: &Recording,
    _: &[u8],
    _: &camera::Script,
    _: &Path,
    _: bool,
    _: Option<(&Brief, &[u8])>,
) -> Result<Value> {
    bail!("Photography requires Windows x64 and D3D12")
}

#[test]
fn captures_only_open_regular_photography() {
    for (args, ok) in [
        ("photo film script dir", true),
        ("shoot film brief dir", true),
        ("preview film brief steps png", true),
        ("photo film script dir --debug", false),
        ("photo film script --debug", false),
        ("preview film brief steps --debug", false),
        ("play film brief file", false),
        ("startup frame film brief", false),
        ("captures a b c", false),
    ] {
        let args: Vec<_> = args.split_whitespace().map(String::from).collect();
        assert_eq!(check_capture(&args).is_ok(), ok);
    }
}

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match run(&args).context("Ridgewater camera") {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap());
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            println!("{}", json!({"ok":false,"error":format!("{e:#}")}));
            std::process::ExitCode::from(2)
        }
    }
}
