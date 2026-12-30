//! A bounded bank for short, immutable 48 kHz mono effects.
//! All engine and voice calls stay on one COM worker.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Media::Audio::{AudioCategory_GameEffects, WAVE_FORMAT_PCM, WAVEFORMATEX, XAudio2::*},
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    },
    core::{HRESULT, PCWSTR, Result},
};

// The 0.58 projection only exports the versioned factory through the Windows 8 library.
// Use the Windows SDK import for the Windows 10 system runtime.
#[link(name = "xaudio2")]
unsafe extern "system" {
    fn XAudio2Create(engine: *mut Option<IXAudio2>, flags: u32, processor: u32) -> HRESULT;
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: The worker owns exactly one matching successful CoInitializeEx.
        unsafe { CoUninitialize() };
    }
}

struct Bank {
    sources: Vec<IXAudio2SourceVoice>,
    master: IXAudio2MasteringVoice,
    _engine: IXAudio2,
    _com: Apartment,
}

impl Drop for Bank {
    fn drop(&mut self) {
        // SAFETY: Only this worker can use the voices. Destroying each source
        // waits for outstanding reads and releases its send to the master.
        unsafe {
            for source in self.sources.drain(..) {
                source.DestroyVoice();
            }
            self.master.DestroyVoice();
        }
    }
}

const VOICES: usize = 8;

impl Bank {
    fn open() -> Result<Self> {
        // SAFETY: This private thread has no other COM users. The output slots
        // start null, the SDK reports errors before we use them, and Bank
        // destroys partial voice sets before releasing the engine and COM.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let com = Apartment;
            let mut engine = None;
            XAudio2Create(&mut engine, 0, XAUDIO2_DEFAULT_PROCESSOR).ok()?;
            let engine = engine.expect("XAudio2 engine");
            let mut master = None;
            engine.CreateMasteringVoice(
                &mut master,
                0,
                0,
                0,
                PCWSTR::null(),
                None,
                AudioCategory_GameEffects,
            )?;
            let mut bank = Self {
                sources: Vec::with_capacity(VOICES),
                master: master.expect("XAudio2 master"),
                _engine: engine,
                _com: com,
            };
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 96_000,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            for _ in 0..VOICES {
                let mut source = None;
                bank._engine
                    .CreateSourceVoice(&mut source, &format, 0, 1., None, None, None)?;
                bank.sources.push(source.expect("XAudio2 source"));
                bank.sources.last().unwrap().Start(0, XAUDIO2_COMMIT_NOW)?;
            }
            Ok(bank)
        }
    }

    fn play(&self, clip: Clip) -> Result<bool> {
        for source in &self.sources {
            let mut state = XAUDIO2_VOICE_STATE::default();
            // SAFETY: The source and output parameter are live. An idle source
            // has no queued buffer. XAudio2 copies the descriptor on submission.
            // The mono i16 samples have static lifetime, even during shutdown.
            unsafe {
                source.GetState(&mut state, XAUDIO2_VOICE_NOSAMPLESPLAYED);
                if state.BuffersQueued == 0 {
                    source.SetVolume(f32::from(clip.level) / 100., XAUDIO2_COMMIT_NOW)?;
                    source.SubmitSourceBuffer(
                        &XAUDIO2_BUFFER {
                            Flags: XAUDIO2_END_OF_STREAM,
                            AudioBytes: std::mem::size_of_val(clip.samples) as u32,
                            pAudioData: clip.samples.as_ptr().cast(),
                            ..Default::default()
                        },
                        None,
                    )?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

#[derive(Clone, Copy)]
struct Clip {
    samples: &'static [i16],
    level: u8,
    queued: Instant,
}

impl Clip {
    fn fresh(self, now: Instant) -> bool {
        now.saturating_duration_since(self.queued) <= Duration::from_millis(80)
    }
}

#[derive(Default)]
struct Health(AtomicBool);

impl IXAudio2EngineCallback_Impl for Health {
    fn OnProcessingPassStart(&self) {}
    fn OnProcessingPassEnd(&self) {}
    fn OnCriticalError(&self, _: HRESULT) {
        self.0.store(true, Ordering::Release);
    }
}

#[derive(Default)]
struct Progress {
    opened: AtomicBool,
    submitted: AtomicU64,
}

fn serve(rx: Receiver<Clip>, progress: &Progress) -> Result<()> {
    let health = Health::default();
    let callback = IXAudio2EngineCallback::new(&health);
    let bank = Bank::open()?;
    // SAFETY: The callback and its atomic flag outlive the bank, including
    // unwinding and engine shutdown. Only the worker unregisters this callback.
    unsafe { bank._engine.RegisterForCallbacks(&*callback)? };
    progress.opened.store(true, Ordering::Release);
    let result = loop {
        if health.0.load(Ordering::Acquire) {
            break Ok(());
        }
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(clip) if !clip.fresh(Instant::now()) => continue,
            Ok(clip) => match bank.play(clip) {
                Ok(true) => {
                    progress.submitted.fetch_add(1, Ordering::Relaxed);
                }
                Ok(false) => {}
                Err(error) => break Err(error),
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
        }
    };
    // SAFETY: This is the same live engine and registration as above.
    unsafe { bank._engine.UnregisterForCallbacks(&*callback) };
    result
}

/// The player may discard a cosmetic sound when the queue or the mixer is full.
pub struct Output {
    tx: Option<SyncSender<Clip>>,
    worker: Option<JoinHandle<()>>,
    progress: Arc<Progress>,
}

impl Output {
    pub fn start() -> std::io::Result<Self> {
        let (tx, rx) = sync_channel(VOICES);
        let progress = Arc::new(Progress::default());
        let signal = progress.clone();
        let worker = thread::Builder::new()
            .name("effects".into())
            .spawn(move || {
                let _ = serve(rx, &signal);
            })?;
        Ok(Self {
            tx: Some(tx),
            worker: Some(worker),
            progress,
        })
    }

    /// A completed open distinguishes a device loss from a failed retry.
    pub fn opened(&self) -> bool {
        self.progress.opened.load(Ordering::Acquire)
    }

    /// Buffers accepted by XAudio2 since this output opened. This excludes
    /// dropped requests and makes no claim about audible playback.
    pub fn submitted(&self) -> u64 {
        self.progress.submitted.load(Ordering::Relaxed)
    }

    pub fn stopped(&self) -> bool {
        self.worker.as_ref().is_some_and(JoinHandle::is_finished)
    }

    /// False means the device worker is unavailable. Drop bursts without blocking.
    pub fn play(&self, samples: &'static [i16], level: u8) -> bool {
        if !(1..=48_000).contains(&samples.len()) || !(1..=100).contains(&level) {
            return false;
        }
        !matches!(
            self.tx.as_ref().unwrap().try_send(Clip {
                samples,
                level,
                queued: Instant::now()
            }),
            Err(TrySendError::Disconnected(_))
        )
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_critical_error_is_visible_off_the_audio_thread() {
        let health = Health::default();
        let callback = IXAudio2EngineCallback::new(&health);
        assert!(!health.0.load(Ordering::Acquire));
        // SAFETY: The scoped callback still borrows a live flag.
        unsafe { callback.OnCriticalError(HRESULT(-1)) };
        assert!(health.0.load(Ordering::Acquire));
    }

    #[test]
    fn delayed_device_start_drops_stale_cues() {
        let now = Instant::now();
        let clip = Clip {
            samples: &[0],
            level: 30,
            queued: now,
        };
        assert!(clip.fresh(now + Duration::from_millis(80)));
        assert!(!clip.fresh(now + Duration::from_millis(81)));
    }

    #[test]
    fn a_slow_audio_worker_cannot_backpressure_a_game() {
        let (tx, rx) = sync_channel(1);
        let out = Output {
            tx: Some(tx),
            worker: None,
            progress: Arc::new(Progress::default()),
        };
        assert!(!out.opened());
        assert!(!out.play(&[], 100));
        assert!(!out.play(&[0], 101));
        assert!(!out.play(&[0], 0));
        assert!(!out.play(&[0; 48_001], 30));
        assert!(out.play(&[1], 25));
        assert!(out.play(&[2], 10));
        assert_eq!(rx.try_recv().unwrap().samples, [1]);
        assert!(rx.try_recv().is_err());
        assert_eq!(out.submitted(), 0);
        drop(rx);
        assert!(!out.play(&[3], 25));
    }

    #[test]
    #[ignore = "requires a Windows audio endpoint"]
    fn silent_pcm_reaches_the_device_and_drains() -> Result<()> {
        let bank = Bank::open()?;
        let clip = Clip {
            samples: &[0; 4800],
            level: 0,
            queued: Instant::now(),
        };
        assert!(bank.play(clip)?);
        let mut state = XAUDIO2_VOICE_STATE::default();
        for _ in 0..100 {
            // SAFETY: This worker owns a live source and its distinct output.
            unsafe { bank.sources[0].GetState(&mut state, 0) };
            if state.BuffersQueued == 0 {
                return Ok(());
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("Silent buffer did not drain");
    }
}
