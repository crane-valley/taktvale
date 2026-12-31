use super::*;
use std::{env, fs, path::PathBuf};
use taktvale_client::windows::player::Language;

mod race;

pub(crate) fn fresh() -> Result<Village> {
    let p = starting(&[])?;
    Ok(Village::new(simulate(&p, 0)?, 0, Look::default()))
}
fn choose(g: &mut Village, id: u32) -> Result<()> {
    for _ in 0..g.targets().len() {
        if g.selected().is_some_and(|(n, _)| n == id) {
            return Ok(());
        }
        g.button(Key::Q)?;
    }
    bail!("Missing nearby target {id}")
}

#[test]
fn keyboard_loop_records_gathering_crafting_construction_and_trade() -> Result<()> {
    let mut g = fresh()?;
    g.record = Some(starting(&[])?);
    g.desk.camera.azimuth = 0.;
    for (node, count) in [(100, 9), (101, 7), (102, 1)] {
        choose(&mut g, node)?;
        for _ in 0..count {
            g.button(Key::E)?;
        }
    }
    assert_eq!(g.player().pack, [9, 7, 1, 0, 0]);
    g.button(Key::F)?;
    assert_eq!(g.player().energy, 100);
    for _ in 0..4 {
        g.button(Key::B)?;
    }
    g.button(Key::X)?;
    g.button(Key::V)?;
    g.desk.camera.azimuth = std::f32::consts::PI;
    g.button(Key::G)?;
    g.desk.camera.azimuth = std::f32::consts::PI * 1.5;
    g.button(Key::N)?;
    assert_eq!(g.world.buildings().len(), 3);
    choose(&mut g, 10000)?;
    g.button(Key::Tab)?;
    g.button(Key::T)?;
    assert_eq!(g.world.buildings()[0].stock, [0, 1, 0, 0, 0]);
    g.button(Key::Digit2)?;
    choose(&mut g, 10000)?;
    g.button(Key::R)?;
    assert_eq!(g.player().pack, [0, 1, 0, 0, 0]);
    assert_eq!(g.world.buildings()[0].stock, [0; 5]);
    choose(&mut g, 1)?;
    g.button(Key::T)?;
    g.button(Key::Digit1)?;
    assert_eq!(g.player().pack, [0, 1, 0, 0, 1]);
    assert!(g.world.ledger().balanced);
    let plan =
        Plan::read(&serde_json::to_vec(g.record.as_ref().unwrap())?).map_err(anyhow::Error::msg)?;
    assert_eq!(g.count, plan.inputs.len() as u64);
    assert_eq!(simulate(&plan, plan.inputs.len())?, g.world);
    assert!(
        g.world
            .progress()
            .iter()
            .all(|p| p.highest == p.acknowledged)
    );
    Ok(())
}

#[test]
fn demo_steps_follow_the_same_prefix_at_three_frame_rates() -> Result<()> {
    let p = plan(&[])?;
    let done = simulate(&p, 64)?;
    for hz in [30u64, 60, 144] {
        let mut g = fresh()?;
        g.script = Some(p.clone());
        for i in 1..=hz * 33 {
            if i % 39 == 0 {
                g.button(Key::E)?;
                g.button(Key::C)?;
                g.button(Key::F3)?;
            }
            let ns = i * 1_000_000_000 / hz - (i - 1) * 1_000_000_000 / hz;
            g.update(Duration::from_nanos(ns))?;
        }
        assert!(g.desk.paused);
        assert_eq!(g.count, 64);
        assert_eq!(g.world, done);
        g.button(Key::Period)?;
        assert_eq!(g.world, done);
    }
    Ok(())
}

#[test]
fn paused_inspection_and_recording_limits_do_not_apply_hidden_inputs() -> Result<()> {
    let mut g = fresh()?;
    let p = plan(&[])?;
    g.script = Some(p.clone());
    g.desk.paused = true;
    for _ in 0..8 {
        g.button(Key::Period)?;
    }
    assert_eq!(g.world, simulate(&p, 8)?);
    g.button(Key::E)?;
    g.button(Key::U)?;
    assert_eq!(g.world, simulate(&p, 8)?);
    g.script = None;
    g.desk.paused = false;
    g.button(Key::U)?;
    assert_eq!(g.player().at, [258, 254]);
    assert!(g.world.pending(1).unwrap().is_empty());
    let mut g = fresh()?;
    let mut tape = starting(&[])?;
    tape.inputs = vec![Input::Advance(1); MAX_ACTIONS - 1];
    g.world = simulate(&tape, tape.inputs.len())?;
    g.record = Some(tape);
    g.count = (MAX_ACTIONS - 1) as u64;
    let before = g.world.clone();
    g.button(Key::E)?;
    assert!(g.desk.paused && g.full);
    g.button(Key::P)?;
    assert!(g.desk.paused);
    assert_eq!(g.world, before);
    assert_eq!(g.record.unwrap().inputs.len(), MAX_ACTIONS - 1);
    Ok(())
}

struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn closing_an_active_host_waits_for_the_accepted_operation() -> Result<()> {
    let path = env::temp_dir().join(format!(
        "taktvale-alder-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    let mut g = fresh()?;
    let store = found(g.world.map())?.create(&path)?;
    let d = Root(path);
    g.host = Some(host::Host::start(store)?);
    choose(&mut g, 100)?;
    g.button(Key::E)?;
    assert!(g.busy());
    assert_eq!(g.player().pack, [0; 5]);
    assert!(Store::open(&d.0).is_err());
    g.button(Key::E)?;
    let result = g.host.as_mut().unwrap().finish()?.unwrap();
    g.accept(result);
    assert_eq!(g.count, 2);
    let s = Store::open(&d.0)?;
    assert_eq!(s.camp(), &g.world);
    assert_eq!(g.player().pack, [1, 0, 0, 0, 0]);
    assert_eq!(s.camp().progress()[0].acknowledged, 1);
    Ok(())
}

#[test]
fn markers_and_region_boundaries_follow_the_ledger_without_editing_it() -> Result<()> {
    let mut g = fresh()?;
    g.desk.camera.azimuth = 0.;
    g.desk.controls.keys.set(Key::D, true);
    for _ in 0..12 {
        g.step()?;
    }
    assert_eq!(g.player().at, [256, 254]);
    g.desk.controls.keys = Default::default();
    let c = g.world.clone();
    let mut triangles = vec![];
    for mode in [Mode::Colour, Mode::Depth, Mode::Contact] {
        g.frame(mode, g.lens(16. / 9.), true, true, |frame| {
            triangles.push(frame.moving.count() / 3);
            assert_eq!(frame.moving.draws.len(), 64);
            assert_eq!(frame.moving.feet.len(), 4)
        });
    }
    assert!(triangles[2] > triangles[0]);
    assert_eq!(g.world, c);
    for i in [0u16, 255, 256, 511] {
        let p = alder::position([i, i]);
        assert_eq!([p.0, p.2], [(f32::from(i) - 256.) * 0.25; 2]);
        assert!(p.1.is_finite());
    }
    Ok(())
}
#[test]
fn four_builders_share_the_fair_and_finish_with_empty_outboxes() -> Result<()> {
    let p = plan(&["--fair".into()])?;
    assert_eq!(p.inputs.len(), 155);
    let mut c = simulate(&p, 0)?;
    let mut commits = 0;
    for input in p.inputs {
        let reply = c.apply(input);
        commits += reply.receipts.len();
        assert!(
            reply
                .receipts
                .iter()
                .all(|r| !matches!(r.effect, Effect::Refused(_)))
        );
        assert!(c.ledger().balanced);
    }
    assert_eq!(commits, 75);
    assert!(
        c.progress()
            .iter()
            .all(|p| p.highest > 0 && p.highest == p.acknowledged)
    );
    assert_eq!(c.buildings().len(), 7);
    assert_eq!(
        c.digest(),
        "47c09e233651618d56ea80f2e8d4da27570711e620eb89636bcc8f3b5d6a4bd3"
    );
    Ok(())
}

#[test]
fn local_village_shader_covers_the_generated_materials() -> Result<()> {
    let village = fresh()?;
    let moving = props::compose(&village, Mode::Colour, true);
    let land = Village::land(false);
    let patches = land.patches.iter().map(|p| &p.data);
    for data in patches.chain([&land.mesh.data, &village.props.page.data, &moving.data]) {
        for vertex in data.as_chunks::<40>().0 {
            let tag = f32::from_ne_bytes(vertex[36..].try_into().unwrap());
            let known = !matches!(tag, 25. | 27. | 40. ..43.);
            assert!(known, "the village shader has no material {tag}");
        }
    }
    Ok(())
}

#[test]
fn every_lot_can_be_built_and_drawn() -> Result<()> {
    let mut p = starting(&[])?;
    p.map.sources.clear();
    p.map.spawn[0] = [24, 24];
    for k in 0..96u32 {
        p.map.sources.push(Source {
            id: 100 + k,
            at: [19 + (k % 11) as u16, 19 + (k / 11) as u16],
            item: Item::Fruit,
            capacity: 32,
            period: 1,
        });
    }
    p.map.recipes.cabin = [0, 0, 1, 0, 0];
    let mut c = simulate(&p, 0)?;
    let sites: Vec<_> = (16..=32)
        .flat_map(|x| (16..=32).map(move |z| [x, z]))
        .filter(|at| near(*at, [24, 24]) && !c.nodes().iter().any(|n| n.source.at == *at))
        .take(MAX_BUILDINGS)
        .collect();
    assert_eq!(sites.len(), MAX_BUILDINGS);
    for at in sites {
        for task in [
            Task::Gather(100),
            Task::Build {
                kind: Structure::Cabin,
                at,
            },
        ] {
            let input = c.next(1, task).unwrap();
            let result = c.apply(Input::Issue(input));
            assert!(!matches!(result.receipts[0].effect, Effect::Refused(_)));
        }
        c.apply(Input::Advance(1));
    }
    let g = Village::new(c, 0, Look::default());
    let moving = props::compose(&g, Mode::Contact, true);
    assert!(moving.count() as usize > MAX_BUILDINGS);
    for data in [&moving.data, &g.props.page.data] {
        assert!(
            data.as_chunks::<4>()
                .0
                .iter()
                .all(|v| f32::from_ne_bytes(*v).is_finite())
        );
    }
    Ok(())
}

#[test]
fn scenery_stays_the_same_until_a_harvest() -> Result<()> {
    use std::sync::Arc;
    let mut g = fresh()?;
    let before = g.props.page.clone();
    g.button(Key::J)?;
    assert!(Arc::ptr_eq(&g.props.page, &before));
    choose(&mut g, 100)?;
    g.button(Key::E)?;
    assert!(!Arc::ptr_eq(&g.props.page, &before));
    Ok(())
}

#[test]
fn a_network_window_obeys_its_assigned_seat_and_displays_remote_work() -> Result<()> {
    use crate::online::{Link, serve};
    use taktvale_settlement::host::Clock;
    let path = env::temp_dir().join(format!("taktvale-alder-roles-{}", std::process::id()));
    fs::create_dir(&path)?;
    let d = Root(path);
    let mut player = fresh()?;
    let mut watch = fresh()?;
    let store = found(player.world.map())?.create(&d.0.join("world"))?;
    serve(store, 0, Clock::Live, |port| {
        let (local, _, _) = Link::start(port, Role::Builder(1))?;
        player.attach(local);
        watch.attach(Link::start(port, Role::Observer)?.0);
        player.button(Key::Digit2)?;
        assert_eq!(player.seat, 0);
        watch.button(Key::Digit2)?;
        assert_eq!(watch.seat, 1);
        watch.button(Key::Digit1)?;
        choose(&mut watch, 100)?;
        watch.button(Key::E)?;
        watch.button(Key::U)?;
        player.button(Key::J)?;
        for _ in 0..65 {
            player.step()?;
        }
        assert!(!watch.busy() && !player.busy());
        choose(&mut player, 100)?;
        player.button(Key::E)?;
        assert!(player.busy());
        assert_eq!(player.player().pack[0], 0);
        let start = std::time::Instant::now();
        while player.busy() || watch.player().pack[0] == 0 {
            player.update(Duration::ZERO)?;
            watch.update(Duration::ZERO)?;
            ensure!(
                start.elapsed() < Duration::from_secs(5),
                "Builder did not converge"
            );
            std::thread::sleep(Duration::from_millis(4));
        }
        assert_eq!(player.player().pack[0], 1);
        assert_eq!(watch.player().pack[0], 1);
        assert_eq!(watch.world.progress()[0].acknowledged, 1);
        assert!(watch.poses[0].work > 0);
        player.link.take().unwrap().finish()?;
        watch.link.take().unwrap().finish()?;
        Ok(())
    })?;
    let store = Store::open(&d.0.join("world"))?;
    assert_eq!(store.camp().players()[0].pack[0], 1);
    Ok(())
}

#[test]
fn gamepad_gathering_commits_once_and_replays_like_the_keyboard() -> Result<()> {
    use taktvale_client::windows::player::pad::{Family, State};
    let mut keyboard = fresh()?;
    choose(&mut keyboard, 100)?;
    keyboard.button(Key::E)?;
    for family in [Family::Xbox, Family::DualSense] {
        let mut g = fresh()?;
        g.record = Some(starting(&[])?);
        choose(&mut g, 100)?;
        for held in [false, true, true, false] {
            let frame = match family {
                Family::Xbox => State::xinput(if held { 0x1000 } else { 0 }, [0; 2], [0; 4]),
                Family::DualSense => {
                    let mut usb = [0; 64];
                    usb[..9].copy_from_slice(&[
                        1,
                        128,
                        128,
                        128,
                        128,
                        0,
                        0,
                        0,
                        if held { 0x28 } else { 8 },
                    ]);
                    State::dualsense(&usb).unwrap()
                }
            };
            for (key, down) in g.desk.menu.process(Some(family), frame).keys {
                if down {
                    g.button(key)?;
                }
            }
        }
        assert_eq!(g.count, 2);
        assert_eq!(g.world, keyboard.world);
        assert_eq!(simulate(g.record.as_ref().unwrap(), 2)?, keyboard.world);
    }
    Ok(())
}

#[test]
fn opening_settings_clears_motion_and_only_translated_commands_commit() -> Result<()> {
    let mut g = fresh()?;
    g.desk.controls.keys.set(Key::W, true);
    let before = g.world.digest();
    for key in [
        Key::F4,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::Enter,
        Key::I,
        Key::Escape,
    ] {
        assert_eq!(g.translate(key, true), None);
        assert!(g.desk.controls.keys.is_empty());
    }
    assert_eq!(before, g.world.digest());
    assert_eq!(g.translate(Key::I, true), Some(Key::E));
    assert_eq!(g.translate(Key::E, true), Some(Key::I));
    assert_eq!(g.translate(Key::F4, true), None);
    assert_eq!(g.translate(Key::F4, false), None);
    assert_eq!(g.translate(Key::F4, true), None);
    assert_eq!(g.translate(Key::W, true), Some(Key::W));
    g.desk.controls.keys.set(Key::W, true);
    assert_eq!(g.translate(Key::F4, false), None);
    assert!(g.desk.controls.keys.has(Key::W));
    g.desk.controls.keys.set(Key::W, false);
    choose(&mut g, 100)?;
    g.record = Some(starting(&[])?);
    let command = g.translate(Key::I, true).unwrap();
    g.button(command)?;
    assert_eq!(g.count, 2);
    let plan = g.record.as_ref().unwrap();
    assert!(matches!(plan.inputs.as_slice(),
        [Input::Issue(r),Input::Ack(k)] if r.task==Task::Gather(100) && *k==r.id));
    assert_eq!(simulate(plan, 2)?, g.world);
    assert_ne!(g.world.digest(), before);
    Ok(())
}

fn press(g: &mut Village, keys: &[Key]) {
    for &key in keys {
        assert!(g.translate(key, true).is_none())
    }
}

fn speak(g: &mut Village, language: Language) {
    while g.desk.menu.language() != language {
        press(g, &[Key::ArrowRight])
    }
}

#[test]
#[ignore = "requires fonts for all ten languages"]
fn localized_hud_fonts() {
    use taktvale_client::windows::player::text;
    for row in include_str!("strings.tsv").lines().skip(1) {
        let mut cells = row.split('\t');
        let id = cells.next().unwrap();
        for (language, label) in Language::ALL.into_iter().zip(cells) {
            assert!(
                text::label(language, label, 24).is_some_and(|m| !m.runs.is_empty()),
                "Missing glyph for {id} in {language:?}: {label}"
            );
        }
    }
}

#[test]
#[ignore = "requires hardware D3D12 and fonts for all ten languages"]
fn localized_dialogue_readback() -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut g = fresh()?;
    let state = g.world.digest();
    let capture = env::var_os("TAKTVALE_DIALOGUE_IMAGES");
    let size = [1280, 800];
    let mut easel = Easel::new(&Village::land(false), size, g.desk.look)?;
    let lens = g.lens(size[0] as f32 / size[1] as f32);
    let mut seen = std::collections::HashSet::new();
    for language in Language::ALL {
        press(&mut g, &[Key::F4, Key::Tab]);
        speak(&mut g, language);
        press(&mut g, &[Key::Tab, Key::F1]);
        for page in 1.. {
            let screen = g.frame_at(Mode::Colour, lens, true, true, size, |f| easel.pixels(f))?;
            if !seen.insert(Sha256::digest(&screen)) {
                assert!(page > 2, "{language:?}");
                break;
            }
            if let Some(dir) = &capture {
                let file = format!("alder-{}-{page}.png", language.tag());
                crate::capture::png_at(&PathBuf::from(dir).join(file), &screen, size)?;
            }
            press(&mut g, &[Key::PageDown]);
            assert_eq!(state, g.world.digest());
        }
        press(&mut g, &[Key::F4]);
    }
    println!("Captured {} dialogue pages", seen.len());
    easel.finish()?;
    Ok(())
}

#[test]
#[ignore = "requires hardware D3D12 and fonts for all ten languages"]
fn localized_hud_readback() -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut g = fresh()?;
    choose(&mut g, 100)?;
    g.button(Key::E)?;
    let state = g.world.digest();
    let capture = env::var_os("TAKTVALE_HUD_IMAGES");
    let size = [1280, 800];
    let mut easel = Easel::new(&Village::land(false), size, g.desk.look)?;
    let lens = g.lens(size[0] as f32 / size[1] as f32);
    press(&mut g, &[Key::F4, Key::Tab, Key::F4]);
    for (page, help) in [("gather", false), ("recipes", true)] {
        g.help = help;
        let mut seen = std::collections::HashSet::new();
        for language in Language::ALL {
            press(&mut g, &[Key::F4]);
            speak(&mut g, language);
            press(&mut g, &[Key::ArrowDown; 4]);
            press(&mut g, &[Key::ArrowLeft, Key::F4]);
            let max = panel::draw(&g, lens, [3840, 2160]).0.len();
            assert!(max < 16 << 20, "{language:?} {page} bytes={max}");
            press(&mut g, &[Key::F4, Key::ArrowRight]);
            press(&mut g, &[Key::ArrowUp; 4]);
            press(&mut g, &[Key::F4]);
            let screen = g.frame_at(Mode::Colour, lens, true, true, size, |f| easel.pixels(f))?;
            assert!(seen.insert(Sha256::digest(&screen)), "{language:?} {page}");
            if let Some(dir) = &capture {
                let file = format!("alder-{}-{page}.png", language.tag());
                crate::capture::png_at(&PathBuf::from(dir).join(file), &screen, size)?;
            }
            assert_eq!(state, g.world.digest());
        }
    }
    easel.finish()?;
    Ok(())
}

#[test]
#[ignore = "requires hardware D3D12"]
fn a_used_renderer_draws_like_a_fresh_one() -> Result<()> {
    let plan = plan(&["--fair".into()])?;
    let size = [640, 360];
    let look = Look {
        light: 1,
        ..Look::default()
    };
    let mut used = Easel::new(&Village::land(false), size, look)?;
    let picture = |inputs, easel: &mut Easel| {
        let g = Village::replay(&plan, inputs, look)?;
        let lens = g.lens(size[0] as f32 / size[1] as f32);
        g.frame(Mode::Colour, lens, false, false, |f| easel.pixels(f))
    };
    for inputs in [56, 59, 100, 155] {
        let fresh = picture(inputs, &mut Easel::new(&Village::land(false), size, look)?)?;
        assert!(picture(inputs, &mut used)? == fresh, "{inputs}");
    }
    Ok(())
}

#[test]
#[ignore = "requires hardware D3D12"]
fn player_settings_readback() -> Result<()> {
    let mut g = fresh()?;
    let state = g.world.digest();
    let capture = env::var_os("TAKTVALE_SETTINGS_IMAGES");
    let size = if capture.is_some() {
        [1280, 800]
    } else {
        [1280, 720]
    };
    let mut easel = Easel::new(&Village::land(false), size, g.desk.look)?;
    let lens = g.lens(size[0] as f32 / size[1] as f32);
    let world = g.frame(Mode::Colour, lens, false, false, |f| easel.pixels(f))?;
    let depth = g.frame(Mode::Depth, lens, false, false, |f| easel.pixels(f))?;
    for view in [&world, &depth] {
        let mut levels = [false; 256];
        for pixel in view.as_chunks::<4>().0 {
            levels[usize::from(pixel[1])] = true;
        }
        assert!(levels.iter().filter(|&&used| used).count() > 32);
    }
    let plain = g.frame(Mode::Colour, lens, true, true, |f| easel.pixels(f))?;
    for key in [Key::F4, Key::ArrowLeft, Key::ArrowUp, Key::Enter, Key::I] {
        assert!(g.translate(key, true).is_none());
    }
    g.desk.hide = true;
    let pixels = g.frame(Mode::Colour, lens, true, true, |f| easel.pixels(f))?;
    assert_eq!(
        pixels,
        g.frame(Mode::Colour, lens, true, false, |f| easel.pixels(f))?
    );
    assert!(pixels.iter().zip(&plain).filter(|(a, b)| a != b).count() > 100_000);
    if let Some(dir) = capture {
        let dir = PathBuf::from(dir);
        crate::capture::png_at(&dir.join("alder.png"), &pixels, size)?;
        press(&mut g, &[Key::Tab]);
        for language in Language::ALL {
            speak(&mut g, language);
            let mut captures = Vec::new();
            for page in ["controls", "options"] {
                press(&mut g, &[Key::Tab]);
                let screen = g.frame(Mode::Colour, lens, true, true, |f| easel.pixels(f))?;
                assert!(screen != plain && screen != pixels);
                let file = format!("alder-{}-{page}.png", language.tag());
                crate::capture::png_at(&dir.join(file), &screen, size)?;
                captures.push(screen);
            }
            assert!(captures[0] != captures[1]);
        }
    }
    easel.finish()?;
    assert_eq!(state, g.world.digest());
    Ok(())
}
