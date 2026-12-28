use crate::{
    gpu::{fault, lock},
    native,
};
use ash::{ext, khr, vk};
use std::{
    ffi::{CStr, c_char, c_void},
    sync::{Arc, Mutex},
};
use taktvale_gpu::{Error, Result};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Checks {
    pub core: bool,
    pub sync: bool,
    pub gpu: bool,
}
impl Checks {
    pub fn any(self) -> bool {
        self.core || self.sync || self.gpu
    }
}

const VALIDATION: &CStr = c"VK_LAYER_KHRONOS_validation";
/// Tells which features the layer switches on for its own shader code.
const OWN_NEEDS: &CStr = c"WARNING-Setting-Limit-Adjusted";

unsafe extern "system" fn hear(
    _: vk::DebugUtilsMessageSeverityFlagsEXT,
    _: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    list: *mut c_void,
) -> vk::Bool32 {
    // SAFETY: The layer passes a filled structure. The list was given when the
    // messenger was made, and outlives it.
    unsafe {
        if (*data).message_id_name_as_c_str() == Some(OWN_NEEDS) {
            return vk::FALSE;
        }
        let text = (*data).message_as_c_str().unwrap_or_default();
        lock(&*list.cast::<Mutex<Vec<String>>>()).push(text.to_string_lossy().into_owned())
    }
    vk::FALSE
}

fn settings(checks: Checks) -> Vec<(&'static CStr, vk::Bool32)> {
    let on = |b: bool| vk::Bool32::from(b);
    vec![
        (c"validate_core", on(checks.core)),
        (c"validate_sync", on(checks.sync)),
        (c"syncval_full_validation", on(checks.sync)),
        (c"syncval_shader_accesses_heuristic", on(checks.sync)),
        (
            c"syncval_load_op_after_store_op_validation",
            on(checks.sync),
        ),
        (c"gpuav_enable", on(checks.gpu)),
        (c"gpuav_mesh_shading", 0),
        (c"gpuav_validate_trace_ray", 0),
    ]
}

pub struct Windows {
    pub surfaces: khr::surface::Instance,
    pub native: native::Calls,
}

struct Messenger {
    calls: ext::debug_utils::Instance,
    raw: vk::DebugUtilsMessengerEXT,
}

pub struct Shared {
    pub raw: ash::Instance,
    pub windows: Option<Windows>,
    messenger: Option<Messenger>,
    /// The messenger holds the address of the list.
    messages: Box<Mutex<Vec<String>>>,
    _entry: ash::Entry,
}

/// A process keeps one to its end: the NVIDIA driver 621.47 crashes now and then
/// when the last instance of a process goes and another one comes.
#[derive(Clone)]
pub struct Instance(pub(crate) Arc<Shared>);

impl Instance {
    pub fn open(checks: Checks) -> Result<Self> {
        // SAFETY: Runs the initializers of the Vulkan loader of this system.
        let entry = unsafe { ash::Entry::load() }
            .map_err(|e| Error::unsupported(format!("no Vulkan loader: {e}")))?;
        // SAFETY: The entry points were just loaded.
        let version = unsafe { entry.try_enumerate_instance_version() }
            .map_err(|e| fault("instance", e))?
            .unwrap_or(vk::API_VERSION_1_0);
        if version < vk::API_VERSION_1_1 {
            return Err(Error::unsupported("the Vulkan loader is older than 1.1"));
        }
        let app = vk::ApplicationInfo::default()
            .engine_name(c"taktvale")
            .api_version(vk::API_VERSION_1_1);
        let mut layers = vec![];
        let mut extensions: Vec<*const c_char> = vec![];
        if checks.any() {
            // SAFETY: As above.
            let found = unsafe { entry.enumerate_instance_layer_properties() }
                .map_err(|e| fault("layers", e))?;
            if !found
                .iter()
                .any(|l| l.layer_name_as_c_str() == Ok(VALIDATION))
            {
                return Err(Error::unsupported(
                    "the validation layer was asked for and is not installed",
                ));
            }
            layers.push(VALIDATION.as_ptr());
            extensions.extend([
                ext::debug_utils::NAME.as_ptr(),
                ext::layer_settings::NAME.as_ptr(),
            ])
        }
        // SAFETY: As above.
        let found = unsafe { entry.enumerate_instance_extension_properties(None) }
            .map_err(|e| fault("extensions", e))?;
        let has = |name: &CStr| {
            found
                .iter()
                .any(|e| e.extension_name_as_c_str() == Ok(name))
        };
        let window = native::NAME.filter(|w| has(w) && has(khr::surface::NAME));
        if let Some(window) = window {
            extensions.extend([khr::surface::NAME.as_ptr(), window.as_ptr()])
        }
        let messages: Box<Mutex<Vec<String>>> = Box::default();
        use vk::{
            DebugUtilsMessageSeverityFlagsEXT as Severity, DebugUtilsMessageTypeFlagsEXT as Kind,
        };
        let listener = |to: *mut c_void| {
            vk::DebugUtilsMessengerCreateInfoEXT::default()
                .message_severity(Severity::WARNING | Severity::ERROR)
                .message_type(Kind::VALIDATION | Kind::PERFORMANCE)
                .pfn_user_callback(Some(hear))
                .user_data(to)
        };
        let values = settings(checks);
        let values: Vec<vk::LayerSettingEXT> = values
            .iter()
            .map(|(name, value)| vk::LayerSettingEXT {
                p_layer_name: VALIDATION.as_ptr(),
                p_setting_name: name.as_ptr(),
                ty: vk::LayerSettingTypeEXT::BOOL32,
                value_count: 1,
                p_values: (value as *const vk::Bool32).cast(),
                ..Default::default()
            })
            .collect();
        let mut values = vk::LayerSettingsCreateInfoEXT::default().settings(&values);
        let mut early = listener((&raw const *messages).cast_mut().cast());
        let mut info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_layer_names(&layers)
            .enabled_extension_names(&extensions);
        if checks.any() {
            info = info.push_next(&mut values).push_next(&mut early)
        }
        // SAFETY: Every structure outlives the call.
        let raw =
            unsafe { entry.create_instance(&info, None) }.map_err(|e| fault("instance", e))?;
        let windows = window.map(|_| Windows {
            surfaces: khr::surface::Instance::new(&entry, &raw),
            native: native::Calls::new(&entry, &raw),
        });
        let mut made = Shared {
            raw,
            windows,
            messenger: None,
            messages,
            _entry: entry,
        };
        if checks.any() {
            let calls = ext::debug_utils::Instance::new(&made._entry, &made.raw);
            let to = (&raw const *made.messages).cast_mut().cast();
            // SAFETY: The list outlives the messenger, see `Drop`.
            let raw = unsafe { calls.create_debug_utils_messenger(&listener(to), None) }
                .map_err(|e| fault("messenger", e))?;
            made.messenger = Some(Messenger { calls, raw })
        }
        Ok(Self(Arc::new(made)))
    }
}

impl Shared {
    pub fn checked(&self) -> bool {
        self.messenger.is_some()
    }
    pub fn messages(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.messages))
    }
    pub fn presents(&self, device: vk::PhysicalDevice, family: u32) -> bool {
        let known = self.windows.as_ref();
        // SAFETY: The device belongs to this instance and has the family.
        known.is_some_and(|w| unsafe { w.native.presents(device, family) })
    }
}
impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: Every device holds a reference to this object, so all of them
        // are gone.
        unsafe {
            if let Some(m) = &self.messenger {
                m.calls.destroy_debug_utils_messenger(m.raw, None)
            }
            self.raw.destroy_instance(None)
        }
    }
}
