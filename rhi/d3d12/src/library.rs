//! Bounded, device-local D3D12 libraries for native renderers.
pub(super) mod disk;

use crate::{Validation, platform::Platform};
use anyhow::{Result, ensure};
use disk::Entry;
use serde_json::{Value, json};
use std::{
    env,
    io::ErrorKind,
    mem::size_of,
    path::Path,
    sync::{Arc, OnceLock},
    thread::{self, JoinHandle},
    time::Instant,
};
use windows::{
    Win32::Graphics::{Direct3D12::*, Dxgi::IDXGIDevice},
    core::{Interface, PCWSTR, Result as WinResult},
};

type Library = ID3D12PipelineLibrary;
type State = ID3D12PipelineState;

// D3D12 borrows this allocation. Drop the only library reference before the bytes.
struct Loaded {
    library: Library,
    _bytes: Vec<u8>,
    #[cfg(feature = "stage")]
    hits: std::sync::atomic::AtomicUsize,
}

struct Save {
    device: ID3D12Device1,
    file: Entry,
    prefix: &'static str,
    states: Vec<(usize, State)>,
}

pub(super) struct Cache {
    loaded: Option<Loaded>,
    save: Option<Save>,
    report: Report,
}

pub(super) struct Report {
    source: &'static str,
    hits: usize,
    threads: usize,
    read_bytes: usize,
    open_us: u64,
    written: Option<Arc<OnceLock<Option<usize>>>>,
    worker: Option<JoinHandle<()>>,
}

impl Report {
    pub fn info(&self) -> Value {
        let (save, written) = match self.written.as_deref() {
            None => ("none", 0),
            Some(outcome) => match outcome.get() {
                None => ("pending", 0),
                Some(None) => ("failed", 0),
                Some(Some(bytes)) => ("stored", *bytes),
            },
        };
        json!({"source":self.source,"hits":self.hits,"threads":self.threads,"open_us":self.open_us,
            "read_bytes":self.read_bytes,"save":save,"written_bytes":written})
    }
}

impl Drop for Report {
    fn drop(&mut self) {
        // Even a single-frame capture must let its writer finish before process exit.
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Recipe {
    pub directory: &'static str,
    pub prefix: &'static str,
    pub revision: &'static [u8],
    pub shaders: [u8; 32],
    pub slot: u8,
    pub format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
}

impl Recipe {
    pub fn entry(self, dir: &Path, adapter: [u32; 4], driver: i64) -> Entry {
        let slot = self.slot;
        // Bump the recipe for changes in pass order, root layout or state defaults.
        // D3D12 also checks the complete live descriptor at each load.
        let mut key = blake3::Hasher::new();
        key.update(self.revision);
        key.update(&self.shaders);
        key.update(&[slot]);
        key.update(&self.format.0.to_le_bytes());
        for field in adapter {
            key.update(&field.to_le_bytes());
        }
        key.update(&driver.to_le_bytes());
        Entry {
            path: dir.join(format!("{slot:02x}.bin")),
            key: key.finalize(),
        }
    }
}

impl Cache {
    pub(super) fn bypass(source: &'static str) -> Self {
        Self {
            loaded: None,
            save: None,
            report: Report {
                source,
                hits: 0,
                threads: 1,
                read_bytes: 0,
                open_us: 0,
                written: None,
                worker: None,
            },
        }
    }

    pub(super) fn open(platform: &Platform, recipe: impl Into<Recipe>) -> Self {
        if platform.validation != Validation::Off
            || env::var_os("TAKTVALE_PIPELINE_CACHE").is_some_and(|v| v == "off")
        {
            return Self::bypass("disabled");
        }
        let Some(dir) = env::var_os("LOCALAPPDATA").and_then(|p| disk::local_dir(Path::new(&p)))
        else {
            return Self::bypass("unavailable");
        };
        let recipe = recipe.into();
        Self::at(platform, recipe, &dir.join(recipe.directory))
            .unwrap_or_else(|_| Self::bypass("unsupported"))
    }

    pub(super) fn at(platform: &Platform, recipe: impl Into<Recipe>, dir: &Path) -> Result<Self> {
        let start = Instant::now();
        let device = platform.device.cast::<ID3D12Device1>()?;
        let mut cache = D3D12_FEATURE_DATA_SHADER_CACHE::default();
        // SAFETY: The feature, output type and size correspond. DXGI returns owned values.
        let (adapter, driver) = unsafe {
            device.CheckFeatureSupport(
                D3D12_FEATURE_SHADER_CACHE,
                (&mut cache as *mut D3D12_FEATURE_DATA_SHADER_CACHE).cast(),
                size_of::<D3D12_FEATURE_DATA_SHADER_CACHE>() as u32,
            )?;
            ensure!(
                cache
                    .SupportFlags
                    .contains(D3D12_SHADER_CACHE_SUPPORT_LIBRARY),
                "Pipeline libraries unavailable"
            );
            (
                platform.adapter.GetDesc3()?,
                platform.adapter.CheckInterfaceSupport(&IDXGIDevice::IID)?,
            )
        };
        let recipe = recipe.into();
        let file = recipe.entry(
            dir,
            [
                adapter.VendorId,
                adapter.DeviceId,
                adapter.SubSysId,
                adapter.Revision,
            ],
            driver,
        );
        let mut result = Self::bypass("miss");
        match file.read() {
            Ok(bytes) => {
                result.report.read_bytes = bytes.len();
                // SAFETY: Only a validated local blob reaches D3D12. The allocation
                // moves into Loaded without moving or mutating its contents.
                match unsafe { device.CreatePipelineLibrary::<Library>(&bytes) } {
                    Ok(library) => {
                        result.loaded = Some(Loaded {
                            library,
                            _bytes: bytes,
                            #[cfg(feature = "stage")]
                            hits: Default::default(),
                        });
                        result.report.source = "hit";
                    }
                    Err(_) => result.report.source = "rejected",
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) if e.kind() == ErrorKind::InvalidData => result.report.source = "invalid",
            Err(_) => return Ok(Self::bypass("unavailable")),
        }
        result.report.open_us = start.elapsed().as_micros() as u64;
        result.save = Some(Save {
            device,
            file,
            prefix: recipe.prefix,
            states: Vec::new(),
        });
        Ok(result)
    }

    #[cfg(feature = "forest")]
    pub(super) fn can_overlap(&self) -> bool {
        self.loaded.is_some() || self.is_miss()
    }

    #[cfg(feature = "forest")]
    pub(super) fn is_miss(&self) -> bool {
        self.report.source == "miss"
            && self.loaded.is_none()
            && self
                .save
                .as_ref()
                .is_some_and(|save| save.states.is_empty())
    }

    #[cfg(feature = "forest")]
    pub(super) fn record(&mut self, threads: usize, states: Vec<State>) -> Result<()> {
        ensure!(self.is_miss(), "Expected an empty pipeline library");
        let Some(save) = &mut self.save else {
            anyhow::bail!("Missing pipeline library destination");
        };
        save.states = states.into_iter().enumerate().collect();
        self.report.threads = threads;
        Ok(())
    }

    #[cfg(feature = "forest")]
    pub(super) fn state(
        &mut self,
        create: impl Fn(Option<(&Library, PCWSTR)>) -> WinResult<State>,
    ) -> WinResult<State> {
        let Some(save) = &mut self.save else {
            return create(None);
        };
        let state = if let Some(read) = &self.loaded {
            let name = name(save.prefix, save.states.len());
            match create(Some((&read.library, PCWSTR(name.as_ptr())))) {
                Ok(state) => {
                    self.report.hits += 1;
                    state
                }
                Err(_) => {
                    // StorePipeline cannot replace an existing name. Rebuild the
                    // whole library from live PSOs, including any earlier hits.
                    self.report.source = "rejected";
                    self.loaded = None;
                    create(None)?
                }
            }
        } else {
            create(None)?
        };
        save.states.push((save.states.len(), state.clone()));
        Ok(state)
    }

    #[cfg(feature = "forest")]
    pub(super) fn finish(self) -> Report {
        self.publish(true)
    }

    #[cfg(all(test, feature = "forest"))]
    pub(super) fn progress(&self) -> Value {
        let mut info = self.report.info();
        info["loaded"] = self.loaded.is_some().into();
        info["recorded"] = self.save.as_ref().map_or(0, |s| s.states.len()).into();
        info
    }

    #[cfg(feature = "stage")]
    pub(super) fn indexed(
        &self,
        index: usize,
        create: impl Fn(Option<(&Library, PCWSTR)>) -> WinResult<State>,
    ) -> WinResult<State> {
        // Stage construction assigns one unique index to each concurrent pass.
        if let (Some(read), Some(save)) = (&self.loaded, &self.save) {
            let name = name(save.prefix, index);
            if let Ok(state) = create(Some((&read.library, PCWSTR(name.as_ptr())))) {
                read.hits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                return Ok(state);
            }
        }
        create(None)
    }

    #[cfg(feature = "stage")]
    pub(super) fn finish_indexed<'a>(
        mut self,
        threads: usize,
        states: impl IntoIterator<Item = (usize, &'a State)> + Clone,
    ) -> Report {
        self.report.threads = threads;
        if let Some(read) = &self.loaded {
            self.report.hits = read.hits.load(std::sync::atomic::Ordering::Relaxed);
            if self.report.hits == states.clone().into_iter().count() {
                return self.report;
            }
            // Rebuild a partial library from every live state, including hits.
            self.report.source = "rejected";
            self.loaded = None;
        }
        if let Some(save) = &mut self.save {
            save.states.extend(
                states
                    .into_iter()
                    .map(|(index, state)| (index, state.clone())),
            );
        }
        self.publish(threads > 1)
    }

    fn publish(mut self, background: bool) -> Report {
        if self.loaded.is_none()
            && let Some(save) = self.save
        {
            let outcome = Arc::new(OnceLock::new());
            self.report.written = Some(outcome.clone());
            let result = outcome.clone();
            if !background {
                let _ = outcome.set(save.publish().ok());
                return self.report;
            }
            match thread::Builder::new()
                .name(format!("{}-pso-save", save.prefix))
                .spawn(move || {
                    let _ = result.set(save.publish().ok());
                }) {
                Ok(worker) => self.report.worker = Some(worker),
                Err(_) => {
                    let _ = outcome.set(None);
                }
            }
        }
        self.report
    }
}

fn name(prefix: &str, index: usize) -> Vec<u16> {
    format!("{prefix}-{index}\0").encode_utf16().collect()
}

impl Save {
    fn publish(self) -> Result<usize> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: An empty library needs (null, 0). The generated slice binding
        // supplies a non-null pointer even for an empty slice. Success transfers
        // one owned reference of the requested interface.
        let library = unsafe {
            (Interface::vtable(&self.device).CreatePipelineLibrary)(
                self.device.as_raw(),
                std::ptr::null(),
                0,
                &Library::IID,
                &mut raw,
            )
            .ok()?;
            ensure!(!raw.is_null(), "Missing pipeline library");
            Library::from_raw(raw)
        };
        for (index, state) in &self.states {
            let name = name(self.prefix, *index);
            // SAFETY: The unique terminated name and same-device state live through the call.
            unsafe {
                library.StorePipeline(PCWSTR(name.as_ptr()), state)?;
            }
        }
        // SAFETY: This worker exclusively owns the library. The output buffer
        // has exactly the reported length and no stores can race serialization.
        let bytes = unsafe {
            let len = library.GetSerializedSize();
            ensure!(
                (1..=disk::LIMIT).contains(&len),
                "Unsupported pipeline library size"
            );
            let mut bytes = vec![0; len];
            library.Serialize(&mut bytes)?;
            bytes
        };
        self.file.publish(&bytes)?;
        Ok(bytes.len())
    }
}
