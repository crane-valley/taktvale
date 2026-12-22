use super::{Model, Page, Site, Storage, selection};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread,
    time::Instant,
};

fn load<S: Storage>(storage: &S, site: &Site, page: &Page) -> Result<Model<S>> {
    let data = site.pack.geometry(page)?;
    Ok(Model::create(storage, data, &page.groups))
}

struct Delivery<S: Storage> {
    key: u64,
    stored_bytes: u64,
    model: Model<S>,
    load_ns: u64,
}

// Only optional top levels enter the worker. A validated lower level stays available.
struct Worker<S: Storage> {
    thread: thread::JoinHandle<()>,
    orders: SyncSender<String>,
    ready: Receiver<Result<Delivery<S>>>,
}
impl<S: Storage> Worker<S> {
    fn spawn(storage: S, site: Arc<Site>) -> Result<Self> {
        let (orders, work) = mpsc::sync_channel::<String>(5);
        let (done, ready) = mpsc::sync_channel(2);
        let thread = thread::Builder::new()
            .name("fir-creek-mesh".into())
            .spawn(move || {
                while let Ok(name) = work.recv() {
                    let page = &site.pack.index.models[&name].levels[0];
                    let start = Instant::now();
                    let result = load(&storage, &site, page).map(|model| Delivery {
                        key: page.region.start,
                        stored_bytes: page.region.length,
                        model,
                        load_ns: start.elapsed().as_nanos() as u64,
                    });
                    if done.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            orders,
            ready,
            thread,
        })
    }
}

pub(super) struct Resident<S: Storage> {
    storage: S,
    pub loads: u64,
    pub evictions: u64,
    pub bytes: u64,
    pub peak: u64,
    pub read_bytes: u64,
    pub accepted_bytes: u64,
    pub worker_ns: u64,
    pub pinned: u64,
    pub pages: BTreeMap<u64, Model<S>>,
    pub pending: BTreeSet<u64>,
    worker: Option<Worker<S>>,
    pub fallbacks: u64,
    pub asynchronous: u64,
    pub budget: u64,
}
impl<S: Storage> Drop for Resident<S> {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            drop(worker.orders);
            drop(worker.ready);
            let _ = worker.thread.join();
        }
    }
}
impl<S: Storage> Resident<S> {
    pub fn open(storage: S, site: &Site, lean: bool) -> Result<Self> {
        let budget = if lean { 48 << 20 } else { 144 << 20 };
        let mut state = Self {
            storage,
            loads: 0,
            evictions: 0,
            bytes: 0,
            read_bytes: 0,
            accepted_bytes: 0,
            worker_ns: 0,
            peak: 0,
            pinned: 0,
            pages: BTreeMap::new(),
            pending: BTreeSet::new(),
            worker: None,
            fallbacks: 0,
            asynchronous: 0,
            budget,
        };
        let mut available = 0;
        for name in site.props.keys() {
            let levels = &site.pack.index.models[name].levels;
            for (i, page) in levels.iter().enumerate() {
                let coarse = i > 0 || levels.len() == 1;
                if !coarse && selection(name, lean).high == 0. {
                    continue;
                }
                available += page.decoded_bytes();
                ensure!(available <= budget, "Forest detail budget exceeded");
                if coarse {
                    let model = load(&state.storage, site, page)?;
                    state.insert(page.region.start, page.region.length, model, u64::MAX);
                }
            }
        }
        // Optional views use only the slack left after reserving all streamable pages.
        let mut spare = (budget - available).min(256 << 10);
        for model in state.pages.values_mut() {
            let before = model.size();
            S::extend_pinned(model, spare);
            let extra = model.size() - before;
            ensure!(extra <= spare, "Forest detail extension exceeds the budget");
            spare -= extra;
            state.bytes += extra;
        }
        state.peak = state.peak.max(state.bytes);
        state.pinned = state.bytes;
        Ok(state)
    }
    fn insert(&mut self, key: u64, stored_bytes: u64, mut model: Model<S>, tick: u64) {
        model.used = tick;
        self.loads += 1;
        self.read_bytes += stored_bytes;
        self.accepted_bytes += model.size();
        self.bytes += model.size();
        self.peak = self.peak.max(self.bytes);
        self.pages.insert(key, model);
    }

    pub fn begin(&mut self, tick: u64, settle: bool) -> Result<()> {
        self.read_bytes = 0;
        self.accepted_bytes = 0;
        self.worker_ns = 0;
        self.pages.retain(|_, page| {
            if tick.saturating_sub(page.used) <= 180 {
                return true;
            }
            self.evictions += 1;
            self.bytes -= page.size();
            false
        });
        while !self.pending.is_empty() {
            let ready = &self.worker.as_ref().context("No forest worker")?.ready;
            let Delivery {
                key,
                stored_bytes,
                model,
                load_ns,
            } = if settle {
                ready.recv()??
            } else {
                match ready.try_recv() {
                    Ok(result) => result?,
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => anyhow::bail!("Forest upload stopped"),
                }
            };
            ensure!(self.pending.remove(&key), "Unexpected forest page");
            self.asynchronous += 1;
            self.worker_ns += load_ns;
            self.insert(key, stored_bytes, model, tick);
        }
        Ok(())
    }

    pub fn request(
        &mut self,
        site: &Arc<Site>,
        name: &str,
        tick: u64,
        settle: bool,
        required: bool,
    ) -> Result<bool> {
        let page = &site.pack.index.models[name].levels[0];
        let key = page.region.start;
        if let Some(p) = self.pages.get_mut(&key) {
            if p.used != u64::MAX {
                p.used = tick;
            }
            return Ok(true);
        }
        if settle {
            if required {
                self.insert(
                    key,
                    page.region.length,
                    load(&self.storage, site, page)?,
                    tick,
                );
            }
            return Ok(required);
        }
        if !self.pending.contains(&key) {
            if self.worker.is_none() {
                self.worker = Some(Worker::spawn(self.storage.clone(), site.clone())?);
            }
            match self
                .worker
                .as_ref()
                .unwrap()
                .orders
                .try_send(name.to_string())
            {
                Ok(()) => {
                    self.pending.insert(key);
                }
                Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => anyhow::bail!("Forest loader stopped"),
            }
        }
        if required {
            self.fallbacks += 1;
        }
        Ok(false)
    }
}
