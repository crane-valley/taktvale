use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
};
use taktvale_settlement::{
    Camp, Input, Mode, Reply,
    host::{Clock, Guest, Host, Outcome, Race, Role, Store, Village},
};

const SHOWN: usize = 64;

#[derive(Default)]
pub struct Frame {
    pub command: Option<Input>,
    pub outcome: Option<Outcome>,
    pub inputs: Vec<(Input, Reply)>,
    pub world: Option<(Camp, u64)>,
    race: Option<Race>,
}

pub struct Link {
    pub role: Role,
    pub race: Option<Race>,
    orders: Option<Sender<Input>>,
    latest: Arc<Mutex<Option<Frame>>>,
    worker: Option<JoinHandle<Result<Store>>>,
    pending: Option<Input>,
}

pub fn observe(port: u16) -> Result<Store> {
    Guest::join(port, Role::Observer, &mut None, || false)?
        .into_store()
        .context("Missing settlement")
}

pub fn serve<T>(
    store: Store,
    port: u16,
    clock: Clock,
    play: impl FnOnce(u16) -> Result<T>,
) -> Result<T> {
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let mut host = Host::listen(store, port, clock)?;
    let port = host.port()?;
    let stop = AtomicBool::new(false);
    let stopped = || stop.load(Ordering::Acquire);
    thread::scope(|scope| {
        let writer = thread::Builder::new()
            .name("alder-host".into())
            .spawn_scoped(scope, move || -> io::Result<()> {
                host.run(stopped)?;
                host.finish().map(drop)
            })?;
        let guard = Stop(&stop);
        let result = play(port);
        drop(guard);
        writer
            .join()
            .map_err(|_| anyhow!("Settlement host failed"))??;
        result
    })
}

fn follow(
    mut guest: Guest,
    orders: &Receiver<Input>,
    latest: &Mutex<Option<Frame>>,
) -> Result<Store> {
    let (mut order, mut cursor, mut race) = (None, guest.store().cursor(), guest.race());
    loop {
        if order.is_none() {
            match orders.try_recv() {
                Ok(input) => order = Some(guest.send(Some(input))?),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let news = guest.poll()?;
        let mut answers = news.outcomes.into_iter();
        let outcome =
            answers.find_map(|(number, outcome)| (order == Some(number)).then_some(outcome));
        if outcome.is_some() {
            order = None;
        }
        let moved = guest.store().cursor() != cursor;
        if moved || outcome.is_some() || guest.race() != race {
            (cursor, race) = (guest.store().cursor(), guest.race());
            let world = moved.then(|| (guest.camp().clone(), cursor));
            let mut latest = latest.lock().unwrap();
            let frame = latest.get_or_insert_default();
            frame.world = world.or(frame.world.take());
            frame.outcome = outcome.or(frame.outcome);
            frame.race = race;
            frame.inputs.extend(news.inputs);
            let old = frame.inputs.len().saturating_sub(SHOWN);
            frame.inputs.drain(..old);
        }
        ensure!(!guest.ended(), "The host closed this settlement");
        guest.wait()?;
    }
    guest.into_store().context("Missing settlement")
}

impl Link {
    pub fn start(port: u16, role: Role) -> Result<(Self, Camp, u64)> {
        ensure!(
            matches!(role, Role::Observer | Role::Builder(1..=4)),
            "Choose a player from 1 to 4 or watch"
        );
        let guest = Guest::join(port, role, &mut None, || false)?;
        ensure!(
            guest.clock() != Clock::Guided || role == Role::Observer,
            "Use watch to follow a guided tour"
        );
        let (race, first, at) = (guest.race(), guest.camp().clone(), guest.store().cursor());
        let (orders, inputs) = mpsc::channel();
        let latest = Arc::<Mutex<Option<Frame>>>::default();
        let shared = Arc::clone(&latest);
        let worker = thread::Builder::new()
            .name("alder-session".into())
            .spawn(move || follow(guest, &inputs, &shared))?;
        let link = Self {
            role,
            race,
            orders: Some(orders),
            latest,
            worker: Some(worker),
            pending: None,
        };
        Ok((link, first, at))
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn send(&mut self, command: Input) -> Result<()> {
        ensure!(!self.busy(), "A previous order is still in flight");
        let allowed = match (self.role, command) {
            (Role::Builder(id), Input::Issue(order)) => id == order.id.0,
            (
                Role::Builder(_),
                Input::Set {
                    mode: Mode::Active, ..
                },
            ) => true,
            _ => false,
        };
        ensure!(
            allowed && command.valid(),
            "Unavailable in this settlement role"
        );
        self.orders
            .as_ref()
            .context("Settlement connection closed")?
            .send(command)
            .context("Settlement connection unavailable. Check the host before retrying")?;
        self.pending = Some(command);
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Option<Frame>> {
        if let Some(mut frame) = self.latest.lock().unwrap().take() {
            self.race = frame.race;
            frame.command = self.pending;
            if frame.outcome.is_some() {
                self.pending = None;
            }
            return Ok(Some(frame));
        }
        if self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
            self.finish()
                .context("Lost connection to settlement. Check the host before retrying")?;
            bail!("Settlement connection closed")
        }
        Ok(None)
    }

    pub fn finish(&mut self) -> Result<Store> {
        self.orders.take();
        self.worker
            .take()
            .context("Settlement connection already closed")?
            .join()
            .map_err(|_| anyhow!("Settlement worker failed"))?
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.finish();
        }
    }
}
