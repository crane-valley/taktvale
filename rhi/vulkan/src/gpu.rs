use crate::{
    instance::{Shared, Windows},
    memory::Memory,
    pass::Key,
    support::Known,
};
use ash::{ext, khr, vk};
use std::{
    collections::HashMap,
    ffi::CString,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};
use taktvale_gpu::{Error, Result, SamplerDesc};

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn fault(place: &str, e: vk::Result) -> Error {
    let text = format!("{place}: {e}");
    match e {
        vk::Result::ERROR_DEVICE_LOST => Error::Lost(text),
        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
        | vk::Result::ERROR_OUT_OF_HOST_MEMORY
        | vk::Result::ERROR_OUT_OF_POOL_MEMORY
        | vk::Result::ERROR_TOO_MANY_OBJECTS => Error::OutOfMemory(text),
        vk::Result::ERROR_FORMAT_NOT_SUPPORTED
        | vk::Result::ERROR_FEATURE_NOT_PRESENT
        | vk::Result::ERROR_EXTENSION_NOT_PRESENT
        | vk::Result::ERROR_LAYER_NOT_PRESENT
        | vk::Result::ERROR_INCOMPATIBLE_DRIVER => Error::Unsupported(text),
        _ => Error::Invalid(text),
    }
}

pub struct Queue {
    pub raw: vk::Queue,
    pub family: u32,
    pub turn: Arc<Mutex<()>>,
}

pub struct Gpu {
    pub device: ash::Device,
    pub instance: Arc<Shared>,
    pub physical: vk::PhysicalDevice,
    pub names: Option<ext::debug_utils::Device>,
    pub chains: Option<khr::swapchain::Device>,
    pub known: Known,
    pub budget: bool,
    pub draws: Queue,
    pub copies: Queue,
    pub memory: Mutex<Memory>,
    pub samplers: Mutex<HashMap<SamplerDesc, vk::Sampler>>,
    pub passes: Mutex<HashMap<Key, vk::RenderPass>>,
    fences: Mutex<Vec<vk::Fence>>,
    semaphores: Mutex<Vec<vk::Semaphore>>,
    made: AtomicU64,
}

pub struct Parts {
    pub device: ash::Device,
    pub instance: Arc<Shared>,
    pub physical: vk::PhysicalDevice,
    pub names: Option<ext::debug_utils::Device>,
    pub chains: Option<khr::swapchain::Device>,
    pub known: Known,
    pub budget: bool,
    pub draws: Queue,
    pub copies: Queue,
}

impl Gpu {
    pub fn new(p: Parts) -> Self {
        Self {
            memory: Mutex::new(Memory::new(&p.known.memory)),
            device: p.device,
            instance: p.instance,
            physical: p.physical,
            names: p.names,
            chains: p.chains,
            known: p.known,
            budget: p.budget,
            draws: p.draws,
            copies: p.copies,
            samplers: Mutex::default(),
            passes: Mutex::default(),
            fences: Mutex::default(),
            semaphores: Mutex::default(),
            made: 0.into(),
        }
    }
    pub fn windows(&self) -> Result<&Windows> {
        let known = self.instance.windows.as_ref();
        known.ok_or_else(|| Error::unsupported("windows: the loader knows none"))
    }
    pub fn chains(&self) -> Result<&khr::swapchain::Device> {
        let known = self.chains.as_ref();
        known.ok_or_else(|| Error::unsupported("windows: this device does not present"))
    }
    pub fn count(&self) {
        self.made.fetch_add(1, Ordering::Relaxed);
    }
    pub fn made(&self) -> u64 {
        self.made.load(Ordering::Relaxed)
    }
    pub fn name(&self, object: impl vk::Handle, name: &str) {
        if let Some(names) = &self.names
            && let Ok(name) = CString::new(name)
        {
            let info = vk::DebugUtilsObjectNameInfoEXT::default()
                .object_handle(object)
                .object_name(&name);
            // SAFETY: The object was just made by this device. A name that is
            // not taken changes nothing.
            let _ = unsafe { names.set_debug_utils_object_name(&info) };
        }
    }

    pub fn submit(self: &Arc<Self>, queue: &Queue, info: vk::SubmitInfo) -> Result<Arc<Ticket>> {
        let ready = |f: &vk::Fence| {
            // SAFETY: A fence in this list belongs to nobody else.
            unsafe { self.device.get_fence_status(*f) == Ok(true) }
        };
        let known = {
            let mut fences = lock(&self.fences);
            fences
                .iter()
                .position(ready)
                .map(|at| fences.swap_remove(at))
        };
        // SAFETY: The fence is signalled, so no submission still holds it. What
        // the commands use is kept until the ticket says that they are done.
        unsafe {
            let fence = match known {
                Some(f) => self.device.reset_fences(&[f]).map(|()| f),
                None => {
                    self.count();
                    self.device.create_fence(&Default::default(), None)
                }
            }
            .map_err(|e| fault("fence", e))?;
            let done = {
                let _turn = lock(&queue.turn);
                self.device.queue_submit(queue.raw, &[info], fence)
            };
            if let Err(e) = done {
                self.device.destroy_fence(fence, None);
                return Err(fault("submit", e));
            }
            Ok(Arc::new(Ticket {
                gpu: self.clone(),
                fence,
            }))
        }
    }
    pub fn prepare(&self, fences: usize) -> Result<()> {
        let info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        for _ in 0..fences {
            self.count();
            // SAFETY: Creates an object that `Drop` destroys.
            let made = unsafe { self.device.create_fence(&info, None) };
            lock(&self.fences).push(made.map_err(|e| fault("fence", e))?)
        }
        Ok(())
    }
    pub fn semaphore(&self) -> Result<vk::Semaphore> {
        if let Some(s) = lock(&self.semaphores).pop() {
            return Ok(s);
        }
        self.new_semaphore()
    }
    pub fn prepare_semaphores(&self, count: usize) -> Result<()> {
        for _ in 0..count {
            self.give_semaphore(self.new_semaphore()?)
        }
        Ok(())
    }
    fn new_semaphore(&self) -> Result<vk::Semaphore> {
        self.count();
        // SAFETY: Creates an object that `Drop` destroys.
        unsafe { self.device.create_semaphore(&Default::default(), None) }
            .map_err(|e| fault("semaphore", e))
    }
    pub fn give_semaphore(&self, s: vk::Semaphore) {
        lock(&self.semaphores).push(s)
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: Everything that was made from the device holds a reference to
        // this object, so nothing but these lists is left.
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            for (_, s) in lock(&self.samplers).drain() {
                d.destroy_sampler(s, None)
            }
            for (_, p) in lock(&self.passes).drain() {
                d.destroy_render_pass(p, None)
            }
            for f in lock(&self.fences).drain(..) {
                d.destroy_fence(f, None)
            }
            for s in lock(&self.semaphores).drain(..) {
                d.destroy_semaphore(s, None)
            }
            lock(&self.memory).clear(d);
            d.destroy_device(None)
        }
    }
}

pub struct Ticket {
    gpu: Arc<Gpu>,
    fence: vk::Fence,
}
impl Ticket {
    pub fn done(&self) -> Result<bool> {
        // SAFETY: The fence belongs to this ticket until it is dropped.
        unsafe { self.gpu.device.get_fence_status(self.fence) }.map_err(|e| fault("fence", e))
    }
    pub fn wait(&self) -> Result<()> {
        // SAFETY: As above.
        unsafe {
            self.gpu
                .device
                .wait_for_fences(&[self.fence], true, u64::MAX)
        }
        .map_err(|e| fault("wait", e))
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        lock(&self.gpu.fences).push(self.fence)
    }
}

macro_rules! owned {
    ($($name:ident $raw:ident $destroy:ident;)*) => {$(
        pub struct $name {
            gpu: Arc<Gpu>,
            pub raw: vk::$raw,
        }
        impl $name {
            pub fn new(gpu: &Arc<Gpu>, name: &str, made: ash::prelude::VkResult<vk::$raw>) -> Result<Self> {
                gpu.count();
                let raw = made.map_err(|e| fault(name, e))?;
                gpu.name(raw, name);
                Ok(Self { gpu: gpu.clone(), raw })
            }
        }
        impl Drop for $name {
            fn drop(&mut self) {
                // SAFETY: Whoever drops it has waited for the last submission
                // that used it.
                unsafe { self.gpu.device.$destroy(self.raw, None) }
            }
        }
    )*};
}
owned! {
    View ImageView destroy_image_view;
    Frame Framebuffer destroy_framebuffer;
    CommandPool CommandPool destroy_command_pool;
    Queries QueryPool destroy_query_pool;
    SetPool DescriptorPool destroy_descriptor_pool;
    SetLayout DescriptorSetLayout destroy_descriptor_set_layout;
    RootLayout PipelineLayout destroy_pipeline_layout;
    Program Pipeline destroy_pipeline;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_device_is_told_apart_from_a_mistake() {
        let lost = fault("wait", vk::Result::ERROR_DEVICE_LOST);
        assert!(matches!(lost, Error::Lost(_)));
        let full = fault("heap", vk::Result::ERROR_OUT_OF_DEVICE_MEMORY);
        assert!(matches!(full, Error::OutOfMemory(_)));
        let other = fault("heap", vk::Result::ERROR_UNKNOWN);
        assert!(matches!(other, Error::Invalid(_)));
    }
}
