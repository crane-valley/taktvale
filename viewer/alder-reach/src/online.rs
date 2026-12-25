//! The display consumes verified states. Only this worker reads from the socket.
use anyhow::{Context, Result, anyhow, ensure};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use taktvale_action::camp::{
    Camp, Input, Mode,
    store::{
        Store,
        session::{Client, Clock, Replica, Role, Server, Update, endpoint},
    },
};

const POLL: Duration = Duration::from_millis(100);
const KEEPALIVE: Duration = Duration::from_secs(5);

pub struct Frame {
    pub command: Option<Input>,
    pub update: Update,
    pub world: Option<Camp>,
    pub cursor: u64,
}

pub struct Link {
    pub role: Role,
    pub race: Option<taktvale_action::camp::store::session::Race>,
    tx: Option<SyncSender<Option<Input>>>,
    rx: Receiver<Frame>,
    worker: Option<JoinHandle<Result<Replica>>>,
    poll_after: Instant,
    polling: bool,
    pending: bool,
}

pub fn observe(addr: &str) -> Result<Replica> {
    Ok(Client::join(endpoint(addr)?, Role::Observer)?.into_replica())
}

pub fn serve<T>(
    store: Store,
    addr: std::net::SocketAddrV4,
    play: impl FnOnce(&str) -> Result<T>,
) -> Result<T> {
    serve_with_clock(store, addr, Clock::Live, play)
}

pub(crate) fn serve_with_clock<T>(
    store: Store,
    addr: std::net::SocketAddrV4,
    clock: Clock,
    play: impl FnOnce(&str) -> Result<T>,
) -> Result<T> {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Stop<'a>(&'a AtomicBool);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let mut server = Server::bind(store, addr, clock)?;
    server.prepare()?;
    let address = server.local_addr()?.to_string();
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        let writer = thread::Builder::new()
            .name("alder-host".into())
            .spawn_scoped(scope, || server.run(|| stop.load(Ordering::Acquire)))?;
        let guard = Stop(&stop);
        let result = play(&address);
        drop(guard);
        writer
            .join()
            .map_err(|_| anyhow!("Settlement host failed"))??;
        result
    })
}

impl Link {
    pub fn start(addr: &str, role: Role) -> Result<(Self, Camp, u64)> {
        ensure!(
            matches!(role, Role::Observer | Role::Builder(1..=4)),
            "Choose a player from 1 to 4 or watch"
        );
        let mut client = Client::join(endpoint(addr)?, role)?;
        ensure!(
            client.clock() != Clock::Guided || role == Role::Observer,
            "Use watch to follow a guided tour"
        );
        let race = client.joined.race;
        let first = client.replica().camp().clone();
        let at = client.replica().cursor();
        // At most one poll and one command are outstanding, even when the
        // window stops drawing. Both replies fit while the worker shuts down.
        let (tx, requests) = mpsc::sync_channel(2);
        let (events, rx) = mpsc::sync_channel(2);
        let worker = thread::Builder::new()
            .name("alder-session".into())
            .spawn(move || {
                let mut revision = client.replica().revision();
                loop {
                    let command = match requests.recv_timeout(KEEPALIVE) {
                        Ok(request) => request,
                        Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {
                            // Keep an unfocused window joined without waking the GPU.
                            client.sync()?;
                            continue;
                        }
                    };
                    let update = match command {
                        Some(op) => client.submit(op)?,
                        None => client.sync()?,
                    };
                    let replica = client.replica();
                    let world = (replica.revision() != revision).then(|| replica.camp().clone());
                    revision = replica.revision();
                    if events
                        .send(Frame {
                            command,
                            update,
                            world,
                            cursor: replica.cursor(),
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                Ok(client.into_replica())
            })?;
        Ok((
            Self {
                role,
                race,
                tx: Some(tx),
                rx,
                worker: Some(worker),
                poll_after: Instant::now() + POLL,
                polling: false,
                pending: false,
            },
            first,
            at,
        ))
    }
    pub fn busy(&self) -> bool {
        self.pending
    }
    fn queue(&self, request: Option<Input>) -> Result<()> {
        self.tx
            .as_ref()
            .context("Settlement connection closed")?
            .try_send(request)
            .map_err(|_| {
                anyhow!("Settlement connection unavailable. Check the host before retrying")
            })
    }
    pub fn send(&mut self, command: Input) -> Result<()> {
        ensure!(!self.pending, "A previous order is still in flight");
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
        self.queue(Some(command))?;
        self.pending = true;
        Ok(())
    }
    pub fn poll(&mut self) -> Result<Option<Frame>> {
        match self.rx.try_recv() {
            Ok(frame) => {
                self.race = frame.update.race;
                if frame.command.is_some() {
                    self.pending = false;
                } else {
                    self.polling = false;
                }
                self.poll_after = Instant::now() + POLL;
                Ok(Some(frame))
            }
            Err(TryRecvError::Empty) => {
                if !self.pending && !self.polling && Instant::now() >= self.poll_after {
                    self.queue(None)?;
                    self.polling = true;
                }
                Ok(None)
            }
            Err(TryRecvError::Disconnected) => {
                self.finish()
                    .context("Lost connection to settlement. Check the host before retrying")?;
                Err(anyhow!("Settlement connection closed"))
            }
        }
    }
    pub fn finish(&mut self) -> Result<Replica> {
        self.tx.take();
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
