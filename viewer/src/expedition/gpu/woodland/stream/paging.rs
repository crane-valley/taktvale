use super::{Model, Page, Site, selection};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
    },
    thread,
};
use wgpu::Device;

fn upload(dev: &Device, site: &Site, page: &Page) -> Result<Model> {
    let data = site.pack.geometry(page)?;
    Ok(Model::create(dev, &data, &page.groups))
}

// Only optional top levels enter the worker. A validated lower level stays available.
struct Worker {
    thread: thread::JoinHandle<()>,
    orders: SyncSender<String>,
    ready: Receiver<Result<(u64, Model)>>,
}
impl Worker {
    fn spawn(device: Device, site: Arc<Site>) -> Result<Self> {
        let (orders, work) = mpsc::sync_channel::<String>(5);
        let (done, ready) = mpsc::sync_channel(2);
        let thread = thread::Builder::new()
            .name("fir-creek-mesh".into())
            .spawn(move || {
                while let Ok(name) = work.recv() {
                    let page = &site.pack.index.models[&name].levels[0];
                    let result = upload(&device, &site, page).map(|m| (page.region.start, m));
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

pub(super) struct Resident {
    pub loads: u64,
    pub evictions: u64,
    pub bytes: u64,
    pub peak: u64,
    pub just_read: u64,
    pub pinned: u64,
    pub pages: BTreeMap<u64, Model>,
    pub pending: BTreeSet<u64>,
    worker: Option<Worker>,
    pub fallbacks: u64,
    pub asynchronous: u64,
    pub budget: u64,
}
impl Drop for Resident {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            drop(worker.orders);
            drop(worker.ready);
            let _ = worker.thread.join();
        }
    }
}
impl Resident {
    pub fn open(dev: &Device, site: &Site, lean: bool) -> Result<Self> {
        let budget = if lean { 48 << 20 } else { 144 << 20 };
        let mut state = Self {
            loads: 0,
            evictions: 0,
            bytes: 0,
            just_read: 0,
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
                available += page.region.length;
                ensure!(available <= budget, "Forest detail budget exceeded");
                if coarse {
                    let model = upload(dev, site, page)?;
                    state.insert(page.region.start, model, u64::MAX);
                }
            }
        }
        state.pinned = state.bytes;
        Ok(state)
    }
    fn insert(&mut self, key: u64, mut model: Model, tick: u64) {
        model.used = tick;
        self.loads += 1;
        self.just_read += model.buffer.size();
        self.bytes += model.buffer.size();
        self.peak = self.peak.max(self.bytes);
        self.pages.insert(key, model);
    }

    pub fn begin(&mut self, tick: u64, settle: bool) -> Result<()> {
        self.just_read = 0;
        self.pages.retain(|_, page| {
            if tick.saturating_sub(page.used) <= 180 {
                return true;
            }
            self.evictions += 1;
            self.bytes -= page.buffer.size();
            false
        });
        while !self.pending.is_empty() {
            let ready = &self.worker.as_ref().context("No forest worker")?.ready;
            let (key, model) = if settle {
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
            self.insert(key, model, tick);
        }
        Ok(())
    }

    pub fn request(
        &mut self,
        dev: &Device,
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
                self.insert(key, upload(dev, site, page)?, tick);
            }
            return Ok(required);
        }
        if !self.pending.contains(&key) {
            if self.worker.is_none() {
                self.worker = Some(Worker::spawn(dev.clone(), site.clone())?);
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
