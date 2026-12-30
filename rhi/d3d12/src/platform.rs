use crate::{Adapter, Options, Validation};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    mem::size_of,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D12::*, Dxgi::*},
    core::Interface,
};

/// Wall time of individual calls, including all attempted hardware adapters.
#[derive(Default, Clone, Copy, Debug)]
pub struct DeviceCalls {
    pub validation: Duration,
    pub factory: Duration,
    pub adapters: Duration,
    pub create: Duration,
    pub attempts: u32,
}

#[derive(Clone)]
pub(crate) struct Platform {
    pub device: ID3D12Device,
    pub adapter: IDXGIAdapter4,
    pub factory: IDXGIFactory6,
    pub validation: Validation,
}

fn validation(mode: Validation) -> Result<()> {
    // The debug layer must be enabled before any device is created in this process.
    static ACTIVE: OnceLock<Result<Validation, String>> = OnceLock::new();
    let value = ACTIVE.get_or_init(|| configure(mode).map(|()| mode).map_err(|e| format!("{e:#}")));
    match value {
        Ok(active) if *active == mode => Ok(()),
        Ok(_) => bail!("Run each D3D12 validation mode in a fresh process"),
        Err(why) => bail!("{why}"),
    }
}

fn configure(mode: Validation) -> Result<()> {
    if mode == Validation::Off {
        return Ok(());
    }
    let mut debug: Option<ID3D12Debug> = None;
    let mut dred: Option<ID3D12DeviceRemovedExtendedDataSettings> = None;
    // SAFETY: Both calls write typed COM outputs before device creation.
    unsafe {
        D3D12GetDebugInterface(&mut debug)
            .context("D3D12 validation requires the Windows Graphics Tools optional feature")?;
        D3D12GetDebugInterface(&mut dred).context("DRED settings unavailable")?;
        let debug = debug.context("Missing D3D12 debug layer")?;
        let dred = dred.context("Missing DRED configuration")?;
        debug.EnableDebugLayer();
        if mode == Validation::Gpu {
            debug
                .cast::<ID3D12Debug1>()?
                .SetEnableGPUBasedValidation(true);
        }
        dred.SetAutoBreadcrumbsEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
        dred.SetPageFaultEnablement(D3D12_DRED_ENABLEMENT_FORCED_ON);
    }
    Ok(())
}

impl Platform {
    pub fn open(options: Options) -> Result<Self> {
        Ok(Self::open_timed(options)?.0)
    }

    pub fn open_timed(options: Options) -> Result<(Self, DeviceCalls)> {
        Self::open_matching(options, |_| Ok(()))
    }

    pub(crate) fn open_matching(
        options: Options,
        require: impl Fn(&ID3D12Device) -> Result<()>,
    ) -> Result<(Self, DeviceCalls)> {
        let start = Instant::now();
        validation(options.validation)?;
        let validated = Instant::now();
        // SAFETY: DXGI owns the adapter interfaces. Each typed output is checked
        // before use. Explicit adapter selection never falls back to WARP.
        unsafe {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))
                .context("Could not open DXGI 1.6. Check Windows and the graphics driver.")?;
            let enumerating = Instant::now();
            let mut calls = DeviceCalls {
                validation: validated.duration_since(start),
                factory: enumerating.duration_since(validated),
                ..DeviceCalls::default()
            };
            let mut try_adapter = |adapter: &IDXGIAdapter4| {
                let begin = Instant::now();
                let device = create(adapter);
                calls.create += begin.elapsed();
                calls.attempts += 1;
                device
            };
            let (adapter, device) = match options.adapter {
                Adapter::Warp => {
                    let adapter: IDXGIAdapter4 = factory.EnumWarpAdapter()?;
                    let device = try_adapter(&adapter)?;
                    require(&device)?;
                    (adapter, device)
                }
                Adapter::Hardware => {
                    let mut choice = None;
                    let mut unsupported = None;
                    for index in 0..128 {
                        let adapter: IDXGIAdapter4 = match factory
                            .EnumAdapterByGpuPreference(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)
                        {
                            Ok(a) => a,
                            Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                            Err(e) => return Err(e.into()),
                        };
                        if adapter
                            .GetDesc3()?
                            .Flags
                            .contains(DXGI_ADAPTER_FLAG3_SOFTWARE)
                        {
                            continue;
                        }
                        if let Ok(device) = try_adapter(&adapter) {
                            if let Err(error) = require(&device) {
                                unsupported.get_or_insert(error);
                                continue;
                            }
                            choice = Some((adapter, device));
                            break;
                        }
                    }
                    choice.ok_or_else(|| {
                        unsupported.unwrap_or_else(|| {
                            anyhow::anyhow!(
                                "No hardware D3D12 adapter with feature level 11.0 or higher"
                            )
                        })
                    })?
                }
            };
            calls.adapters = start
                .elapsed()
                .saturating_sub(calls.validation + calls.factory + calls.create);
            Ok((
                Self {
                    factory,
                    adapter,
                    device,
                    validation: options.validation,
                },
                calls,
            ))
        }
    }

    pub fn describe(&self) -> Result<Value> {
        // SAFETY: These DXGI calls return a value and write no application memory.
        let (desc, driver) = unsafe {
            (
                self.adapter.GetDesc3()?,
                self.adapter.CheckInterfaceSupport(&IDXGIDevice::IID).ok(),
            )
        };
        let len = desc
            .Description
            .iter()
            .position(|x| *x == 0)
            .unwrap_or(desc.Description.len());
        let luid = desc.AdapterLuid;
        let name = String::from_utf16_lossy(&desc.Description[..len]);
        Ok(json!({
            "backend":"D3D12","name":name,"vendor":desc.VendorId,"device":desc.DeviceId,
            "luid":format!("{:08x}{:08x}",luid.HighPart,luid.LowPart),
            "software":desc.Flags.contains(DXGI_ADAPTER_FLAG3_SOFTWARE),
            "dedicated_bytes":desc.DedicatedVideoMemory,
            "shared_bytes":desc.SharedSystemMemory,
            "driver_version":driver.map(|d|format!("{}.{}.{}.{}",(d>>48)&65535,(d>>32)&65535,(d>>16)&65535,d&65535)),
            "validation":format!("{:?}",self.validation),
            "capabilities":crate::capabilities::query(&self.device,&self.adapter)
        }))
    }

    #[cfg(feature = "gpu")]
    pub fn identity(&self) -> taktvale_gpu::Result<crate::gpu::Identity> {
        // SAFETY: Both calls return a value.
        let (desc, driver) = unsafe {
            let desc = self.adapter.GetDesc3();
            (desc, self.adapter.CheckInterfaceSupport(&IDXGIDevice::IID))
        };
        let desc = desc.map_err(|e| taktvale_gpu::Error::Invalid(format!("adapter: {e}")))?;
        let name = desc.Description.split(|&c| c == 0).next();
        let part = |shift: u32| driver.as_ref().map_or(0, |d| d >> shift & 0xffff);
        Ok(crate::gpu::Identity {
            name: String::from_utf16_lossy(name.unwrap_or_default()),
            vendor: desc.VendorId,
            device: desc.DeviceId,
            driver: [48, 32, 16, 0].map(|s| part(s).to_string()).join("."),
            software: desc.Flags.contains(DXGI_ADAPTER_FLAG3_SOFTWARE),
            validation: self.validation,
        })
    }

    pub fn healthy(&self) -> Result<()> {
        // SAFETY: Call only on a live device interface. After removal DRED owns
        // the returned diagnostic objects. We never follow driver-owned lists.
        unsafe {
            if let Err(reason) = self.device.GetDeviceRemovedReason() {
                let dred = self.device.cast::<ID3D12DeviceRemovedExtendedData>().ok();
                let breadcrumbs = dred
                    .as_ref()
                    .and_then(|d| d.GetAutoBreadcrumbsOutput().ok())
                    .is_some_and(|h| !h.pHeadAutoBreadcrumbNode.is_null());
                let page_fault = dred
                    .as_ref()
                    .and_then(|d| d.GetPageFaultAllocationOutput().ok())
                    .is_some_and(|f| f.PageFaultVA != 0);
                bail!(
                    "D3D12 device removed ({reason}), DRED breadcrumbs {breadcrumbs}, page fault {page_fault}"
                );
            }
        }
        Ok(())
    }

    pub fn check_messages(&self) -> Result<u64> {
        self.healthy()?;
        if self.validation == Validation::Off {
            return Ok(0);
        }
        let queue: ID3D12InfoQueue = self.device.cast()?;
        let mut warnings = 0;
        // SAFETY: Probe the runtime for each message's length, then give it an
        // aligned heap allocation of at least that length. Only read initialized
        // fields and the bytes within this allocation before dropping it.
        unsafe {
            let count = queue.GetNumStoredMessages();
            for index in 0..count {
                let mut len = 0;
                queue.GetMessage(index, None, &mut len)?;
                ensure!(
                    (size_of::<D3D12_MESSAGE>()..=1024 * 1024).contains(&len),
                    "Invalid validation message"
                );
                let mut storage = vec![0usize; len.div_ceil(size_of::<usize>())];
                let ptr = storage.as_mut_ptr().cast::<D3D12_MESSAGE>();
                queue.GetMessage(index, Some(ptr), &mut len)?;
                let msg = &*ptr;
                if msg.Severity == D3D12_MESSAGE_SEVERITY_WARNING {
                    warnings += 1;
                }
                if msg.Severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0 {
                    let base = ptr as usize;
                    let offset = (msg.pDescription as usize)
                        .checked_sub(base)
                        .context("Invalid message pointer")?;
                    let end = offset
                        .checked_add(msg.DescriptionByteLength)
                        .context("Invalid message length")?;
                    ensure!(
                        end <= storage.len() * size_of::<usize>(),
                        "Truncated validation message"
                    );
                    let bytes =
                        std::slice::from_raw_parts(ptr.cast::<u8>().add(offset), end - offset);
                    let detail = String::from_utf8_lossy(bytes);
                    if msg.Severity.0 < D3D12_MESSAGE_SEVERITY_WARNING.0 {
                        bail!(
                            "D3D12 error {}: {}",
                            msg.ID.0,
                            detail.trim_end_matches('\0')
                        );
                    }
                    eprintln!(
                        "D3D12 warning {}: {}",
                        msg.ID.0,
                        detail.trim_end_matches('\0')
                    );
                }
            }
            queue.ClearStoredMessages();
        }
        Ok(warnings)
    }
}

fn create(adapter: &IDXGIAdapter4) -> Result<ID3D12Device> {
    let mut device = None;
    // SAFETY: The adapter is retained and the out parameter has the requested IID.
    unsafe {
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
    }
    device.context("Missing D3D12 device")
}
