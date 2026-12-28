use ash::vk;
use std::ffi::c_void;

const CORE: vk::StructureType = vk::StructureType::PHYSICAL_DEVICE_FEATURES_2;

#[derive(Clone, Copy)]
pub struct Feature {
    pub name: &'static str,
    kind: vk::StructureType,
    size: usize,
    at: usize,
}

impl std::fmt::Debug for Feature {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.name)
    }
}

impl Feature {
    /// A bit of the structure that belongs to an extension. The structures of
    /// whole versions of Vulkan repeat bits that the backend asks for itself.
    pub fn of<T>(name: &'static str, bit: fn(&mut T) -> &mut vk::Bool32) -> Self
    where
        T: vk::ExtendsPhysicalDeviceFeatures2 + vk::TaggedStructure + Default,
    {
        let mut all = T::default();
        let start = (&raw const all).addr();
        Self {
            name,
            kind: T::STRUCTURE_TYPE,
            size: size_of::<T>(),
            at: std::ptr::from_mut(bit(&mut all)).addr() - start,
        }
    }
    pub fn core(
        name: &'static str,
        bit: fn(&mut vk::PhysicalDeviceFeatures) -> &mut vk::Bool32,
    ) -> Self {
        let mut all = vk::PhysicalDeviceFeatures::default();
        let start = (&raw const all).addr();
        Self {
            name,
            kind: CORE,
            size: size_of_val(&all),
            at: std::ptr::from_mut(bit(&mut all)).addr() - start,
        }
    }
    pub fn is_of_a_version(&self) -> bool {
        use vk::StructureType as T;
        [
            T::PHYSICAL_DEVICE_VULKAN_1_1_FEATURES,
            T::PHYSICAL_DEVICE_VULKAN_1_2_FEATURES,
            T::PHYSICAL_DEVICE_VULKAN_1_3_FEATURES,
        ]
        .contains(&self.kind)
    }
}

/// The structures that a list of features needs, each of them once. Every one
/// starts with its type and the next one, and holds nothing but bits.
pub struct Chain(Vec<(vk::StructureType, Vec<u64>)>);

impl Chain {
    pub fn of<'a>(all: impl IntoIterator<Item = &'a Feature>) -> Self {
        let mut out = Self(vec![]);
        for f in all {
            if f.kind != CORE && !out.0.iter().any(|b| b.0 == f.kind) {
                let mut words = vec![0; f.size.div_ceil(8)];
                words[0] = f.kind.as_raw() as u64;
                out.0.push((f.kind, words))
            }
        }
        out
    }
    pub fn link(&mut self) -> *mut c_void {
        let mut next = std::ptr::null_mut::<u64>();
        for (_, words) in &mut self.0 {
            words[1] = next.expose_provenance() as u64;
            next = words.as_mut_ptr()
        }
        next.cast()
    }
    pub fn switch_on(&mut self, f: &Feature) {
        if let Some((_, words)) = self.0.iter_mut().find(|b| b.0 == f.kind) {
            words[f.at / 8] |= 1 << (f.at % 8 * 8)
        }
    }
    fn has(&self, f: &Feature) -> bool {
        let block = self.0.iter().find(|b| b.0 == f.kind);
        block.is_some_and(|(_, words)| words[f.at / 8] >> (f.at % 8 * 8) & 0xffff_ffff != 0)
    }
}

pub fn switch_on(core: &mut vk::PhysicalDeviceFeatures, f: &Feature) {
    if f.kind == CORE {
        *bit(core, f) = vk::TRUE
    }
}
fn bit<'a>(core: &'a mut vk::PhysicalDeviceFeatures, f: &Feature) -> &'a mut vk::Bool32 {
    // SAFETY: The structure holds nothing but these bits, and the place was
    // measured in one.
    unsafe { &mut *std::ptr::from_mut(core).cast::<vk::Bool32>().add(f.at / 4) }
}

pub struct Answer {
    pub core: vk::PhysicalDeviceFeatures,
    rest: Chain,
}
impl Answer {
    pub fn has(&self, f: &Feature) -> bool {
        if f.kind == CORE {
            let mut core = self.core;
            return *bit(&mut core, f) != 0;
        }
        self.rest.has(f)
    }
}

/// Every feature belongs to Vulkan 1.1 or to an extension of the device.
pub fn ask(instance: &ash::Instance, device: vk::PhysicalDevice, all: &[Feature]) -> Answer {
    let mut rest = Chain::of(all);
    let mut core = vk::PhysicalDeviceFeatures2 {
        p_next: rest.link(),
        ..Default::default()
    };
    // SAFETY: The device belongs to the instance and has Vulkan 1.1. The call
    // fills structures that outlive it.
    unsafe { instance.get_physical_device_features2(device, &mut core) }
    Answer {
        core: core.features,
        rest,
    }
}
