use super::*;
use std::{env, fs, path::PathBuf};

#[cfg(alder_standalone)]
#[path = "tests/race.rs"]
mod race;

fn fresh() -> Result<Village> {
    let p = starting(&[])?;
    Ok(Village::with_terrain(simulate(&p, 0)?, 0, Mesh::default()))
}
fn choose(g: &mut Village, id: u32) -> Result<()> {
    for _ in 0..g.targets().len() {
        if g.selected().is_some_and(|(n, _)| n == id) {
            return Ok(());
        }
        g.button(Key::KeyQ)?;
    }
    bail!("Missing nearby target {id}")
}

#[test]
fn keyboard_loop_records_gathering_crafting_construction_and_trade() -> Result<()> {
    let mut g = fresh()?;
    g.record = Some(starting(&[])?);
    g.camera.azimuth = 0.;
    for (node, count) in [(100, 9), (101, 7), (102, 1)] {
        choose(&mut g, node)?;
        for _ in 0..count {
            g.button(Key::KeyE)?;
        }
    }
    assert_eq!(g.player().pack, [9, 7, 1, 0, 0]);
    g.button(Key::KeyF)?;
    assert_eq!(g.player().energy, 100);
    for _ in 0..4 {
        g.button(Key::KeyB)?;
    }
    g.button(Key::KeyX)?;
    g.button(Key::KeyV)?;
    g.camera.azimuth = std::f32::consts::PI;
    g.button(Key::KeyG)?;
    g.camera.azimuth = std::f32::consts::PI * 1.5;
    g.button(Key::KeyN)?;
    assert_eq!(g.world.buildings().len(), 3);
    choose(&mut g, 10000)?;
    g.button(Key::Tab)?;
    g.button(Key::KeyT)?;
    assert_eq!(g.world.buildings()[0].stock, [0, 1, 0, 0, 0]);
    g.button(Key::Digit2)?;
    choose(&mut g, 10000)?;
    g.button(Key::KeyR)?;
    assert_eq!(g.player().pack, [0, 1, 0, 0, 0]);
    assert_eq!(g.world.buildings()[0].stock, [0; 5]);
    choose(&mut g, 1)?;
    g.button(Key::KeyT)?;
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
                g.button(Key::KeyE)?;
                g.button(Key::KeyC)?;
                g.button(Key::F3)?;
            }
            let ns = i * 1_000_000_000 / hz - (i - 1) * 1_000_000_000 / hz;
            g.update(Duration::from_nanos(ns))?;
        }
        assert!(g.paused);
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
    g.paused = true;
    for _ in 0..8 {
        g.button(Key::Period)?;
    }
    assert_eq!(g.world, simulate(&p, 8)?);
    g.button(Key::KeyE)?;
    g.button(Key::KeyU)?;
    assert_eq!(g.world, simulate(&p, 8)?);
    g.script = None;
    g.paused = false;
    g.button(Key::KeyU)?;
    assert_eq!(g.player().at, [258, 254]);
    assert!(g.world.pending(1).unwrap().is_empty());
    let mut g = fresh()?;
    let mut tape = starting(&[])?;
    tape.inputs = vec![Input::Advance(1); MAX_ACTIONS - 1];
    g.world = simulate(&tape, tape.inputs.len())?;
    g.record = Some(tape);
    g.count = (MAX_ACTIONS - 1) as u64;
    let before = g.world.clone();
    g.button(Key::KeyE)?;
    assert!(g.paused && g.full);
    g.button(Key::KeyP)?;
    assert!(g.paused);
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
    let store = Store::create(&path, g.world.map().clone())?;
    let d = Root(path);
    g.host = Some(host::Host::start(store)?);
    choose(&mut g, 100)?;
    g.button(Key::KeyE)?;
    assert!(g.busy());
    assert_eq!(g.player().pack, [0; 5]);
    assert!(Store::open(&d.0).is_err());
    g.button(Key::KeyE)?;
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
    g.camera.azimuth = 0.;
    g.controls.keys.insert(Key::KeyD);
    for _ in 0..12 {
        g.step()?;
    }
    assert_eq!(g.player().at, [256, 254]);
    g.controls.keys.clear();
    let c = g.world.clone();
    let mut triangles = vec![];
    for mode in [Mode::Colour, Mode::Depth, Mode::Contact] {
        g.frame(mode, g.lens(16. / 9.), true, true, |frame| {
            triangles.push(frame.moving.count() / 3);
            assert_eq!(frame.moving.draws.len(), 64);
            assert_eq!(frame.moving.feet.len(), 4);
            Ok(())
        })?;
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

#[cfg(alder_standalone)]
#[test]
fn local_village_shader_covers_the_generated_materials() -> Result<()> {
    let village = Village::new(simulate(&starting(&[])?, 0)?, 0)?;
    let moving = props::compose(&village, Mode::Colour, true);
    for data in [
        &village.terrain.data,
        village.props.data.as_ref(),
        &moving.data,
    ] {
        for vertex in data.as_chunks::<40>().0 {
            let tag = f32::from_ne_bytes(vertex[36..].try_into().unwrap());
            assert!(!matches!(tag, 40. | 41.), "trail material in the village");
        }
    }
    Ok(())
}

#[test]
fn maximum_lots_fit_the_moving_geometry_allocation() -> Result<()> {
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
    let g = Village::with_terrain(c, 0, Mesh::default());
    let moving = props::compose(&g, Mode::Contact, true);
    assert!(moving.count() * 40 + 4 * 120 * 28000 < 128 * 1024 * 1024);
    for data in [&moving.data, g.props.data.as_ref()] {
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
fn scenery_reuses_the_same_prefix_until_a_harvest() -> Result<()> {
    use std::sync::Arc;
    let mut g = fresh()?;
    let before = g.props.data.clone();
    g.button(Key::KeyJ)?;
    let moving = props::compose(&g, Mode::Colour, true);
    assert!(Arc::ptr_eq(moving.retained.as_ref().unwrap(), &before));
    choose(&mut g, 100)?;
    g.button(Key::KeyE)?;
    assert!(!Arc::ptr_eq(&g.props.data, &before));
    Ok(())
}

#[cfg(alder_standalone)]
#[test]
fn a_network_window_obeys_its_assigned_seat_and_displays_remote_work() -> Result<()> {
    use crate::online::{Link, serve};
    use store::session::{Role, endpoint};
    let path = env::temp_dir().join(format!("taktvale-alder-roles-{}", std::process::id()));
    fs::create_dir(&path)?;
    let d = Root(path);
    let mut player = fresh()?;
    let mut watch = fresh()?;
    let store = Store::create(&d.0.join("world"), player.world.map().clone())?;
    serve(store, endpoint("127.0.0.1:0")?, |addr| {
        let (local, _, _) = Link::start(addr, Role::Builder(1))?;
        player.attach(local);
        watch.attach(Link::start(addr, Role::Observer)?.0);
        player.button(Key::Digit2)?;
        assert_eq!(player.seat, 0);
        watch.button(Key::Digit2)?;
        assert_eq!(watch.seat, 1);
        watch.button(Key::Digit1)?;
        choose(&mut watch, 100)?;
        watch.button(Key::KeyE)?;
        watch.button(Key::KeyU)?;
        player.button(Key::KeyJ)?;
        for _ in 0..65 {
            player.step()?;
        }
        assert!(!watch.busy() && !player.busy());
        choose(&mut player, 100)?;
        player.button(Key::KeyE)?;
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

#[cfg(alder_standalone)]
#[test]
fn gamepad_gathering_commits_once_and_replays_like_the_keyboard() -> Result<()> {
    use std::time::Instant;
    use taktvale_windows::player::pad::{Family, State};
    let mut keyboard = fresh()?;
    choose(&mut keyboard, 100)?;
    keyboard.button(Key::KeyE)?;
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
            for (key, down) in g
                .menu
                .process(Some(family), frame, Instant::now(), false)
                .keys
            {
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

#[cfg(alder_standalone)]
#[test]
fn opening_settings_clears_motion_and_only_translated_commands_commit() -> Result<()> {
    use Key::*;
    let mut g = fresh()?;
    g.controls.keys.insert(KeyW);
    let before = g.world.digest();
    for key in [
        F4, ArrowDown, ArrowDown, ArrowDown, ArrowDown, ArrowDown, ArrowDown, Enter, KeyI, Escape,
    ] {
        assert_eq!(g.translate(key, true), None);
        assert!(g.controls.keys.is_empty());
    }
    assert_eq!(before, g.world.digest());
    assert_eq!(g.translate(KeyI, true), Some(KeyE));
    assert_eq!(g.translate(KeyE, true), Some(KeyI));
    assert_eq!(g.translate(F4, true), None);
    assert_eq!(g.translate(F4, false), None);
    assert_eq!(g.translate(F4, true), None);
    assert_eq!(g.translate(KeyW, true), Some(KeyW));
    g.controls.keys.insert(KeyW);
    assert_eq!(g.translate(F4, false), None);
    assert!(g.controls.keys.remove(&KeyW));
    choose(&mut g, 100)?;
    g.record = Some(starting(&[])?);
    let command = g.translate(KeyI, true).unwrap();
    g.button(command)?;
    assert_eq!(g.count, 2);
    let plan = g.record.as_ref().unwrap();
    assert!(matches!(plan.inputs.as_slice(),
        [Input::Issue(r),Input::Ack(k)] if r.task==Task::Gather(100) && *k==r.id));
    assert_eq!(simulate(plan, 2)?, g.world);
    assert_ne!(g.world.digest(), before);
    Ok(())
}

#[cfg(alder_standalone)]
#[test]
#[ignore = "requires fonts for all ten languages"]
fn localized_hud_fonts() {
    crate::player_services::Menu::check_hud_fonts(&[include_str!("strings.tsv")]);
}

#[cfg(alder_standalone)]
#[test]
#[ignore = "requires hardware D3D12 and fonts for all ten languages"]
fn localized_dialogue_readback() -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut g = Village::new(simulate(&starting(&[])?, 0)?, 0)?;
    let state = g.world.digest();
    let capture = env::var_os("TAKTVALE_DIALOGUE_IMAGES");
    let size = [1280, 800];
    let gpu = Gpu::start(None, &g.terrain, size, g.opening.take())?.0;
    let lens = g.lens(gpu.aspect());
    let mut seen = std::collections::HashSet::new();
    for language in taktvale_windows::player::Language::ALL {
        let pages = g.menu.open_test_notes(language, size, 115);
        for page in 1..=pages {
            let screen = g.frame_at(Mode::Colour, lens, true, true, size, |f| gpu.pixels(f))?;
            assert!(seen.insert(Sha256::digest(&screen)), "{language:?} {page}");
            if let Some(dir) = &capture {
                let file = format!("alder-{}-{page}.png", language.tag());
                crate::capture::png_at(&PathBuf::from(dir).join(file), &screen, size)?;
            }
            assert!(g.translate(Key::PageDown, true).is_none());
            assert_eq!(state, g.world.digest());
        }
        g.menu.close_test_notes();
    }
    println!("Captured {} dialogue pages", seen.len());
    gpu.finish()?;
    Ok(())
}

#[cfg(alder_standalone)]
#[test]
#[ignore = "requires hardware D3D12 and fonts for all ten languages"]
fn localized_hud_readback() -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut g = Village::new(simulate(&starting(&[])?, 0)?, 0)?;
    choose(&mut g, 100)?;
    g.button(Key::KeyE)?;
    let state = g.world.digest();
    let capture = env::var_os("TAKTVALE_HUD_IMAGES");
    let size = [1280, 800];
    let gpu = Gpu::start(None, &g.terrain, size, g.opening.take())?.0;
    let lens = g.lens(gpu.aspect());
    for (page, help) in [("gather", false), ("recipes", true)] {
        g.help = help;
        let mut seen = std::collections::HashSet::new();
        for language in taktvale_windows::player::Language::ALL {
            g.menu.hud_language(language);
            g.menu.test_text_size(130);
            let max = panel::draw(&g, lens, [3840, 2160]).0.len() / 24 * 40;
            assert!(max < 16 << 20, "{language:?} {page} bytes={max}");
            g.menu.test_text_size(100);
            let screen = g.frame_at(Mode::Colour, lens, true, true, size, |f| gpu.pixels(f))?;
            assert!(seen.insert(Sha256::digest(&screen)), "{language:?} {page}");
            if let Some(dir) = &capture {
                let file = format!("alder-{}-{page}.png", language.tag());
                crate::capture::png_at(&PathBuf::from(dir).join(file), &screen, size)?;
            }
            assert_eq!(state, g.world.digest());
        }
    }
    gpu.finish()?;
    Ok(())
}

#[cfg(alder_standalone)]
#[test]
#[ignore = "requires hardware D3D12"]
fn player_settings_readback() -> Result<()> {
    use Key::*;
    let mut g = Village::new(simulate(&starting(&[])?, 0)?, 0)?;
    let state = g.world.digest();
    let capture = env::var_os("TAKTVALE_SETTINGS_IMAGES");
    let size = if capture.is_some() {
        [1280, 800]
    } else {
        [1280, 720]
    };
    let gpu = Gpu::start(None, &g.terrain, size, g.opening.take())?.0;
    let lens = g.lens(gpu.aspect());
    let world = g.frame(Mode::Colour, lens, false, false, |f| gpu.pixels(f))?;
    let depth = g.frame(Mode::Depth, lens, false, false, |f| gpu.pixels(f))?;
    for view in [&world, &depth] {
        let mut levels = [false; 256];
        for pixel in view.as_chunks::<4>().0 {
            levels[usize::from(pixel[1])] = true;
        }
        assert!(levels.iter().filter(|&&used| used).count() > 32);
    }
    let plain = g.frame(Mode::Colour, lens, true, true, |f| gpu.pixels(f))?;
    for key in [F4, ArrowLeft, ArrowUp, Enter, KeyI] {
        assert!(g.translate(key, true).is_none());
    }
    g.hide = true;
    let pixels = g.frame(Mode::Colour, lens, true, true, |f| gpu.pixels(f))?;
    assert_eq!(
        pixels,
        g.frame(Mode::Colour, lens, true, false, |f| gpu.pixels(f))?
    );
    assert!(pixels.iter().zip(&plain).filter(|(a, b)| a != b).count() > 100_000);
    if let Some(dir) = capture {
        let dir = PathBuf::from(dir);
        crate::capture::png_at(&dir.join("alder.png"), &pixels, size)?;
        for language in taktvale_windows::player::Language::ALL {
            let mut captures = Vec::new();
            for (page, options) in [("controls", false), ("options", true)] {
                g.menu.preview(language, options);
                let screen = g.frame(Mode::Colour, lens, true, true, |f| gpu.pixels(f))?;
                assert!(screen != plain && screen != pixels);
                let file = format!("alder-{}-{page}.png", language.tag());
                crate::capture::png_at(&dir.join(file), &screen, size)?;
                captures.push(screen);
            }
            assert!(captures[0] != captures[1]);
        }
    }
    gpu.finish()?;
    assert_eq!(state, g.world.digest());
    Ok(())
}
