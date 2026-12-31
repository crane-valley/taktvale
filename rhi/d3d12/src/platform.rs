use crate::{Identity, support::shader_model};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{mem::size_of, sync::OnceLock};
use windows::{
    Win32::Graphics::{Direct3D::*, Direct3D12::*, Dxgi::*},
    core::Interface,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Adapter {
    #[default]
    Hardware,
    Warp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Validation {
    #[default]
    Off,
    Debug,
    Gpu,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub adapter: Adapter,
    pub validation: Validation,
}

pub(crate) const IN_FLIGHT: usize = 3;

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

// The debug layer warns of a clear to another value than the resource was made
// for, which is only slower. For the clear of a render pass it says nothing.
fn allow_every_clear(device: &ID3D12Device) -> Result<()> {
    let mut ids = [
        D3D12_MESSAGE_ID_CLEARRENDERTARGETVIEW_MISMATCHINGCLEARVALUE,
        D3D12_MESSAGE_ID_CLEARDEPTHSTENCILVIEW_MISMATCHINGCLEARVALUE,
    ];
    let filter = D3D12_INFO_QUEUE_FILTER {
        DenyList: D3D12_INFO_QUEUE_FILTER_DESC {
            NumIDs: ids.len() as u32,
            pIDList: ids.as_mut_ptr(),
            ..Default::default()
        },
        ..Default::default()
    };
    let queue: ID3D12InfoQueue = device.cast()?;
    // SAFETY: The queue copies the filter, and the list in it outlives the call.
    unsafe { queue.AddStorageFilterEntries(&filter)? };
    Ok(())
}

impl Platform {
    pub fn open(options: Options) -> Result<Self> {
        validation(options.validation)?;
        // SAFETY: DXGI owns the adapter interfaces. Each typed output is checked
        // before use. Explicit adapter selection never falls back to WARP.
        unsafe {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))
                .context("Could not open DXGI 1.6. Check Windows and the graphics driver.")?;
            let (adapter, device) = match options.adapter {
                Adapter::Warp => {
                    let adapter: IDXGIAdapter4 = factory.EnumWarpAdapter()?;
                    let device = create(&adapter)?;
                    (adapter, device)
                }
                Adapter::Hardware => hardware(&factory)?,
            };
            if options.validation != Validation::Off {
                allow_every_clear(&device)?
            }
            Ok(Self {
                factory,
                adapter,
                device,
                validation: options.validation,
            })
        }
    }

    pub fn identity(&self) -> taktvale_gpu::Result<Identity> {
        // SAFETY: Both calls return a value.
        let (desc, driver) = unsafe {
            let desc = self.adapter.GetDesc3();
            (desc, self.adapter.CheckInterfaceSupport(&IDXGIDevice::IID))
        };
        let desc = desc.map_err(|e| taktvale_gpu::Error::Invalid(format!("adapter: {e}")))?;
        let name = desc.Description.split(|&c| c == 0).next();
        let part = |shift: u32| driver.as_ref().map_or(0, |d| d >> shift & 0xffff);
        Ok(Identity {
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
                if self.validation == Validation::Off {
                    bail!("D3D12 device removed ({reason})");
                }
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

fn hardware(factory: &IDXGIFactory6) -> Result<(IDXGIAdapter4, ID3D12Device)> {
    let mut why = None;
    for index in 0.. {
        // SAFETY: Both calls return owned values and write no application memory.
        let (adapter, desc) = unsafe {
            let order = DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE;
            let adapter: IDXGIAdapter4 = match factory.EnumAdapterByGpuPreference(index, order) {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(e) => return Err(e.into()),
            };
            let desc = adapter.GetDesc3()?;
            (adapter, desc)
        };
        if desc.Flags.contains(DXGI_ADAPTER_FLAG3_SOFTWARE) {
            continue;
        }
        match create(&adapter) {
            Ok(device) => return Ok((adapter, device)),
            Err(e) => why = why.or(Some(e)),
        }
    }
    let why = why.unwrap_or_else(|| anyhow!("Windows lists no graphics adapter"));
    Err(why.context("No adapter for Direct3D 12 with feature level 11.0 and Shader Model 6.0"))
}

fn create(adapter: &IDXGIAdapter4) -> Result<ID3D12Device> {
    let mut device = None;
    // SAFETY: The adapter is retained and the out parameter has the requested IID.
    unsafe {
        D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
    }
    let device = device.context("Missing D3D12 device")?;
    ensure!(
        shader_model(&device) >= D3D_SHADER_MODEL_6_0.0,
        "The driver has no Shader Model 6.0"
    );
    Ok(device)
}
