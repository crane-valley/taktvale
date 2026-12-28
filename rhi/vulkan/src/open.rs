use crate::{
    feature::{Chain, Feature},
    gpu::{Gpu, Parts, Queue, fault},
    instance::{Instance, Shared},
    native,
    support::{Known, known},
};
use ash::{ext, khr, vk};
use std::{
    ffi::CStr,
    sync::{Arc, Mutex},
};
use taktvale_gpu::{Error, Result, Support};

#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub enum Pick {
    #[default]
    Best,
    Named(String),
}

#[derive(Clone, Default, Debug)]
pub struct Config {
    pub pick: Pick,
    pub within: Option<Support>,
    /// For calls outside of the contract. A device without them does not fit.
    pub extensions: Vec<&'static CStr>,
    pub features: Vec<Feature>,
}

struct Candidate {
    device: vk::PhysicalDevice,
    known: Known,
    families: (u32, u32),
    presents: bool,
}

/// The family that draws, and the one that only copies. A family whose copies
/// come in tiles does not fit the contract.
fn families(
    all: &[vk::QueueFamilyProperties],
    presents: impl Fn(u32) -> bool,
) -> Option<(u32, u32)> {
    use vk::QueueFlags as Flag;
    let both = Flag::GRAPHICS | Flag::COMPUTE;
    let draws = |i: &usize| all[*i].queue_flags.contains(both);
    let shows = |i: &usize| draws(i) && presents(*i as u32);
    let mut each = 0..all.len();
    let draws = each.clone().find(shows).or_else(|| each.find(draws))?;
    let copies = all.iter().position(|f| {
        let grain = f.min_image_transfer_granularity;
        f.queue_flags.contains(Flag::TRANSFER)
            && (f.queue_flags & !(Flag::TRANSFER | Flag::SPARSE_BINDING)).is_empty()
            && (grain.width, grain.height, grain.depth) == (1, 1, 1)
    });
    Some((draws as u32, copies.unwrap_or(draws) as u32))
}

fn choose(on: &Shared, config: &Config) -> Result<Candidate> {
    let instance = &on.raw;
    // SAFETY: The instance is alive, and the devices belong to it.
    let devices = unsafe { instance.enumerate_physical_devices() }
        .map_err(|e| fault("physical devices", e))?;
    let (mut fit, mut unfit) = (vec![], vec![]);
    for device in devices {
        // SAFETY: As above.
        let (properties, queues) = unsafe {
            (
                instance.get_physical_device_properties(device),
                instance.get_physical_device_queue_family_properties(device),
            )
        };
        let name = properties.device_name_as_c_str().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        if let Pick::Named(part) = &config.pick
            && !name.to_lowercase().contains(&part.to_lowercase())
        {
            unfit.push(format!("{name}: not the one that was named"));
            continue;
        }
        if properties.api_version < vk::API_VERSION_1_1 {
            unfit.push(format!("{name}: older than Vulkan 1.1"));
            continue;
        }
        let Some(families) = families(&queues, |f| on.presents(device, f)) else {
            unfit.push(format!("{name}: no queue draws and computes"));
            continue;
        };
        let queue = &queues[families.0 as usize];
        match known(instance, device, queue, config) {
            Ok(known) => fit.push(Candidate {
                device,
                known,
                families,
                presents: on.presents(device, families.0),
            }),
            Err(e) => unfit.push(format!("{name}: {e}")),
        }
    }
    if matches!(config.pick, Pick::Named(_)) && fit.len() > 1 {
        let names: Vec<&str> = fit.iter().map(|c| &c.known.name[..]).collect();
        return Err(Error::invalid(format!("that name fits {names:?}")));
    }
    let best = fit.into_iter().reduce(|a, b| {
        if (b.presents, b.known.rank()) > (a.presents, a.known.rank()) {
            b
        } else {
            a
        }
    });
    best.ok_or_else(|| Error::unsupported(format!("no Vulkan device fits: {}", unfit.join("; "))))
}

pub fn open(on: &Instance, config: &Config) -> Result<Arc<Gpu>> {
    let on = &on.0;
    let chosen = choose(on, config)?;
    let (device, extra) = device(&on.raw, &chosen)?;
    let queue = |family, turn: &Arc<Mutex<()>>| Queue {
        // SAFETY: The device was made with one queue of each family.
        raw: unsafe { device.get_device_queue(family, 0) },
        family,
        turn: turn.clone(),
    };
    let (turn, other) = (Arc::default(), Arc::default());
    let (draws, copies) = chosen.families;
    let (draws, copies) = (
        queue(draws, &turn),
        queue(copies, if copies == draws { &turn } else { &other }),
    );
    Ok(Arc::new(Gpu::new(Parts {
        names: (on.checked() && native::NAMES_OBJECTS)
            .then(|| ext::debug_utils::Device::new(&on.raw, &device)),
        chains: extra
            .chains
            .then(|| khr::swapchain::Device::new(&on.raw, &device)),
        device,
        instance: on.clone(),
        physical: chosen.device,
        known: chosen.known,
        budget: extra.budget,
        draws,
        copies,
    })))
}

struct Extra {
    budget: bool,
    chains: bool,
}

fn device(instance: &ash::Instance, chosen: &Candidate) -> Result<(ash::Device, Extra)> {
    let mut wanted = vec![chosen.families.0, chosen.families.1];
    wanted.dedup();
    let queues: Vec<_> = wanted
        .iter()
        .map(|f| {
            vk::DeviceQueueCreateInfo::default()
                .queue_family_index(*f)
                .queue_priorities(&[1.])
        })
        .collect();
    // SAFETY: The physical device belongs to the instance.
    let found = unsafe { instance.enumerate_device_extension_properties(chosen.device) }
        .map_err(|e| fault("extensions", e))?;
    let has = |name: &CStr| {
        found
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(name))
    };
    let extra = Extra {
        budget: has(ext::memory_budget::NAME),
        chains: chosen.presents && has(khr::swapchain::NAME),
    };
    let extensions = [
        extra.budget.then_some(ext::memory_budget::NAME),
        extra.chains.then_some(khr::swapchain::NAME),
        chosen.known.store_none,
    ];
    let extensions = extensions.into_iter().flatten();
    let mut names: Vec<&CStr> = extensions.chain(chosen.known.extensions.clone()).collect();
    names.sort_unstable();
    names.dedup();
    let extensions: Vec<_> = names.iter().map(|e| e.as_ptr()).collect();
    let mut chain = Chain::of(&chosen.known.enabled);
    for f in &chosen.known.enabled {
        chain.switch_on(f)
    }
    let mut info = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queues)
        .enabled_extension_names(&extensions)
        .enabled_features(&chosen.known.features);
    info.p_next = chain.link();
    // SAFETY: Every structure outlives the call.
    let device = unsafe { instance.create_device(chosen.device, &info, None) }
        .map_err(|e| fault("device", e))?;
    Ok((device, extra))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vk::QueueFlags as Flag;

    fn family(flags: Flag, grain: u32) -> vk::QueueFamilyProperties {
        let side = vk::Extent3D {
            width: grain,
            height: grain,
            depth: grain,
        };
        vk::QueueFamilyProperties::default()
            .queue_flags(flags)
            .queue_count(1)
            .min_image_transfer_granularity(side)
    }

    #[test]
    fn only_a_queue_that_copies_any_part_is_taken_for_loading() {
        let all = Flag::GRAPHICS | Flag::COMPUTE | Flag::TRANSFER;
        let any = |_| true;
        let one = [family(all, 1)];
        assert_eq!(families(&one, any), Some((0, 0)));
        let video = Flag::TRANSFER | Flag::VIDEO_DECODE_KHR;
        let many = [
            family(Flag::COMPUTE | Flag::TRANSFER, 1),
            family(all, 1),
            family(video, 1),
            family(Flag::TRANSFER, 16),
            family(Flag::TRANSFER, 1),
        ];
        assert_eq!(families(&many, any), Some((1, 4)));
        assert_eq!(families(&many[..4], any), Some((1, 1)));
        assert_eq!(families(&many[..1], any), None);
    }

    #[test]
    fn a_family_that_presents_comes_first() {
        let all = Flag::GRAPHICS | Flag::COMPUTE | Flag::TRANSFER;
        let two = [family(all, 1), family(all, 1)];
        assert_eq!(families(&two, |f| f == 1), Some((1, 1)));
        assert_eq!(families(&two, |_| false), Some((0, 0)))
    }
}
