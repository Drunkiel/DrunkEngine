use std::{
    ffi::{CStr, c_char, c_void},
    rc::Rc,
};

use ash::{ext, vk};
use raw_window_handle::RawDisplayHandle;

use crate::{RendererError, error::VkResultExt};

const VALIDATION_LAYER: &CStr = c"VK_LAYER_KHRONOS_validation";

pub(crate) struct Instance {
    pub entry: ash::Entry,
    pub raw: ash::Instance,
    debug: Option<DebugMessenger>,
}

struct DebugMessenger {
    loader: ext::debug_utils::Instance,
    messenger: vk::DebugUtilsMessengerEXT,
}

impl Instance {
    pub fn new(display: RawDisplayHandle) -> Result<Rc<Self>, RendererError> {
        // SAFETY: loading the system Vulkan library runs its initialisation
        // code, which we trust like any other system library.
        let entry = unsafe { ash::Entry::load() }.map_err(RendererError::Loading)?;

        let mut extensions = ash_window::enumerate_required_extensions(display)
            .context("query window system extensions")?
            .to_vec();
        let mut layers: Vec<*const c_char> = Vec::new();
        let validation = cfg!(debug_assertions) && validation_available(&entry)?;
        if validation {
            layers.push(VALIDATION_LAYER.as_ptr());
            extensions.push(ext::debug_utils::NAME.as_ptr());
        } else if cfg!(debug_assertions) {
            log::warn!("Vulkan validation layers are not installed; errors may go unnoticed");
        }

        let app_info = vk::ApplicationInfo::default()
            .application_name(c"Experimental Rust Game Engine")
            .engine_name(c"Experimental Rust Game Engine")
            .api_version(vk::API_VERSION_1_1);
        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_layer_names(&layers)
            .enabled_extension_names(&extensions);
        // SAFETY: the create info only points to data that outlives the call.
        let raw = unsafe { entry.create_instance(&create_info, None) }
            .context("create the Vulkan instance")?;

        let mut instance = Self {
            entry,
            raw,
            debug: None,
        };
        if validation {
            instance.debug = Some(DebugMessenger::new(&instance.entry, &instance.raw)?);
        }
        Ok(Rc::new(instance))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: children keep an `Rc` to the instance, so none are left. The
        // messenger was created from this instance and goes first.
        unsafe {
            if let Some(debug) = &self.debug {
                debug
                    .loader
                    .destroy_debug_utils_messenger(debug.messenger, None);
            }
            self.raw.destroy_instance(None);
        }
    }
}

/// Checks for the validation layer and the extension that reports its messages.
/// The extension may come from the driver or from the layer itself.
fn validation_available(entry: &ash::Entry) -> Result<bool, RendererError> {
    // SAFETY: no preconditions beyond a loaded `entry`.
    let layers =
        unsafe { entry.enumerate_instance_layer_properties() }.context("list Vulkan layers")?;
    if !layers
        .iter()
        .any(|l| l.layer_name_as_c_str() == Ok(VALIDATION_LAYER))
    {
        return Ok(false);
    }
    for layer in [None, Some(VALIDATION_LAYER)] {
        // SAFETY: as above; the layer was just reported as present.
        let extensions = unsafe { entry.enumerate_instance_extension_properties(layer) }
            .context("list Vulkan instance extensions")?;
        if extensions
            .iter()
            .any(|e| e.extension_name_as_c_str() == Ok(ext::debug_utils::NAME))
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl DebugMessenger {
    fn new(entry: &ash::Entry, instance: &ash::Instance) -> Result<Self, RendererError> {
        let loader = ext::debug_utils::Instance::new(entry, instance);
        let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
            .message_severity(
                vk::DebugUtilsMessageSeverityFlagsEXT::ERROR
                    | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING,
            )
            .message_type(
                vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                    | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                    | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
            )
            .pfn_user_callback(Some(log_vulkan_message));
        // SAFETY: the extension is enabled whenever this function is called,
        // and the callback matches the required signature.
        let messenger = unsafe { loader.create_debug_utils_messenger(&info, None) }
            .context("create the Vulkan debug messenger")?;
        Ok(Self { loader, messenger })
    }
}

/// Forwards validation messages to the engine log.
unsafe extern "system" fn log_vulkan_message(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    _user_data: *mut c_void,
) -> vk::Bool32 {
    if data.is_null() {
        return vk::FALSE;
    }
    // SAFETY: Vulkan passes a valid struct for the duration of the callback.
    let message = unsafe { (*data).p_message };
    if message.is_null() {
        return vk::FALSE;
    }
    // SAFETY: a non-null message is a null-terminated string.
    let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        log::error!("{message}");
    } else {
        log::warn!("{message}");
    }
    vk::FALSE
}
