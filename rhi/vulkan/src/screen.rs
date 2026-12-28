use crate::{
    device::{IN_FLIGHT, Vulkan, look_at, one},
    format::format,
    gpu::{Gpu, View, fault, lock},
    memory::Image,
    native::{Handle, handle},
};
use ash::vk;
use raw_window_handle::HasWindowHandle;
use std::sync::{Arc, Mutex, atomic::AtomicBool};
use taktvale_gpu::*;

const PATIENCE_NS: u64 = 100_000_000;

pub(crate) struct Screen {
    pub info: SurfaceInfo,
    pub images: Vec<vk::Image>,
    pub views: Vec<View>,
    pub shown: Option<usize>,
    pub acquired: AtomicBool,
    next: usize,
    hidden: bool,
    window: Option<Window>,
    _memory: Vec<Image>,
}

#[derive(Default)]
struct Now {
    held: Option<(u32, vk::Semaphore)>,
    stale: bool,
    lost: bool,
}

struct Window {
    gpu: Arc<Gpu>,
    /// What a lost surface is made from again. `None` while there is no window.
    handle: Option<Handle>,
    surface: vk::SurfaceKHR,
    chain: vk::SwapchainKHR,
    pace: Pace,
    /// One for each image. An image that comes back tells that the display is
    /// done with its semaphore, which nothing says about a frame.
    drawn: Vec<vk::Semaphore>,
    now: Mutex<Now>,
}

struct Shape {
    size: [u32; 2],
    turn: Turn,
    count: u32,
    transform: vk::SurfaceTransformFlagsKHR,
    alpha: vk::CompositeAlphaFlagsKHR,
}

enum Found {
    Shape(Shape),
    NoArea,
    Lost,
}

impl Screen {
    pub fn raw(&self) -> Option<vk::SwapchainKHR> {
        let chain = self.window.as_ref().map(|w| w.chain);
        chain.filter(|c| *c != vk::SwapchainKHR::null())
    }
    fn blank(format: Format, window: Option<Window>) -> Self {
        Self {
            info: SurfaceInfo {
                format,
                size: [1; 2],
                turn: Turn::None,
                chain: 0,
            },
            images: vec![],
            views: vec![],
            shown: None,
            acquired: false.into(),
            next: 0,
            hidden: false,
            window,
            _memory: vec![],
        }
    }
    fn offscreen(&mut self, gpu: &Arc<Gpu>, size: [u32; 2]) -> Result<()> {
        let desc = TextureDesc::flat("surface", self.info.format, size, TextureUse::COLOR);
        desc.check(&gpu.known.support)?;
        let memory = (0..IN_FLIGHT)
            .map(|_| Image::new(gpu, &desc, vk::ImageUsageFlags::TRANSFER_SRC))
            .collect::<Result<Vec<_>>>()?;
        let images = memory.iter().map(|m| m.raw).collect();
        (self.next, self.shown) = (0, None);
        self.look(gpu, images, size, Turn::None)?;
        self._memory = memory;
        Ok(())
    }
    fn fill(&mut self, gpu: &Arc<Gpu>, shape: &Shape) -> Result<()> {
        let (format, size) = (self.info.format, shape.size);
        TextureDesc::flat("surface", format, size, TextureUse::COLOR).check(&gpu.known.support)?;
        let Some(window) = &mut self.window else {
            return Ok(());
        };
        window.settle();
        self.views.clear();
        self.images.clear();
        let images = window.chain(format, shape)?;
        self.look(gpu, images, size, shape.turn)
    }
    fn let_go(&mut self) {
        if let Some(window) = &mut self.window {
            window.settle();
            self.views.clear();
            self.images.clear();
            window.end_surface()
        }
    }
    fn look(
        &mut self,
        gpu: &Arc<Gpu>,
        images: Vec<vk::Image>,
        size: [u32; 2],
        turn: Turn,
    ) -> Result<()> {
        let format = self.info.format;
        let views = images
            .iter()
            .map(|i| look_at(gpu, *i, format, &one(0, 0), "surface"));
        (self.views, self.images) = (views.collect::<Result<_>>()?, images);
        self.info = SurfaceInfo {
            format,
            size,
            turn,
            chain: self.info.chain + 1,
        };
        Ok(())
    }
    pub fn at(&self) -> Result<usize> {
        let Some(w) = &self.window else {
            return Ok(self.next);
        };
        let held = lock(&w.now).held;
        held.map(|h| h.0 as usize)
            .ok_or_else(|| Error::invalid("the surface was not acquired"))
    }
    pub fn answer(&self) -> Result<Acquired> {
        match &self.window {
            _ if self.hidden => Ok(Acquired::Skip),
            Some(w) => w.acquire(),
            None => Ok(Acquired::Ready),
        }
    }
    pub fn signals(&self) -> Result<Option<(vk::Semaphore, vk::Semaphore)>> {
        let Some(w) = &self.window else {
            return Ok(None);
        };
        let held = lock(&w.now).held;
        let (at, free) = held.ok_or_else(|| Error::invalid("the surface was not acquired"))?;
        Ok(Some((free, w.drawn[at as usize])))
    }
    pub fn present(&mut self) -> Result<()> {
        match &mut self.window {
            Some(w) => w.present(),
            None => {
                self.shown = Some(self.next);
                self.next = (self.next + 1) % self.images.len();
                Ok(())
            }
        }
    }
}

fn unsupported(why: &str) -> Error {
    Error::unsupported(format!("a window: {why}"))
}

impl Window {
    fn acquire(&self) -> Result<Acquired> {
        let mut now = lock(&self.now);
        if now.held.is_some() {
            return Ok(Acquired::Ready);
        }
        if self.handle.is_none() {
            return Ok(Acquired::Skip);
        }
        if now.lost {
            return Ok(Acquired::Resize);
        }
        if now.stale {
            return self.outgrown();
        }
        let free = self.gpu.semaphore()?;
        // SAFETY: The semaphore is not signalled, and nothing waits for it.
        let got = unsafe {
            self.gpu
                .chains()?
                .acquire_next_image(self.chain, PATIENCE_NS, free, vk::Fence::null())
        };
        match got {
            Ok((at, outgrown)) => {
                *now = Now {
                    held: Some((at, free)),
                    stale: outgrown,
                    lost: false,
                };
                Ok(Acquired::Ready)
            }
            Err(e) => {
                self.gpu.give_semaphore(free);
                match e {
                    vk::Result::NOT_READY | vk::Result::TIMEOUT => Ok(Acquired::Skip),
                    vk::Result::ERROR_OUT_OF_DATE_KHR => {
                        now.stale = true;
                        self.outgrown()
                    }
                    vk::Result::ERROR_SURFACE_LOST_KHR => {
                        now.lost = true;
                        Ok(Acquired::Resize)
                    }
                    e => Err(fault("acquire", e)),
                }
            }
        }
    }
    fn outgrown(&self) -> Result<Acquired> {
        Ok(match self.shape([1; 2])? {
            Found::Shape(_) | Found::Lost => Acquired::Resize,
            Found::NoArea => Acquired::Skip,
        })
    }
    fn present(&mut self) -> Result<()> {
        let mut now = lock(&self.now);
        let Some((at, _)) = now.held.take() else {
            return Err(Error::invalid("the surface was not acquired"));
        };
        let (chains, images) = ([self.chain], [at]);
        let waits = [self.drawn[at as usize]];
        let info = vk::PresentInfoKHR::default()
            .swapchains(&chains)
            .image_indices(&images)
            .wait_semaphores(&waits);
        let queue = &self.gpu.draws;
        let done = {
            let _turn = lock(&queue.turn);
            // SAFETY: The image was acquired, and the submission before this
            // call signals the semaphore.
            unsafe { self.gpu.chains()?.queue_present(queue.raw, &info) }
        };
        match done {
            Ok(outgrown) => now.stale |= outgrown,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => now.stale = true,
            Err(vk::Result::ERROR_SURFACE_LOST_KHR) => now.lost = true,
            Err(e) => return Err(fault("present", e)),
        }
        Ok(())
    }

    fn shape(&self, wish: [u32; 2]) -> Result<Found> {
        use vk::{CompositeAlphaFlagsKHR as Alpha, SurfaceTransformFlagsKHR as To};
        // SAFETY: Both belong to this instance.
        let asked = unsafe {
            self.gpu
                .windows()?
                .surfaces
                .get_physical_device_surface_capabilities(self.gpu.physical, self.surface)
        };
        let can = match asked {
            Ok(can) => can,
            Err(vk::Result::ERROR_SURFACE_LOST_KHR) => return Ok(Found::Lost),
            Err(e) => return Err(fault("surface", e)),
        };
        let turn = match can.current_transform {
            To::ROTATE_90 => Turn::Quarter,
            To::ROTATE_180 => Turn::Half,
            To::ROTATE_270 => Turn::ThreeQuarters,
            _ => Turn::None,
        };
        let transform = match turn {
            Turn::None if can.supported_transforms.contains(To::IDENTITY) => To::IDENTITY,
            _ => can.current_transform,
        };
        let (low, high) = (can.min_image_extent, can.max_image_extent);
        let upright = match can.current_extent {
            vk::Extent2D {
                width: u32::MAX, ..
            } => [
                wish[0].clamp(low.width, high.width),
                wish[1].clamp(low.height, high.height),
            ],
            now => [now.width, now.height],
        };
        if upright.contains(&0) {
            return Ok(Found::NoArea);
        }
        let most = match can.max_image_count {
            0 => u32::MAX,
            n => n,
        };
        let known = can.supported_composite_alpha;
        let alpha = [Alpha::OPAQUE, Alpha::INHERIT, Alpha::PRE_MULTIPLIED]
            .into_iter()
            .find(|a| known.contains(*a))
            .unwrap_or(Alpha::POST_MULTIPLIED);
        Ok(Found::Shape(Shape {
            size: turn.size(upright),
            turn,
            count: (can.min_image_count + 1).max(IN_FLIGHT as u32).min(most),
            transform,
            alpha,
        }))
    }
    fn mode(&self) -> Result<vk::PresentModeKHR> {
        use vk::PresentModeKHR as Mode;
        if self.pace == Pace::Display {
            return Ok(Mode::FIFO);
        }
        // SAFETY: Both belong to this instance.
        let known = unsafe {
            self.gpu
                .windows()?
                .surfaces
                .get_physical_device_surface_present_modes(self.gpu.physical, self.surface)
        }
        .map_err(|e| fault("surface", e))?;
        [Mode::IMMEDIATE, Mode::MAILBOX]
            .into_iter()
            .find(|m| known.contains(m))
            .ok_or_else(|| unsupported("presenting without the display"))
    }
    fn format(&self, wanted: &[Format]) -> Result<Format> {
        let (gpu, all) = (&self.gpu, &self.gpu.windows()?.surfaces);
        // SAFETY: All belong to this instance, and the family to the device.
        let (shows, known) = unsafe {
            let (device, family) = (gpu.physical, gpu.draws.family);
            (
                all.get_physical_device_surface_support(device, family, self.surface),
                all.get_physical_device_surface_formats(device, self.surface),
            )
        };
        if !shows.map_err(|e| fault("surface", e))? {
            return Err(unsupported("this device does not present in it"));
        }
        let known = known.map_err(|e| fault("surface", e))?;
        let plain = vk::ColorSpaceKHR::SRGB_NONLINEAR;
        let formats = &gpu.known.support.formats;
        let fits = |f: &&Format| {
            let ours = (format(**f), plain);
            formats.allows(**f, FormatUse::COLOR)
                && known.iter().any(|k| (k.format, k.color_space) == ours)
        };
        let found = wanted.iter().find(fits).copied();
        found.ok_or_else(|| unsupported(&format!("none of {wanted:?}")))
    }

    fn chain(&mut self, f: Format, shape: &Shape) -> Result<Vec<vk::Image>> {
        // Not handed over as oldSwapchain: the NVIDIA driver may then lose every
        // later present of the window and still answer SUCCESS.
        self.end_chain();
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(self.surface)
            .min_image_count(shape.count)
            .image_format(format(f))
            .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
            .image_extent(vk::Extent2D {
                width: shape.size[0],
                height: shape.size[1],
            })
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(shape.transform)
            .composite_alpha(shape.alpha)
            .present_mode(self.mode()?)
            .clipped(true);
        self.gpu.count();
        let gpu = self.gpu.clone();
        let calls = gpu.chains()?;
        // SAFETY: The structure outlives the call.
        let made = unsafe { calls.create_swapchain(&info, None) };
        self.chain = made.map_err(|e| fault("swap chain", e))?;
        // SAFETY: The chain was just made.
        let images = unsafe { calls.get_swapchain_images(self.chain) }
            .map_err(|e| fault("swap chain", e))?;
        for _ in &images {
            gpu.count();
            // SAFETY: Creates an object that `end_chain` destroys.
            let made = unsafe { gpu.device.create_semaphore(&Default::default(), None) };
            self.drawn.push(made.map_err(|e| fault("semaphore", e))?)
        }
        *lock(&self.now) = Now::default();
        Ok(images)
    }
    /// An acquired image cannot be given back, so an empty submission uses up
    /// its semaphore.
    fn settle(&mut self) {
        let mut now = lock(&self.now);
        now.stale = true;
        let gpu = &self.gpu;
        if let Some((_, free)) = now.held.take() {
            let (waits, stages) = ([free], [vk::PipelineStageFlags::ALL_COMMANDS]);
            let info = vk::SubmitInfo::default()
                .wait_semaphores(&waits)
                .wait_dst_stage_mask(&stages);
            if let Ok(ticket) = gpu.submit(&gpu.draws, info) {
                let _ = ticket.wait();
            }
            gpu.give_semaphore(free)
        }
        let _turn = lock(&gpu.draws.turn);
        // SAFETY: Nobody else uses the queue meanwhile. Presenting signals no
        // fence in Vulkan 1.1.
        let _ = unsafe { gpu.device.queue_wait_idle(gpu.draws.raw) };
    }
    fn show(&mut self, handle: Handle, format: Format) -> Result<()> {
        self.surface = surface(&self.gpu, handle)?;
        if let Err(e) = self.format(&[format]) {
            self.end_surface();
            return Err(e);
        }
        lock(&self.now).lost = false;
        Ok(())
    }
    fn end_chain(&mut self) {
        let gpu = &self.gpu;
        // SAFETY: `settle` ran before, so nothing uses them any more.
        unsafe {
            for s in self.drawn.drain(..) {
                gpu.device.destroy_semaphore(s, None)
            }
            if let Some(calls) = &gpu.chains {
                calls.destroy_swapchain(self.chain, None)
            }
        }
        self.chain = vk::SwapchainKHR::null()
    }
    fn end_surface(&mut self) {
        self.end_chain();
        if let Some(w) = &self.gpu.instance.windows {
            // SAFETY: Its only swap chain is gone.
            unsafe { w.surfaces.destroy_surface(self.surface, None) }
        }
        self.surface = vk::SurfaceKHR::null()
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.settle();
        self.end_surface()
    }
}

fn surface(gpu: &Gpu, handle: Handle) -> Result<vk::SurfaceKHR> {
    gpu.count();
    // SAFETY: Whoever gave the window keeps it until `set_window` or
    // `destroy_surface` takes it from here.
    unsafe { gpu.windows()?.native.surface(handle) }
}

impl Vulkan {
    pub fn create_offscreen(&mut self, format: Format, size: [u32; 2]) -> Result<Surface> {
        let mut screen = Screen::blank(format, None);
        screen.offscreen(&self.gpu, size)?;
        Ok(self.screens.insert(screen))
    }

    /// The window has to live until the surface is destroyed, or until
    /// `set_window` takes it away.
    pub fn create_surface(
        &mut self,
        window: &impl HasWindowHandle,
        desc: &SurfaceDesc,
    ) -> Result<Surface> {
        self.gpu.chains()?;
        self.gpu.prepare_semaphores(IN_FLIGHT)?;
        let handle = handle(window)?;
        let window = Window {
            gpu: self.gpu.clone(),
            handle: Some(handle),
            surface: surface(&self.gpu, handle)?,
            chain: vk::SwapchainKHR::null(),
            pace: desc.pace,
            drawn: vec![],
            now: Mutex::new(Now {
                stale: true,
                ..Default::default()
            }),
        };
        let format = window.format(desc.formats)?;
        window.mode()?;
        let found = window.shape([1; 2])?;
        let mut screen = Screen::blank(format, Some(window));
        if let Found::Shape(shape) = found {
            screen.fill(&self.gpu, &shape)?
        }
        Ok(self.screens.insert(screen))
    }
    pub fn set_window(
        &mut self,
        surface: Surface,
        window: Option<&dyn HasWindowHandle>,
    ) -> Result<()> {
        let idle = taktvale_gpu::Device::wait_idle(self);
        let screen = self.screens.get_mut(surface)?;
        screen.let_go();
        let format = screen.info.format;
        let known = screen.window.as_mut();
        let own = known.ok_or_else(|| Error::invalid("an offscreen surface has no window"))?;
        own.handle = None;
        idle?;
        if let Some(window) = window {
            let handle = handle(window)?;
            own.show(handle, format)?;
            own.handle = Some(handle)
        }
        Ok(())
    }
    pub(crate) fn fit(&mut self, surface: Surface, size: [u32; 2]) -> Result<()> {
        let screen = self.screens.get_mut(surface)?;
        screen.hidden = size.contains(&0);
        if screen.hidden {
            return Ok(());
        }
        let Some(w) = &screen.window else {
            if size == screen.info.size {
                return Ok(());
            }
            taktvale_gpu::Device::wait_idle(self)?;
            return self.screens.get_mut(surface)?.offscreen(&self.gpu, size);
        };
        let Some(handle) = w.handle else {
            return Ok(());
        };
        let (stale, lost) = {
            let now = lock(&w.now);
            (now.stale, now.lost)
        };
        let mut found = if lost { Found::Lost } else { w.shape(size)? };
        match &found {
            Found::NoArea => return Ok(()),
            Found::Shape(s) => {
                let same = (s.size, s.turn) == (screen.info.size, screen.info.turn);
                if same && !stale {
                    return Ok(());
                }
            }
            Found::Lost => {}
        }
        taktvale_gpu::Device::wait_idle(self)?;
        let screen = self.screens.get_mut(surface)?;
        let format = screen.info.format;
        if matches!(found, Found::Lost) {
            screen.let_go();
            if let Some(w) = &mut screen.window {
                lock(&w.now).lost = true;
                w.show(handle, format)?;
                found = w.shape(size)?
            }
        }
        match found {
            Found::Shape(shape) => screen.fill(&self.gpu, &shape),
            Found::NoArea | Found::Lost => Ok(()),
        }
    }
    pub(crate) fn close(&mut self, surface: Surface) -> Result<()> {
        let idle = taktvale_gpu::Device::wait_idle(self);
        drop(self.screens.remove(surface)?);
        idle
    }
}
