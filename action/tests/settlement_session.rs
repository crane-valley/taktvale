//! A real listener, four independent clients and an ordinary durable world.
use std::{
    fs,
    io::{self, Write},
    net::{SocketAddrV4, TcpStream},
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    thread,
};
use taktvale_action::camp::{
    Input, Key, Plan, Request, SAMPLE, Task,
    brief::{Brief, EXAMPLE},
    store::{
        Store,
        session::{Client, Clock, Delivery, Guide, Outcome, Role, Server, endpoint},
    },
};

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
        let owner = Self(path);
        Store::create(&owner.0.join("world"), plan.map.clone())?;
        Ok(owner)
    }
    fn open(&self) -> io::Result<Store> {
        Store::open(&self.0.join("world"))
    }
    fn run(&self, clock: Clock, f: impl FnOnce(SocketAddrV4) -> io::Result<()>) -> io::Result<()> {
        let mut host = Server::bind(self.open()?, endpoint("127.0.0.1:0")?, clock)?;
        let addr = host.local_addr()?;
        assert!(self.open().is_err());
        let stop = AtomicBool::new(false);
        struct Halt<'a>(&'a AtomicBool);
        impl Drop for Halt<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        thread::scope(|scope| {
            let worker = scope.spawn(|| host.run(|| stop.load(Ordering::Acquire)));
            let halt = Halt(&stop);
            let result = f(addr);
            drop(halt);
            worker.thread().unpark();
            worker.join().unwrap()?;
            result
        })
    }
}
impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn four_connected_builders_match_local_publication_across_a_restart() -> io::Result<()> {
    let plan = Brief::read(EXAMPLE.as_bytes())
        .unwrap()
        .compose()
        .unwrap()
        .plan;
    let (live, local) = thread::scope(|scope| -> io::Result<_> {
        let local = scope.spawn(|| World::create(&plan));
        Ok((World::create(&plan)?, local.join().unwrap()?))
    })?;
    let mut start = 0;
    for end in [37, 83] {
        let mut reference = local.open()?;
        live.run(Clock::Guided, |addr| {
            let mut watch = Client::join(addr, Role::Observer)?;
            // The reference and the live host own separate durable worlds.
            // Join at each restart boundary before comparing or reopening either.
            let (tour, update, export) = thread::scope(|scope| -> io::Result<_> {
                let offline = scope.spawn(|| {
                    reference.run_plan(&plan, end)?;
                    let output = local.0.join(format!("observer-{end}.tvc"));
                    reference.export(&output)?;
                    fs::read(output)
                });
                let tour = Guide::join(addr)?.run(&plan, end)?;
                let update = watch.sync()?;
                Ok((tour, update, offline.join().unwrap()?))
            })?;
            assert_eq!(tour.first, start as u64);
            assert_eq!(tour.end, end as u64);
            assert_eq!(tour.snapshots, 5);
            assert_eq!(tour.input_bytes, 24 * tour.input_count);
            assert_eq!(tour.input_count, 5 * (end - start) as u64);
            assert_eq!(tour.tip, reference.tip());
            assert_eq!(tour.state, reference.camp().digest());
            assert_eq!(update.delivery, Delivery::Inputs);
            assert!(
                update
                    .inputs
                    .iter()
                    .map(|(i, _)| *i)
                    .eq(plan.inputs[start..end].iter().copied())
            );
            assert_eq!(watch.replica().camp(), reference.camp());
            assert_eq!(watch.replica().export()?, export);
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
fn live_connections_are_isolated_and_lost_replies_do_not_repeat_a_harvest() -> io::Result<()> {
    let plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    let world = World::create(&plan)?;
    world.run(Clock::Live, |addr| {
        let mut slow = TcpStream::connect(addr)?;
        slow.write_all(b"T")?;
        let mut invalid = TcpStream::connect(addr)?;
        invalid.write_all(&[255; 80])?;
        let mut one = Client::join(addr, Role::Builder(1))?;
        let mut two = Client::join(addr, Role::Builder(2))?;
        let mut spectator = Client::join(addr, Role::Observer)?;
        assert!(Client::join(addr, Role::Builder(1)).is_err());
        assert!(Client::join(addr, Role::Director).is_err());
        let a = order(1, 1, Task::Gather(100));
        let b = order(2, 1, Task::Gather(101));
        let disconnected = one.replica().clone();
        assert_eq!(one.submit(b)?.outcome, Outcome::Forbidden);
        assert_eq!(spectator.submit(a)?.outcome, Outcome::Forbidden);
        assert_eq!(one.submit(Input::Advance(60))?.outcome, Outcome::Forbidden);
        assert_eq!(
            one.submit(order(1, 3, Task::Eat))?.outcome,
            Outcome::OutOfOrder
        );
        // Both players saw the same base. The second write must include
        // the first player's receipt in the suffix returned to that client.
        assert_eq!(one.submit(a)?.outcome, Outcome::Applied);
        drop(one);
        let update = two.submit(b)?;
        assert_eq!(update.outcome, Outcome::Applied);
        assert!(update.inputs.iter().any(|&(op, _)| op == a));
        let mut one = Client::resume(addr, Role::Builder(1), disconnected)?;
        assert_eq!(one.joined.delivery, Delivery::Inputs);
        assert_eq!(one.submit(a)?.outcome, Outcome::Duplicate);
        assert_eq!(
            one.submit(order(1, 1, Task::Gather(102)))?.outcome,
            Outcome::Conflict
        );
        let received = spectator.sync()?;
        assert_eq!(received.inputs.iter().filter(|(op, _)| *op == a).count(), 1);
        assert_eq!(received.inputs.iter().filter(|(op, _)| *op == b).count(), 1);
        let c = spectator.replica().camp();
        assert_eq!(c.players()[0].pack[0], 1);
        assert_eq!(c.players()[1].pack[1], 1);
        assert_eq!(c.progress()[0].acknowledged, 1);
        assert_eq!(c.progress()[1].acknowledged, 1);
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
fn a_late_observer_takes_a_valid_snapshot_and_an_old_director_cannot_reapply_time() -> io::Result<()>
{
    let mut plan = Plan::read(SAMPLE.as_bytes()).unwrap();
    plan.inputs = vec![Input::Advance(1); 97];
    let world = World::create(&plan)?;
    world.run(Clock::Guided, |addr| {
        let mut watch = Client::join(addr, Role::Observer)?;
        let mut director = Client::join(addr, Role::Director)?;
        let mut builder = Client::join(addr, Role::Builder(1))?;
        assert_eq!(
            builder.submit(order(1, 1, Task::Gather(100)))?.outcome,
            Outcome::Applied
        );
        assert_eq!(director.submit(Input::Advance(11))?.outcome, Outcome::Stale);
        assert_eq!(director.replica().camp().tick(), 0);
        let stranded = watch.replica().clone();
        for input in plan.inputs {
            assert_eq!(director.submit(input)?.outcome, Outcome::Applied);
        }
        assert!(Client::resume(addr, Role::Observer, stranded).is_err());
        assert_eq!(watch.sync()?.delivery, Delivery::Snapshot);
        assert_eq!(watch.replica().export()?, director.replica().export()?);
        assert_eq!(watch.replica().camp().tick(), 97);
        assert_eq!(watch.sync()?.delivery, Delivery::Current);
        Ok(())
    })
}
