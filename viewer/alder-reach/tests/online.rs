#[path = "../src/online.rs"]
mod online;

use anyhow::{Result, ensure};
use online::{Frame, Link};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use taktvale_settlement::{
    Input, Plan, SAMPLE, Task,
    host::{Clock, Outcome, Role, Store, Village, found},
};

struct World(PathBuf);
impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fresh(path: &Path) -> Result<Store> {
    let plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    Ok(found(&plan.map)?.create(path)?)
}

fn host(clock: Clock, f: impl FnOnce(u16) -> Result<()>) -> Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "alder-link-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root)?;
    let dir = World(root);
    online::serve(fresh(&dir.0.join("site"))?, 0, clock, f)
}

fn until(link: &mut Link, check: impl Fn(&Frame) -> bool) -> Result<Frame> {
    let start = Instant::now();
    loop {
        if let Some(frame) = link.poll()?
            && check(&frame)
        {
            return Ok(frame);
        }
        ensure!(
            start.elapsed() < Duration::from_secs(5),
            "No settlement update"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn builders_can_submit_while_watching_a_shared_world() -> Result<()> {
    host(Clock::Live, |port| {
        let (mut first, world, cursor) = Link::start(port, Role::Builder(1))?;
        let (mut second, _, _) = Link::start(port, Role::Builder(2))?;
        let (mut observer, _, _) = Link::start(port, Role::Observer)?;
        assert_eq!(observer.role, Role::Observer);
        assert_eq!(cursor, 0);
        let harvest = Input::Issue(world.next(1, Task::Gather(100)).unwrap());
        let harvest_b = Input::Issue(world.next(2, Task::Gather(101)).unwrap());
        assert!(first.send(harvest_b).is_err());
        assert!(first.send(Input::Advance(60)).is_err());
        assert!(observer.send(harvest).is_err());
        assert!(!observer.busy());
        second.send(harvest_b)?;
        assert!(second.send(harvest_b).is_err());
        first.send(harvest)?;
        assert!(first.busy());
        let end = second.finish()?;
        assert_eq!(end.camp().players()[1].pack[1], 1);
        let frame = until(&mut first, |f| f.outcome.is_some())?;
        assert_eq!(
            (frame.command, frame.outcome),
            (Some(harvest), Some(Outcome::Applied))
        );
        assert!(!first.busy());
        let shows = |f: &Frame| f.world.as_ref().is_some_and(|(_, cursor)| *cursor >= 4);
        let frame = until(&mut observer, shows)?;
        let (seen, _) = frame.world.unwrap();
        assert_eq!(
            (seen.players()[0].pack[0], seen.players()[1].pack[1]),
            (1, 1)
        );
        assert!(frame.inputs.iter().any(|p| p.0 == harvest));
        let shot = online::observe(port)?;
        assert_eq!(shot.camp().players(), seen.players());
        first.send(harvest)?;
        let retry = until(&mut first, |f| f.outcome.is_some())?;
        assert_eq!(retry.outcome, Some(Outcome::Duplicate));
        let final_world = first.finish()?;
        assert_eq!(final_world.camp().players()[0].pack[0], 1);
        Ok(())
    })
}

#[test]
fn a_guided_tour_can_be_watched_without_taking_a_builders_seat() -> Result<()> {
    host(Clock::Guided, |port| {
        assert!(Link::start(port, Role::Builder(1)).is_err());
        assert!(Link::start(port, Role::Director).is_err());
        let (mut watch, _, cursor) = Link::start(port, Role::Observer)?;
        let state = online::observe(port)?;
        assert_eq!(cursor, state.cursor());
        assert_eq!(watch.finish()?.tip(), state.tip());
        Ok(())
    })
}

#[test]
fn a_lost_host_cannot_silently_switch_to_offline_play() -> Result<()> {
    let mut client = None;
    host(Clock::Live, |port| {
        client = Some(Link::start(port, Role::Builder(2))?);
        Ok(())
    })?;
    let (mut link, world, _) = client.unwrap();
    let start = Instant::now();
    while link.poll().is_ok() {
        ensure!(start.elapsed() < Duration::from_secs(7), "No disconnect");
        thread::sleep(Duration::from_millis(8));
    }
    let harvest = Input::Issue(world.next(2, Task::Gather(101)).unwrap());
    assert!(link.send(harvest).is_err());
    Ok(())
}

#[test]
fn a_player_can_host_and_reopen_after_an_early_window_error() -> Result<()> {
    let root = std::env::temp_dir().join(format!("alder-player-host-{}", std::process::id()));
    fs::create_dir(&root)?;
    let dir = World(root);
    let path = dir.0.join("camp");
    let store = fresh(&path)?;
    let result: Result<()> = online::serve(store, 0, Clock::Live, |port| {
        let (mut player, world, _) = Link::start(port, Role::Builder(1))?;
        let (mut guest, _, _) = Link::start(port, Role::Builder(3))?;
        player.send(Input::Issue(world.next(1, Task::Gather(100)).unwrap()))?;
        guest.send(Input::Issue(world.next(3, Task::Gather(110)).unwrap()))?;
        player.finish()?;
        guest.finish()?;
        anyhow::bail!("Window stopped")
    });
    assert_eq!(result.unwrap_err().to_string(), "Window stopped");
    let store = Store::open(&path)?;
    let tip = store.tip();
    assert_eq!(store.camp().progress()[0].acknowledged, 1);
    assert_eq!(store.camp().progress()[2].acknowledged, 1);
    online::serve(store, 0, Clock::Live, |port| {
        assert_eq!(online::observe(port)?.tip(), tip);
        Ok(())
    })?;
    Ok(())
}
