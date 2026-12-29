//! The launcher verifies the complete installation before starting this player.
//! Only the launcher supplies the trusted revision, publisher and content key.
use super::*;
use taktvale_action::crossing::Action;
use taktvale_pack::release::{Catalog, MAX_CATALOG_BYTES, Policy, Protection};
use zeroize::Zeroizing;

const GAME: u64 = 7101;
const GROUP_LIMIT: u64 = 1 << 20;
const _: () = assert!((MAX_BYTES + 2 * taktvale_pack::PAGE) as u64 <= GROUP_LIMIT);
const TARGET: u32 = if cfg!(windows) { 1 } else { 2 };

struct Assets {
    mission: Vec<u8>,
    scene: Scene,
    cue: Vec<i16>,
    revision: u64,
}

fn assets(root: &Path) -> Result<Assets> {
    let mut rev = [0; 8];
    let mut publisher = [0; 32];
    let mut key = Zeroizing::new([0; 32]);
    taktvale_pack::release::read_key_pipe(&mut [&mut rev, &mut publisher, &mut *key])?;
    let revision = u64::from_le_bytes(rev);
    let policy = Policy {
        game: GAME,
        target: TARGET,
        revision,
        protection: Protection::Encrypted,
        publisher,
        mod_publisher: None,
    };
    let bytes = input(root.join("catalog.tvset"), MAX_CATALOG_BYTES)?;
    let catalog = Catalog::open(&bytes, policy)?;
    ensure!(catalog.groups().len() == 3, "Unexpected asset groups");
    let read = |kind: u32, limit: usize| -> Result<Vec<u8>> {
        let group = catalog.group(kind).context("Missing group")?;
        let file = File::open(root.join(group.file_name()))?;
        ensure!(file.metadata()?.len() <= GROUP_LIMIT, "Oversize group");
        let mut pack = catalog.open_group(kind, file, Some(&key))?;
        ensure!(pack.products().len() == 1, "Expected one product");
        let product = pack.products().next().context("Missing product")?;
        ensure!(
            (product.id, product.kind, product.version) == (1, kind, 1)
                && !product.replaceable
                && product.bytes <= limit as u64,
            "Unexpected product"
        );
        let batch = pack.load(&[1], limit + 2 * taktvale_pack::PAGE)?;
        let (_, data) = batch.iter().next().context("Missing data")?;
        Ok(data.to_vec())
    };
    let cue = read(3, 96_000)?;
    ensure!(
        !cue.is_empty() && cue.len().is_multiple_of(2),
        "Invalid mono PCM"
    );
    Ok(Assets {
        mission: read(1, MAX_BYTES)?,
        scene: Scene::read(&read(2, 16384)?)?,
        cue: cue
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(i16::from_le_bytes)
            .collect(),
        revision,
    })
}

// The checkpoint already pins the mission identity. A save is a replay prefix,
// never an alternate source of level data.
pub(super) fn progress(mut take: Value) -> Result<Value> {
    let fields = take.as_object_mut().context("Missing take")?;
    fields.remove("crossing").context("Missing mission")?;
    ensure!(
        fields.len() == 3
            && ["version", "inputs", "checkpoint"]
                .iter()
                .all(|k| fields.contains_key(*k)),
        "Unsupported progress format"
    );
    Ok(take)
}

fn resume(save: &[u8], mission: &[u8]) -> Result<Take> {
    let mut take: Value = serde_json::from_slice(save).context("Invalid progress file")?;
    ensure!(
        take.is_object() && take.get("crossing").is_none() && serde_json::to_vec(&take)? == save,
        "Invalid progress file"
    );
    take["crossing"] = serde_json::from_slice(mission)?;
    Take::read(&serde_json::to_vec(&take)?).context("Progress failed replay validation")
}

fn external(root: &Path, file: &str) -> Result<PathBuf> {
    let path = Path::new(file);
    ensure!(
        path.is_absolute(),
        "Use an absolute path outside the installation"
    );
    let parent = path.parent().context("Missing parent")?.canonicalize()?;
    ensure!(
        !parent.starts_with(root),
        "Keep output outside the installation"
    );
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .context("Missing file name")?;
    ensure!(!name.contains(':'), "Invalid file name");
    Ok(parent.join(name))
}

struct Options {
    mode: Mode,
    save: Option<PathBuf>,
    from: Option<PathBuf>,
    warp: bool,
    sound: bool,
    next: Option<(u8, Action)>,
}

impl Options {
    fn read(root: &Path, args: &[String]) -> Result<Self> {
        let mut args = args.iter().map(String::as_str);
        let path = |arg: Option<&str>| external(root, arg.context("Missing file")?);
        let command = args.next();
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        ensure!(
            !matches!(command, Some("shot" | "play" | "smoke")),
            "Rendering requires Windows x64"
        );
        let mode = match command {
            Some("advance") => Mode::Probe(args.next().context("Missing tick")?.parse()?),
            Some("shot") => {
                let out = path(args.next())?;
                fresh(&out, "png")?;
                Mode::Shot(0, out)
            }
            Some("play") => Mode::Play,
            Some("smoke") => Mode::Smoke,
            _ => bail!("Expected advance, shot, play or smoke"),
        };
        let mut opt = Self {
            mode,
            save: None,
            from: None,
            warp: false,
            sound: false,
            next: None,
        };
        while let Some(flag) = args.next() {
            match flag {
                "--resume" if opt.from.is_none() => opt.from = Some(path(args.next())?),
                "--save" if opt.save.is_none() && !matches!(opt.mode, Mode::Shot(..)) => {
                    let out = path(args.next())?;
                    fresh(&out, "json")?;
                    opt.save = Some(out);
                }
                "--input" if matches!(opt.mode, Mode::Probe(_)) && opt.next.is_none() => {
                    let seat = args.next().context("Missing seat")?.parse()?;
                    let action = args.next().context("Missing action")?;
                    opt.next = Some((
                        seat,
                        serde_json::from_value(json!(action)).context("Invalid action")?,
                    ));
                }
                "--warp" if !opt.warp && !matches!(opt.mode, Mode::Probe(_)) => opt.warp = true,
                "--sound" if !opt.sound && opt.mode == Mode::Smoke => opt.sound = true,
                _ => bail!("Unsupported player option"),
            }
        }
        Ok(opt)
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn cue(
    samples: Vec<i16>,
    stop: &std::sync::atomic::AtomicBool,
) -> Result<taktvale_windows::sound::Output> {
    use std::{
        sync::OnceLock,
        time::{Duration, Instant},
    };
    use taktvale_windows::sound::Output;
    // XAudio2 can retain a submitted buffer until shutdown. One launch has one cue.
    static CLIP: OnceLock<Vec<i16>> = OnceLock::new();
    let out = Output::start()?;
    let start = Instant::now();
    let wait = |ready: fn(&Output) -> bool| -> Result<()> {
        while !ready(&out) {
            ensure!(
                !stop.load(std::sync::atomic::Ordering::Relaxed)
                    && !out.stopped()
                    && start.elapsed() < Duration::from_secs(5),
                "Audio is unavailable"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(())
    };
    wait(Output::opened)?;
    ensure!(
        out.play(CLIP.get_or_init(|| samples), 12),
        "Audio submission failed"
    );
    wait(|output| output.submitted() == 1)?;
    Ok(out)
}

pub(super) fn run(args: &[String]) -> Result<Value> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let root = exe.parent().context("Missing installation")?;
    let opt = Options::read(root, args)?;
    let assets = assets(root).context("Invalid protected assets or launch data")?;
    let (source, start) = if let Some(path) = opt.from {
        let save = input(path, MAX_TAKE_BYTES)?;
        let take = resume(&save, &assets.mission)?;
        let tick = take.ticks();
        (Source::Recording(Box::new(take)), tick)
    } else {
        (Source::Plan(Box::new(Mission::read(&assets.mission)?)), 0)
    };
    let scene = assets.scene;
    scene.camera.validate_target(source.mission())?;
    let config = Launch {
        scene,
        acting: acting::Acting::default(),
        mode: opt.mode,
        party: None,
        source,
        host: Host::Offline,
        start,
        seat: None,
        save: opt.save,
        resume: true,
        debug: false,
        warp: opt.warp,
        protected: true,
    };
    let mut game = Session::open(&config.source, start, true, Host::Offline)?;
    let land = field::landscape(&config.scene, &game)?;
    let mut result = json!({"ok":true,"revision":assets.revision,"start":start,
        "cue_samples":assets.cue.len(),"world_triangles":land.data.len()/120});
    let report = if let Mode::Probe(stop) = config.mode {
        ensure!((start..=game.end).contains(&stop), "Invalid stop tick");
        if let Some(next) = opt.next {
            ensure!(start < stop, "Input requires a turn");
            game.step(Some(next))?;
        }
        while game.tick() < stop {
            game.step(None)?;
        }
        let view = config.scene.lens(&game, config.scene.size).report();
        result["view_hash"] = json!(
            taktvale_pack::hash(&serde_json::to_vec(&view)?)
                .to_hex()
                .as_str()
        );
        let actors = config.cast(&game, &config.scene, None)?;
        result["actor_triangles"] = json!(actors.triangles());
        result["overlay_triangles"] =
            json!(hud::draw(&game, &config.scene, None, true).data.len() / 120);
        finish_session(&config, &game, game.report())?
    } else {
        #[cfg(not(all(windows, target_arch = "x86_64")))]
        bail!("Rendering requires Windows x64");
        #[cfg(all(windows, target_arch = "x86_64"))]
        {
            let ticket = display::begin(&config, false);
            use std::sync::atomic::{AtomicBool, Ordering};
            let closed = AtomicBool::new(false);
            let (view, sound) = if opt.sound {
                // A required audio probe must succeed before the window can publish a save.
                let output = cue(assets.cue, &closed)?;
                (
                    display::run(&config, game, land, ticket, None)?,
                    Some(Ok(output)),
                )
            } else {
                // Interactive play can show the first frame while the device opens.
                std::thread::scope(|scope| -> Result<_> {
                    let stop = &closed;
                    let pending = (config.mode == Mode::Play).then(|| {
                        std::thread::Builder::new()
                            .spawn_scoped(scope, move || cue(assets.cue, stop))
                    });
                    let view = display::run(&config, game, land, ticket, None);
                    closed.store(true, Ordering::Relaxed);
                    let sound = pending
                        .map(|task| {
                            task.context("Cannot schedule opening cue")?
                                .join()
                                .map_err(|_| anyhow::anyhow!("Opening cue stopped"))
                        })
                        .transpose();
                    Ok((view?, sound?))
                })?
            };
            let submitted = match sound {
                Some(Ok(output)) => output.submitted(),
                Some(Err(_)) => {
                    result["cue_unavailable"] = json!(true);
                    0
                }
                None => 0,
            };
            result["submitted"] = json!(submitted);
            result["frames"] = view["display"]["frames"].clone();
            result["rgba_sha256"] = view["rgba_sha256"].clone();
            view["session"].clone()
        }
    };
    result["tick"] = report["tick"].clone();
    for name in ["input_sha256", "trace_sha256", "success"] {
        result[name] = report["replay"][name].clone();
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(all(windows, target_arch = "x86_64")))]
    #[test]
    fn unsupported_graphics_do_not_inspect_paths() {
        let error = Options::read(Path::new("."), &["shot".to_owned()])
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "Rendering requires Windows x64");
    }

    #[test]
    fn progress_is_bound_to_the_installed_mission() -> Result<()> {
        let mission = SAMPLE.as_bytes();
        let src = Source::Plan(Box::new(Mission::read(mission)?));
        let game = Session::open(&src, 12, true, Host::Offline)?;
        let take = game.take()?;
        ensure!(resume(&serde_json::to_vec(&take)?, mission).is_err());
        let mut unknown = take.clone();
        unknown["scene"] = json!({});
        ensure!(progress(unknown).is_err());
        let saved = serde_json::to_vec(&progress(take)?)?;
        ensure!(resume(&saved, mission)?.ticks() == 12);
        let mut edited: Value = serde_json::from_slice(mission)?;
        edited["world"] = json!(43);
        let changed = serde_json::to_vec(&edited)?;
        Mission::read(&changed)?;
        ensure!(resume(&saved, &changed).is_err());
        ensure!(resume(&saved[..saved.len() - 1], mission).is_err());
        Ok(())
    }
}
