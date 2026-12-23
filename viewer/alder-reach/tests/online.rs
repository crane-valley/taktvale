//! Exercise the player's socket worker without a window or a graphics device.
#[path = "../src/online.rs"]
mod online;

use anyhow::{Result, ensure};
use online::{Frame, Link};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};
use taktvale_action::camp::{
    Input, Plan, SAMPLE, Task,
    store::{
        Store,
        session::{Clock, Outcome, Role, Server, endpoint},
    },
};

struct World(PathBuf);
impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
struct Stop<'a>(&'a AtomicBool);
impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

fn host(clock: Clock, f: impl FnOnce(&str) -> Result<()>) -> Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "alder-link-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root)?;
    let dir = World(root);
    let store = Store::create(
        &dir.0.join("site"),
        Plan::read(SAMPLE.as_bytes()).unwrap().map,
    )?;
    let mut host = Server::bind(store, endpoint("127.0.0.1:0")?, clock)?;
    let addr = host.local_addr()?.to_string();
    let stop = AtomicBool::new(false);
    thread::scope(|scope| -> Result<()> {
        let handle = scope.spawn(|| host.run(|| stop.load(Ordering::Acquire)));
        let guard = Stop(&stop);
        let result = f(&addr);
        drop(guard);
        handle.join().unwrap()?;
        result
    })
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
    host(Clock::Live, |addr| {
        let (mut first, world, cursor) = Link::start(addr, Role::Builder(1))?;
        let (mut second, _, _) = Link::start(addr, Role::Builder(2))?;
        let (mut observer, _, _) = Link::start(addr, Role::Observer)?;
        assert_eq!(observer.role, Role::Observer);
        assert_eq!(cursor, 0);
        let harvest = Input::Issue(world.next(1, Task::Gather(100)).unwrap());
        let harvest_b = Input::Issue(world.next(2, Task::Gather(101)).unwrap());
        assert!(first.send(harvest_b).is_err());
        assert!(first.send(Input::Advance(60)).is_err());
        assert!(observer.send(harvest).is_err());
        assert!(!observer.busy());
        // Queue a poll first, then close one window with both replies outstanding.
        thread::sleep(Duration::from_millis(110));
        assert!(second.poll()?.is_none());
        second.send(harvest_b)?;
        assert!(second.send(harvest_b).is_err());
        first.send(harvest)?;
        assert!(first.busy());
        let end = second.finish()?;
        assert_eq!(end.camp().players()[1].pack[1], 1);
        let frame = until(&mut first, |f| f.command == Some(harvest))?;
        assert_eq!(frame.update.outcome, Outcome::Applied);
        assert!(!first.busy());
        let frame = until(&mut observer, |f| f.cursor >= 4 && f.world.is_some())?;
        let seen = frame.world.unwrap();
        assert_eq!(
            (seen.players()[0].pack[0], seen.players()[1].pack[1]),
            (1, 1)
        );
        assert!(frame.update.inputs.iter().any(|p| p.0 == harvest));
        let shot = online::observe(addr)?;
        assert_eq!(shot.camp().players(), seen.players());
        first.send(harvest)?;
        let retry = until(&mut first, |f| f.command.is_some())?;
        assert_eq!(retry.update.outcome, Outcome::Duplicate);
        let final_world = first.finish()?;
        assert_eq!(final_world.camp().players()[0].pack[0], 1);
        Ok(())
    })
}

#[test]
fn a_guided_tour_can_be_watched_without_taking_a_builders_seat() -> Result<()> {
    host(Clock::Guided, |addr| {
        assert!(Link::start(addr, Role::Builder(1)).is_err());
        assert!(Link::start(addr, Role::Director).is_err());
        let (mut watch, _, cursor) = Link::start(addr, Role::Observer)?;
        let state = online::observe(addr)?;
        assert_eq!(cursor, state.cursor());
        assert_eq!(watch.finish()?.tip(), state.tip());
        Ok(())
    })
}

#[test]
fn a_lost_host_cannot_silently_switch_to_offline_play() -> Result<()> {
    let mut client = None;
    host(Clock::Live, |addr| {
        client = Some(Link::start(addr, Role::Builder(2))?);
        Ok(())
    })?;
    let (mut link, world, _) = client.unwrap();
    link.send(Input::Issue(world.next(2, Task::Gather(101)).unwrap()))?;
    let start = Instant::now();
    while link.poll().is_ok() {
        ensure!(start.elapsed() < Duration::from_secs(7), "No disconnect");
        thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}

#[test]
fn a_player_can_host_and_reopen_after_an_early_window_error() -> Result<()> {
    let root = std::env::temp_dir().join(format!("alder-player-host-{}", std::process::id()));
    fs::create_dir(&root)?;
    let dir = World(root);
    let path = dir.0.join("camp");
    let store = Store::create(&path, Plan::read(SAMPLE.as_bytes()).unwrap().map)?;
    let result: Result<()> = online::serve(store, endpoint("127.0.0.1:0")?, |addr| {
        let (mut player, world, _) = Link::start(addr, Role::Builder(1))?;
        let (mut guest, _, _) = Link::start(addr, Role::Builder(3))?;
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
    online::serve(store, endpoint("127.0.0.1:0")?, |addr| {
        assert_eq!(online::observe(addr)?.tip(), tip);
        Ok(())
    })?;
    Ok(())
}
