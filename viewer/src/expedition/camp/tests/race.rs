use super::*;
use crate::online::{Link, serve_with_clock};
use std::{thread, time::Instant};
use store::session::{Clock, Race, Role, endpoint};

fn score(game: &Village) -> Race {
    game.link.as_ref().unwrap().race.unwrap()
}

fn wait_for(game: &mut Village, ready: impl Fn(&Village) -> bool) -> Result<()> {
    let start = Instant::now();
    while !ready(game) {
        game.update(Duration::ZERO)?;
        ensure!(
            start.elapsed() < Duration::from_secs(8),
            "Race view did not converge"
        );
        thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

fn play(render: bool) -> Result<()> {
    let path = env::temp_dir().join(format!(
        "taktvale-alder-race-{render}-{}",
        std::process::id()
    ));
    fs::create_dir(&path)?;
    let d = Root(path);
    let mut a = if render {
        Village::new(simulate(&starting(&[])?, 0)?, 0)?
    } else {
        fresh()?
    };
    let mut b = fresh()?;
    let store = Store::create(&d.0.join("world"), a.world.map().clone())?;
    let size = [1280, 720];
    let mut gpu = if render {
        Some(Gpu::start(None, &a.terrain, size, a.opening.take())?.0)
    } else {
        None
    };
    let screen = |game: &Village, name: &str| -> Result<()> {
        if let Some(gpu) = gpu.as_ref() {
            let pixels = game.frame(Mode::Colour, game.lens(16. / 9.), true, true, |f| {
                gpu.pixels(f)
            })?;
            assert_eq!(pixels.len(), 1280 * 720 * 4);
            if let Some(dir) = env::var_os("TAKTVALE_SETTINGS_IMAGES") {
                crate::capture::png_at(&PathBuf::from(dir).join(name), &pixels, size)?;
            }
        }
        Ok(())
    };
    serve_with_clock(store, endpoint("127.0.0.1:0")?, Clock::Race, |addr| {
        a.attach(Link::start(addr, Role::Builder(1))?.0);
        assert!(!score(&a).running());
        choose(&mut a, 100)?;
        a.button(Key::KeyE)?;
        assert!(!a.busy());
        assert_eq!(a.ttl, 0);
        screen(&a, "race-wait.png")?;
        b.attach(Link::start(addr, Role::Builder(2))?.0);
        wait_for(&mut a, |g| score(g).running())?;
        assert!(score(&b).running());
        assert_eq!((a.seat, b.seat), (0, 1));
        for g in [&mut a, &mut b] {
            assert!(g.racing());
            for (id, _) in g.targets() {
                assert!(
                    g.world.nodes().iter().any(|n| n.source.id == id
                        && matches!(n.source.item, Item::Timber | Item::Stone))
                );
            }
            let item = g.item;
            g.button(Key::Tab)?;
            assert_eq!(g.item, item);
        }
        assert_eq!(a.player().pack[0], 0);
        a.button(Key::KeyH)?;
        screen(&a, "race-guide.png")?;
        a.button(Key::KeyH)?;
        for g in [&mut b, &mut a] {
            for node in [100, 100, 101] {
                choose(g, node)?;
                g.button(Key::KeyE)?;
                assert!(g.busy());
                wait_for(g, |g| !g.busy())?;
            }
            for key in [Key::KeyB, Key::KeyX] {
                g.button(key)?;
                wait_for(g, |g| !g.busy())?;
            }
            assert_eq!(score(g).axes[g.seat], 1);
        }
        assert_eq!(score(&a).axes, [1, 1]);
        screen(&a, "race-play.png")?;
        for _ in 0..2 {
            choose(&mut a, 100)?;
            a.button(Key::KeyE)?;
            wait_for(&mut a, |g| !g.busy())?;
            a.button(Key::KeyB)?;
            wait_for(&mut a, |g| !g.busy())?;
        }
        assert_eq!(score(&a).winner, Some(1));
        wait_for(&mut b, |g| score(g).winner.is_some())?;
        assert_eq!(score(&b), score(&a));
        b.button(Key::KeyE)?;
        assert!(!b.busy());
        screen(&a, "race-won.png")?;
        screen(&b, "race-finished.png")?;
        let first = a.link.take().unwrap().finish()?;
        let other = b.link.take().unwrap().finish()?;
        assert_eq!(first.tip(), other.tip());
        Ok(())
    })?;
    if let Some(gpu) = gpu.take() {
        gpu.finish()?;
    }
    let stored = Store::open(&d.0.join("world"))?;
    assert_eq!(Race::standings(stored.camp(), 0).winner, Some(1));
    Ok(())
}

#[test]
fn two_keyboards_reach_the_same_result_and_cannot_continue_after_the_win() -> Result<()> {
    play(false)
}

#[test]
#[ignore = "requires hardware D3D12"]
fn race_readback() -> Result<()> {
    play(true)
}
