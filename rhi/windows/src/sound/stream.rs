use super::device::{Device, Event, Outputs, wait};
use std::{
    io,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering::Relaxed},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::E_ABORT,
        System::Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW},
    },
    core::{Result, w},
};

/// Frames in a second of every stream.
pub const RATE: u32 = 48_000;

const FADE: u32 = RATE / 100;
const GAP: u64 = RATE as u64;
const STEP: Duration = Duration::from_millis(10);
const RETRY: Duration = Duration::from_millis(500);
const DEAF: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Shared {
    zero: OnceLock<Instant>,
    lead: AtomicI64,
    limit: AtomicU64,
    told: AtomicU64,
    silent: AtomicBool,
    opened: AtomicU32,
    missed: AtomicU32,
    delay: AtomicU32,
}

impl Shared {
    fn passed(&self) -> i64 {
        let passed = self.zero.get().map_or(Duration::ZERO, Instant::elapsed);
        (passed.as_nanos() * u128::from(RATE) / 1_000_000_000) as i64
    }
    fn due(&self) -> i64 {
        self.passed() + self.lead.load(Relaxed)
    }
    fn heard(&self) -> u64 {
        let now = (self.due().max(0) as u64).min(self.limit.load(Relaxed));
        self.told.fetch_max(now, Relaxed).max(now)
    }
    fn meet(&self, heard: u64) {
        let (old, new) = (self.lead.load(Relaxed), heard as i64 - self.passed());
        let far = (new - old).abs() > i64::from(RATE / 20);
        let new = if far { new } else { old + (new - old) / 32 };
        self.lead.store(new, Relaxed)
    }
}

/// How a stream does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// No output works. The stream goes on unheard until one does.
    pub silent: bool,
    /// Outputs opened since the start.
    pub opened: u32,
    /// How often an output had no frames left, which can be heard as a click.
    pub missed: u32,
    /// Frames between the call that makes a sound and the ear.
    pub delay: u32,
}

/// Sound that a game makes as it plays.
///
/// It follows the default output of the player and takes the next one when a
/// device goes away. Its time goes on in between, and without any output.
pub struct Stream {
    shared: Arc<Shared>,
    stop: Arc<Event>,
    worker: Option<JoinHandle<()>>,
}

impl Stream {
    /// Calls `render` for the next frames, left and right at [`RATE`], on a
    /// thread that must not wait. They come as zeros, their number differs from
    /// call to call, and what is beyond 1 is cut.
    pub fn start(render: impl FnMut(&mut [[f32; 2]]) + Send + 'static) -> io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let stop = Arc::new(Event::lasting()?);
        let changed = Arc::new(Event::once()?);
        let worker = Worker {
            render,
            shared: shared.clone(),
            stop: stop.clone(),
            changed,
            clock: 0,
            gain: 0.,
            on: false,
        };
        let worker = thread::Builder::new()
            .name("sound".into())
            .spawn(|| worker.run())?;
        Ok(Self {
            shared,
            stop,
            worker: Some(worker),
        })
    }

    /// The frame that is at the ear now, counted from the first one made. It
    /// never goes back, and goes on at the same pace while no output plays.
    pub fn heard(&self) -> u64 {
        self.shared.heard()
    }

    pub fn status(&self) -> Status {
        let shared = &self.shared;
        let ended = self.worker.as_ref().is_none_or(JoinHandle::is_finished);
        Status {
            silent: ended || shared.silent.load(Relaxed),
            opened: shared.opened.load(Relaxed),
            missed: shared.missed.load(Relaxed),
            delay: shared.delay.load(Relaxed),
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.set();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker<R> {
    render: R,
    shared: Arc<Shared>,
    stop: Arc<Event>,
    changed: Arc<Event>,
    clock: u64,
    gain: f32,
    on: bool,
}

impl<R: FnMut(&mut [[f32; 2]])> Worker<R> {
    fn run(mut self) {
        // SAFETY: The name ends with a zero and the index is a live word.
        let task = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0) };
        let mut outputs = None;
        while wait([&self.stop], Duration::ZERO).is_none() {
            if self.listen(&mut outputs).is_err() {
                self.shared.silent.store(true, Relaxed);
                self.unheard(RETRY)
            }
        }
        if let Ok(task) = task {
            // SAFETY: The task of this thread, given back once.
            let _ = unsafe { AvRevertMmThreadCharacteristics(task) };
        }
    }

    fn listen(&mut self, outputs: &mut Option<Outputs>) -> Result<()> {
        let outputs = match outputs {
            Some(outputs) => outputs,
            None => outputs.insert(Outputs::new(self.changed.clone())?),
        };
        let device = self.open(outputs)?;
        self.play(&device, |device| outputs.replaces(device))
    }

    fn open(&mut self, outputs: &Outputs) -> Result<Device> {
        // This can take longer than what is still to be heard, and `catch_up`
        // makes the frames in between.
        self.shared.limit.store(self.clock + GAP, Relaxed);
        outputs.open()
    }

    fn play(&mut self, device: &Device, replaced: impl Fn(&Device) -> bool) -> Result<()> {
        let shared = self.shared.clone();
        self.catch_up(device.delay);
        (self.gain, self.on) = (0., true);
        let first = self.clock;
        device.fill(device.size, |out| self.make(out))?;
        device.start()?;
        shared.zero.get_or_init(Instant::now);
        shared.silent.store(false, Relaxed);
        shared.opened.fetch_add(1, Relaxed);
        let mut turns = 0u32;
        loop {
            match wait([&self.stop, &self.changed, &device.ready], DEAF) {
                Some(0) => break,
                Some(1) if replaced(device) => break,
                Some(1) => {}
                Some(_) => {
                    let free = device.free()?;
                    if free == device.size && turns > 2 {
                        shared.missed.fetch_add(1, Relaxed);
                    }
                    turns = turns.saturating_add(1);
                    device.fill(free, |out| self.make(out))?;
                    if let Some(played) = device.played()? {
                        let heard = first + played;
                        shared.meet(heard);
                        let delay = self.clock.saturating_sub(heard);
                        shared.delay.store(delay as u32, Relaxed)
                    }
                }
                None => return Err(E_ABORT.into()),
            }
        }
        // A device that is already gone fails here, and the next one can open.
        let _ = self.fade(device);
        Ok(())
    }

    fn fade(&mut self, device: &Device) -> Result<()> {
        self.on = false;
        let end = Instant::now() + 10 * STEP;
        let turn = || Instant::now() < end && wait([&device.ready], 5 * STEP).is_some();
        while self.gain > 0. && turn() {
            device.fill(device.free()?.min(FADE), |out| self.make(out))?
        }
        while device.free()? < device.size && turn() {}
        Ok(())
    }

    fn unheard(&mut self, rest: Duration) {
        let start = Instant::now();
        while start.elapsed() < rest {
            self.catch_up(2 * FADE);
            self.shared.zero.get_or_init(Instant::now);
            if wait([&self.stop, &self.changed], STEP).is_some() {
                return;
            }
        }
    }

    fn catch_up(&mut self, ahead: u32) {
        let first = self.shared.zero.get().is_none();
        let late = self.shared.due() + i64::from(ahead) - self.clock as i64;
        let most = if first { 0 } else { GAP as i64 };
        if late > most {
            self.shared.lead.fetch_sub(late - most, Relaxed);
        }
        let mut left = late.clamp(0, most) as usize;
        while left > 0 {
            let mut unheard = [[0.; 2]; FADE as usize];
            let part = left.min(unheard.len());
            self.make(&mut unheard[..part]);
            left -= part
        }
    }

    fn make(&mut self, out: &mut [[f32; 2]]) {
        (self.render)(out);
        let step = if self.on { 1. } else { -1. } / FADE as f32;
        for frame in &mut *out {
            self.gain = (self.gain + step).clamp(0., 1.);
            *frame = frame.map(|v| {
                let v = if v.is_finite() { v } else { 0. };
                v.clamp(-1., 1.) * self.gain
            })
        }
        self.clock += out.len() as u64;
        self.shared.limit.store(self.clock, Relaxed)
    }
}

#[cfg(test)]
mod tests;
