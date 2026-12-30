use crate::{
    IN_FLIGHT, Options,
    platform::Platform,
    queue::{Lifetime, Queue},
    resource::transition,
};
use anyhow::{Context, Result, bail, ensure};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::{DXGI_STATUS_OCCLUDED, HWND},
        Graphics::{
            Direct3D12::*,
            Dxgi::{Common::*, *},
        },
    },
    core::Interface,
};

const FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
pub(crate) const OUTPUT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM_SRGB;
const COUNT: u32 = IN_FLIGHT as u32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Submitted,
    Occluded,
    Suspended,
}

pub(crate) struct BackBuffer {
    pub resource: ID3D12Resource,
    pub rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
}

pub(crate) struct Surface<'window> {
    views: Vec<BackBuffer>,
    heap: ID3D12DescriptorHeap,
    chain: IDXGISwapChain3,
    // Drop the application window after all DXGI interfaces.
    _window: Box<dyn HasWindowHandle + 'window>,
    pub size: [u32; 2],
    suspended: bool,
}

fn dimensions([w, h]: [u32; 2]) -> Result<()> {
    ensure!(
        (1..=8192).contains(&w) && (1..=8192).contains(&h),
        "Expected a nonzero surface up to 8192 per axis"
    );
    Ok(())
}

impl<'window> Surface<'window> {
    pub fn new(
        device: &Platform,
        queue: &Queue,
        window: Box<dyn HasWindowHandle + 'window>,
        size: [u32; 2],
    ) -> Result<Self> {
        dimensions(size)?;
        let RawWindowHandle::Win32(win) = window
            .window_handle()
            .map_err(|e| anyhow::anyhow!("Missing live Win32 window: {e}"))?
            .as_raw()
        else {
            bail!("D3D12 requires a Win32 HWND");
        };
        let hwnd = HWND(win.hwnd.get() as *mut _);
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size[0],
            Height: size[1],
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: COUNT,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            ..Default::default()
        };
        // SAFETY: The retained window provides the HWND. DXGI requires the
        // direct queue here, one sample per buffer and a non-sRGB flip format.
        let (chain, heap) = unsafe {
            let chain: IDXGISwapChain3 = device
                .factory
                .CreateSwapChainForHwnd(&queue.raw, hwnd, &desc, None, None)?
                .cast()?;
            device
                .factory
                .MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;
            let heap = device
                .device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                    NumDescriptors: COUNT,
                    ..Default::default()
                })?;
            (chain, heap)
        };
        let mut surface = Self {
            views: Vec::with_capacity(IN_FLIGHT),
            heap,
            chain,
            _window: window,
            size,
            suspended: false,
        };
        surface.bind(&device.device)?;
        Ok(surface)
    }
    fn bind(&mut self, device: &ID3D12Device) -> Result<()> {
        // SAFETY: Descriptor slots correspond one-to-one with flip buffers.
        // The sRGB view of a UNORM back buffer performs the output transfer.
        unsafe {
            let first = self.heap.GetCPUDescriptorHandleForHeapStart();
            let stride = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
            let desc = D3D12_RENDER_TARGET_VIEW_DESC {
                Format: OUTPUT,
                ViewDimension: D3D12_RTV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            for i in 0..COUNT {
                let resource = self.chain.GetBuffer::<ID3D12Resource>(i)?;
                let rtv = D3D12_CPU_DESCRIPTOR_HANDLE {
                    ptr: first.ptr + (stride * i) as usize,
                };
                device.CreateRenderTargetView(&resource, Some(&desc), rtv);
                self.views.push(BackBuffer { resource, rtv });
            }
        }
        Ok(())
    }
    pub fn resize(&mut self, platform: &Platform, queue: &mut Queue, size: [u32; 2]) -> Result<()> {
        if size.contains(&0) {
            self.suspended = true;
            return Ok(());
        }
        dimensions(size)?;
        if self.size != size || self.views.len() != IN_FLIGHT {
            queue.idle(platform)?;
            self.suspended = true;
            self.views.clear();
            // SAFETY: No client retains a buffer reference. The direct queue's
            // completion fence covers all work, including the last presentation.
            unsafe {
                self.chain.ResizeBuffers(
                    COUNT,
                    size[0],
                    size[1],
                    FORMAT,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
            }
            self.size = size;
            self.bind(&platform.device)?;
        }
        self.suspended = false;
        Ok(())
    }
    pub fn current(&self) -> Result<Option<&BackBuffer>> {
        if self.suspended {
            return Ok(None);
        }
        // SAFETY: Buffer selection belongs to DXGI, independently of frame slots.
        let i = unsafe { self.chain.GetCurrentBackBufferIndex() } as usize;
        Ok(Some(
            self.views.get(i).context("Invalid DXGI buffer index")?,
        ))
    }
    pub fn present(&self) -> Result<Presentation> {
        // SAFETY: The current buffer was transitioned to PRESENT before submission.
        let status = unsafe { self.chain.Present(1, DXGI_PRESENT(0)) };
        status.ok().context("DXGI presentation failed")?;
        Ok(if status == DXGI_STATUS_OCCLUDED {
            Presentation::Occluded
        } else {
            Presentation::Submitted
        })
    }
}

/// Window-only diagnostic path. Keep this object on the application's UI thread.
pub struct Presenter(Lifetime<Surface<'static>>);
impl Presenter {
    pub fn new(
        window: impl HasWindowHandle + 'static,
        size: [u32; 2],
        options: Options,
    ) -> Result<Self> {
        let platform = Platform::open(options)?;
        let queue = Queue::new(&platform.device)?;
        let surface = Surface::new(&platform, &queue, Box::new(window), size)?;
        Ok(Self(Lifetime {
            platform,
            queue: ManuallyDrop::new(queue),
            resources: ManuallyDrop::new(surface),
        }))
    }
    pub fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        self.0
            .resources
            .resize(&self.0.platform, &mut self.0.queue, size)
    }
    pub fn clear(&mut self, rgba: [f32; 4]) -> Result<Presentation> {
        ensure!(
            rgba.iter().all(|c| (0.0..=1.0).contains(c)),
            "Invalid linear clear colour"
        );
        let surface = &self.0.resources;
        let Some(frame) = surface.current()? else {
            return Ok(Presentation::Suspended);
        };
        let queue = &mut self.0.queue;
        let i = queue.index();
        queue.retire(&self.0.platform, i)?;
        let list = &queue.start()?.list;
        transition(
            list,
            &frame.resource,
            D3D12_RESOURCE_STATE_PRESENT,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        );
        // SAFETY: The slot's descriptor targets the live, selected back buffer.
        unsafe {
            list.ClearRenderTargetView(frame.rtv, &rgba, None);
        }
        transition(
            list,
            &frame.resource,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_PRESENT,
        );
        queue.execute(|| surface.present())
    }
    pub fn finish(&mut self) -> Result<u64> {
        self.0.queue.idle(&self.0.platform)?;
        self.0.platform.check_messages()
    }
}
