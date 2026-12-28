use super::{
    Direct3d12, Shared, fault,
    format::formats,
    memory::{Core, Descriptors},
};
use crate::{IN_FLIGHT, Validation};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    os::windows::io::{FromRawHandle, OwnedHandle},
    sync::atomic::{AtomicBool, Ordering},
};
use taktvale_gpu::*;
use windows::{
    Win32::{
        Foundation::{DXGI_STATUS_OCCLUDED, HWND, RECT},
        Graphics::{
            Direct3D12::*,
            Dxgi::{Common::*, *},
        },
        UI::WindowsAndMessaging::GetClientRect,
    },
    core::Interface,
};

const COUNT: u32 = IN_FLIGHT as u32;
/// One frame on its way to the display and one that the processor works on.
const LATENCY: u32 = 2;

pub(super) struct Chain {
    raw: Shared<IDXGISwapChain3>,
    window: isize,
    pace: Pace,
    flags: DXGI_SWAP_CHAIN_FLAG,
    ready: OwnedHandle,
    covered: AtomicBool,
}

pub(super) struct Screen {
    pub info: SurfaceInfo,
    pub images: Vec<Shared<ID3D12Resource>>,
    pub places: Vec<u32>,
    pub at: usize,
    pub shown: Option<usize>,
    pub acquired: AtomicBool,
    hidden: bool,
    chain: Option<Chain>,
}

/// What a flip swap chain takes. An sRGB format is a view of the plain one.
fn buffer(format: Format) -> Option<DXGI_FORMAT> {
    Some(match format {
        Format::Bgra8Unorm | Format::Bgra8Srgb => DXGI_FORMAT_B8G8R8A8_UNORM,
        Format::Rgba8Unorm | Format::Rgba8Srgb => DXGI_FORMAT_R8G8B8A8_UNORM,
        Format::Rgb10a2Unorm => DXGI_FORMAT_R10G10B10A2_UNORM,
        _ => return None,
    })
}

fn tears(factory: &IDXGIFactory6) -> bool {
    let mut can = 0i32;
    // SAFETY: The call writes one BOOL.
    let asked = unsafe {
        factory.CheckFeatureSupport(
            DXGI_FEATURE_PRESENT_ALLOW_TEARING,
            (&raw mut can).cast(),
            size_of_val(&can) as u32,
        )
    };
    asked.is_ok() && can != 0
}

impl Chain {
    fn client(&self) -> [u32; 2] {
        let mut r = RECT::default();
        // SAFETY: The call writes `r`. A window that is gone is an error, which
        // leaves the size at zero.
        let _ = unsafe { GetClientRect(HWND(self.window as *mut _), &mut r) };
        [r.right as u32, r.bottom as u32]
    }
}

fn offscreen(core: &Core, format: Format, size: [u32; 2]) -> Result<Vec<Shared<ID3D12Resource>>> {
    let desc = TextureDesc::flat("surface", format, size, TextureUse::COLOR);
    (0..COUNT)
        .map(|_| core.texture(&desc, true).map(Shared))
        .collect()
}

impl Screen {
    fn fill(&mut self, core: &Core, colors: &Descriptors, size: [u32; 2]) -> Result<()> {
        let format = self.info.format;
        let formats = formats(format).ok_or_else(|| Error::unsupported("surface"))?;
        TextureDesc::flat("surface", format, size, TextureUse::COLOR).check(&core.support)?;
        self.images.clear();
        if let Some(chain) = &self.chain {
            let same = buffer(format).unwrap_or_default();
            core.count();
            // SAFETY: Nothing holds a buffer any more, and the GPU is idle.
            unsafe {
                let raw = &chain.raw.0;
                raw.ResizeBuffers(COUNT, size[0], size[1], same, chain.flags)
                    .map_err(|e| fault("resize", e))?;
                for i in 0..COUNT {
                    let image = raw.GetBuffer(i).map_err(|e| fault("back buffer", e))?;
                    self.images.push(Shared(image))
                }
                self.at = raw.GetCurrentBackBufferIndex() as usize
            }
        } else {
            self.images = offscreen(core, format, size)?;
            self.at = 0
        }
        self.shown = None;
        self.info.size = size;
        self.info.chain += 1;
        let desc = D3D12_RENDER_TARGET_VIEW_DESC {
            Format: formats.target,
            ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        for (image, at) in self.images.iter().zip(&self.places) {
            let to = colors.cpu(*at);
            // SAFETY: The descriptor belongs to this image alone.
            unsafe {
                let device = &core.device.0;
                device.CreateRenderTargetView(&image.0, Some(&desc), to)
            }
        }
        Ok(())
    }
    pub fn raw(&self) -> Option<&IDXGISwapChain3> {
        self.chain.as_ref().map(|c| &c.raw.0)
    }
    pub fn answer(&self) -> Result<Acquired> {
        if self.hidden {
            return Ok(Acquired::Skip);
        }
        let Some(chain) = &self.chain else {
            return Ok(Acquired::Ready);
        };
        let client = chain.client();
        if client.contains(&0) {
            return Ok(Acquired::Skip);
        }
        if self.images.is_empty() || client != self.info.size {
            return Ok(Acquired::Resize);
        }
        if chain.covered.load(Ordering::Relaxed) {
            // SAFETY: Only asks whether a picture would be seen.
            let status = unsafe { chain.raw.0.Present(0, DXGI_PRESENT_TEST) };
            if status == DXGI_STATUS_OCCLUDED {
                return Ok(Acquired::Skip);
            }
            status.ok().map_err(|e| fault("present", e))?;
            chain.covered.store(false, Ordering::Relaxed)
        }
        Ok(Acquired::Ready)
    }
    pub fn present(&mut self) -> Result<()> {
        let Some(chain) = &self.chain else {
            self.shown = Some(self.at);
            self.at = (self.at + 1) % self.images.len();
            return Ok(());
        };
        let (interval, flags) = match chain.pace {
            Pace::Display => (1, DXGI_PRESENT(0)),
            Pace::Free => (0, DXGI_PRESENT_ALLOW_TEARING),
        };
        // SAFETY: The lists that brought the buffer into its state for the
        // display were given to the queue before.
        let (status, at) = unsafe {
            let status = chain.raw.0.Present(interval, flags);
            (status, chain.raw.0.GetCurrentBackBufferIndex())
        };
        self.at = at as usize;
        let covered = status == DXGI_STATUS_OCCLUDED;
        chain.covered.store(covered, Ordering::Relaxed);
        status.ok().map_err(|e| fault("present", e))
    }
}

impl Direct3d12 {
    pub fn create_offscreen(&mut self, format: Format, size: [u32; 2]) -> Result<Surface> {
        let screen = self.blank(format)?;
        self.insert(screen, size)
    }
    fn insert(&mut self, mut screen: Screen, size: [u32; 2]) -> Result<Surface> {
        if let Err(e) = screen.fill(&self.core, &self.colors, size) {
            self.drop_screen(screen);
            return Err(e);
        }
        Ok(self.screens.insert(screen))
    }
    fn blank(&mut self, format: Format) -> Result<Screen> {
        let mut places = vec![];
        for _ in 0..COUNT {
            places.push(self.colors.places.take(1)?)
        }
        Ok(Screen {
            info: SurfaceInfo {
                format,
                size: [1; 2],
                turn: Turn::None,
                chain: 0,
            },
            images: vec![],
            places,
            at: 0,
            shown: None,
            acquired: false.into(),
            hidden: false,
            chain: None,
        })
    }

    /// The window has to live until the surface is destroyed. It holds one
    /// surface at a time.
    pub fn create_surface(
        &mut self,
        window: &impl HasWindowHandle,
        desc: &SurfaceDesc,
    ) -> Result<Surface> {
        let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
            return Err(Error::invalid("a surface needs a Win32 window"));
        };
        let known = &self.core.support.formats;
        let fits = |f: &&Format| buffer(**f).is_some() && known.allows(**f, FormatUse::COLOR);
        let format = *desc.formats.iter().find(fits).ok_or_else(|| {
            Error::unsupported(format!("a window with one of {:?}", desc.formats))
        })?;
        let chain = self.chain(handle.hwnd.get(), format, desc.pace)?;
        let size = chain.client().map(|v| v.max(1));
        let mut screen = self.blank(format)?;
        screen.chain = Some(chain);
        self.insert(screen, size)
    }
    fn chain(&self, window: isize, format: Format, pace: Pace) -> Result<Chain> {
        let platform = &self.core.platform.0;
        let place = |e| fault("swap chain", e);
        let factory = if platform.validation == Validation::Off {
            platform.factory.clone()
        } else {
            // SAFETY: Creates an object. The flag lets DXGI keep its messages.
            unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_DEBUG) }.map_err(place)?
        };
        let mut flags = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
        if pace == Pace::Free {
            if !tears(&factory) {
                return Err(Error::unsupported("presenting without the display"));
            }
            flags |= DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING
        }
        let hwnd = HWND(window as *mut _);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Format: buffer(format).unwrap_or_default(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: COUNT,
            Scaling: DXGI_SCALING_NONE,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: flags.0 as u32,
            ..Default::default()
        };
        self.core.count();
        // SAFETY: DXGI checks the window. The handle that it returns belongs to
        // the caller, who closes it.
        let (raw, ready) = unsafe {
            let made = factory.CreateSwapChainForHwnd(&self.queue.0, hwnd, &desc, None, None);
            let raw: IDXGISwapChain3 = made.and_then(|c| c.cast()).map_err(place)?;
            let only = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            only.and_then(|()| raw.SetMaximumFrameLatency(LATENCY))
                .map_err(place)?;
            let ready = OwnedHandle::from_raw_handle(raw.GetFrameLatencyWaitableObject().0);
            (raw, ready)
        };
        Ok(Chain {
            raw: Shared(raw),
            window,
            pace,
            flags,
            ready,
            covered: false.into(),
        })
    }
    fn drop_screen(&mut self, screen: Screen) {
        for at in screen.places {
            self.colors.places.give(at, 1)
        }
    }
    pub(super) fn fit(&mut self, surface: Surface, size: [u32; 2]) -> Result<()> {
        let screen = self.screens.get_mut(surface)?;
        screen.hidden = size.contains(&0);
        let size = screen.chain.as_ref().map_or(size, Chain::client);
        let fits = size == screen.info.size && !screen.images.is_empty();
        if screen.hidden || size.contains(&0) || fits {
            return Ok(());
        }
        taktvale_gpu::Device::wait_idle(self)?;
        let screen = self.screens.get_mut(surface)?;
        screen.fill(&self.core, &self.colors, size)
    }
    pub(super) fn close(&mut self, surface: Surface) -> Result<()> {
        let idle = taktvale_gpu::Device::wait_idle(self);
        let screen = self.screens.remove(surface)?;
        self.drop_screen(screen);
        idle
    }

    /// Signalled when the display takes one more frame. Wait for it once after
    /// every frame that was shown, before the input of the next one is read.
    pub fn frame_ready(&self, surface: Surface) -> Result<OwnedHandle> {
        let chain = self.screens.get(surface)?.chain.as_ref();
        let chain = chain.ok_or_else(|| Error::invalid("an offscreen surface has no pace"))?;
        let copied = chain.ready.try_clone();
        copied.map_err(|e| Error::invalid(format!("frame latency: {e}")))
    }

    /// What DXGI said since the last call. It does not reach the queue of the
    /// device.
    pub(super) fn dxgi_messages(&self) -> Result<u64> {
        if self.core.platform.0.validation == Validation::Off {
            return Ok(0);
        }
        let place = |e| fault("DXGI messages", e);
        let (mut errors, mut warnings) = (vec![], 0);
        // SAFETY: Asks for the length of each message first, and then gives it
        // aligned memory of that length.
        unsafe {
            let queue: IDXGIInfoQueue = DXGIGetDebugInterface1(0).map_err(place)?;
            for i in 0..queue.GetNumStoredMessages(DXGI_DEBUG_DXGI) {
                let mut len = 0;
                queue
                    .GetMessage(DXGI_DEBUG_DXGI, i, None, &mut len)
                    .map_err(place)?;
                let mut room = vec![0usize; len.div_ceil(size_of::<usize>())];
                let at = room.as_mut_ptr().cast::<DXGI_INFO_QUEUE_MESSAGE>();
                queue
                    .GetMessage(DXGI_DEBUG_DXGI, i, Some(at), &mut len)
                    .map_err(place)?;
                let bytes = (*at).DescriptionByteLength.saturating_sub(1);
                let text = std::slice::from_raw_parts((*at).pDescription, bytes);
                match (*at).Severity {
                    DXGI_INFO_QUEUE_MESSAGE_SEVERITY_ERROR
                    | DXGI_INFO_QUEUE_MESSAGE_SEVERITY_CORRUPTION => {
                        errors.push(String::from_utf8_lossy(text).into_owned())
                    }
                    DXGI_INFO_QUEUE_MESSAGE_SEVERITY_WARNING => warnings += 1,
                    _ => {}
                }
            }
            queue.ClearStoredMessages(DXGI_DEBUG_DXGI)
        }
        if errors.is_empty() {
            Ok(warnings)
        } else {
            Err(Error::Invalid(errors.join("\n")))
        }
    }
}
