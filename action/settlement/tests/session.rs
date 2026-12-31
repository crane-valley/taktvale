#![cfg(feature = "host")]

use std::{
    fs, io,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};
use taktvale_settlement::{
    Input, Key, Plan, Request, SAMPLE, Task,
    brief::{Brief, EXAMPLE},
    host::{Clock, Guest, Host, Outcome, Role, Store, Tour, Village, found},
};

const NEVER: fn() -> bool = || false;

struct World(PathBuf);

impl World {
    fn create(plan: &Plan) -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "taktvale-settlement-session-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        let world = Self(path);
        found(&plan.map)?.create(&world.0.join("world"))?;
        Ok(world)
    }

    fn open(&self) -> io::Result<Store> {
        Store::open(&self.0.join("world"))
    }

    fn run(&self, clock: Clock, act: impl FnOnce(u16) -> io::Result<()> + Send) -> io::Result<()> {
        let mut host = Host::listen(self.open()?, 0, clock)?;
        let port = host.port()?;
        assert!(self.open().is_err());
        thread::scope(|scope| {
            let guests = scope.spawn(move || act(port));
            host.run(|| guests.is_finished())?;
            host.finish()?;
            guests.join().unwrap()
        })
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn join(port: u16, role: Role) -> io::Result<Guest> {
    Guest::join(port, role, &mut None, NEVER)
}

#[test]
fn four_connected_builders_match_local_publication_across_a_restart() -> io::Result<()> {
    let brief = Brief::read(EXAMPLE.as_bytes()).unwrap();
    let plan = &brief.compose().unwrap().plan;
    let live = World::create(plan)?;
    let local = World::create(plan)?;
    let mut start = 0;
    for end in [37, 83] {
        let mut reference = local.open()?;
        reference.run_plan(plan, end)?;
        let expected = &reference;
        live.run(Clock::Guided, |port| {
            let mut watch = join(port, Role::Observer)?;
            let tour = Tour::play(port, plan, end)?;
            let update = watch.request(None)?;
            assert_eq!((tour.first, tour.end), (start as u64, end as u64));
            assert_eq!(tour.tip, expected.tip());
            assert_eq!(tour.state, expected.camp().digest());
            let seen = update.inputs.iter().map(|(input, _)| *input);
            assert!(seen.eq(plan.inputs[start..end].iter().copied()));
            assert_eq!(watch.store().stamp(), expected.stamp());
            assert_eq!(watch.store().plan()?.inputs, plan.inputs[..end]);
            Ok(())
        })?;
        assert_eq!(live.open()?.tip(), reference.tip());
        start = end;
    }
    Ok(())
}

fn order(player: u32, n: u32, task: Task) -> Input {
    Input::Issue(Request {
        id: Key(player, 1, n),
        task,
    })
}

#[test]
fn a_lost_reply_does_not_repeat_a_harvest() -> io::Result<()> {
    let plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    let world = World::create(&plan)?;
    world.run(Clock::Live, |port| {
        let mut one = join(port, Role::Builder(1))?;
        let mut two = join(port, Role::Builder(2))?;
        let mut spectator = join(port, Role::Observer)?;
        assert!(join(port, Role::Builder(1)).is_err());
        assert!(join(port, Role::Director).is_err());
        let a = order(1, 1, Task::Gather(100));
        let b = order(2, 1, Task::Gather(101));
        let mut outcome = |input| one.request(Some(input)).map(|update| update.outcome);
        assert_eq!(outcome(b)?, Outcome::Forbidden);
        assert_eq!(outcome(Input::Advance(60))?, Outcome::Forbidden);
        assert_eq!(outcome(order(1, 3, Task::Eat))?, Outcome::OutOfOrder);
        assert!(spectator.request(Some(a)).is_err());
        one.send(Some(a))?;
        let mut known = one.into_store();
        while two.camp().players()[0].pack[0] == 0 {
            two.poll()?;
        }
        assert_eq!(two.request(Some(b))?.outcome, Outcome::Applied);

        let mut one = loop {
            match Guest::join(port, Role::Builder(1), &mut known, NEVER) {
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => {}
                joined => break joined?,
            }
        };
        let mut outcome = |input| one.request(Some(input)).map(|update| update.outcome);
        assert_eq!(outcome(a)?, Outcome::Duplicate);
        assert_eq!(outcome(order(1, 1, Task::Gather(102)))?, Outcome::Conflict);
        let received = spectator.request(None)?;
        for input in [a, b] {
            let seen = received.inputs.iter().filter(|(op, _)| *op == input);
            assert_eq!(seen.count(), 1);
        }
        let camp = spectator.camp();
        assert_eq!(camp.players()[0].pack[0], 1);
        assert_eq!(camp.players()[1].pack[1], 1);
        assert_eq!(camp.progress()[0].acknowledged, 1);
        assert_eq!(camp.progress()[1].acknowledged, 1);
        Ok(())
    })?;
    let reopened = world.open()?;
    assert_eq!(reopened.camp().players()[0].pack[0], 1);
    assert_eq!(
        reopened.camp().nodes()[0].remaining,
        plan.map.sources[0].capacity - 1
    );
    Ok(())
}

#[test]
fn an_input_for_an_old_village_does_not_count() -> io::Result<()> {
    let plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    let world = World::create(&plan)?;
    world.run(Clock::Guided, |port| {
        let mut watch = join(port, Role::Observer)?;
        let mut director = join(port, Role::Director)?;
        let mut builder = join(port, Role::Builder(1))?;
        let first = builder.request(Some(order(1, 1, Task::Gather(100))))?;
        assert_eq!(first.outcome, Outcome::Applied);
        let late = director.request(Some(Input::Advance(11)))?;
        assert_eq!(late.outcome, Outcome::Stale);
        assert_eq!(director.camp().tick(), 0);
        for _ in 0..97 {
            let update = director.request(Some(Input::Advance(1)))?;
            assert_eq!(update.outcome, Outcome::Applied);
        }
        assert_eq!(watch.request(None)?.inputs.len(), 98);
        assert_eq!(watch.store().stamp(), director.store().stamp());
        Ok(())
    })?;
    world.run(Clock::Live, |port| {
        let mut one = join(port, Role::Builder(1))?;
        let eat = one.camp().next(1, Task::Eat).unwrap();
        assert_eq!(one.store().position().at, 99);
        assert_eq!(
            one.request(Some(Input::Issue(eat)))?.outcome,
            Outcome::Applied
        );
        Ok(())
    })
}
