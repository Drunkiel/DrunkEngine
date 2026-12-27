use std::{error::Error, fmt};

use ash::vk;

#[derive(Debug)]
#[non_exhaustive]
pub enum RendererError {
    /// The Vulkan loader library is missing.
    Loading(ash::LoadingError),
    /// The window could not provide its native handles.
    WindowHandle(raw_window_handle::HandleError),
    /// No GPU can draw to the window.
    NoSuitableDevice,
    Vulkan {
        operation: &'static str,
        result: vk::Result,
    },
    /// The compiled shaders are damaged.
    Shader(std::io::Error),
    /// Drawing the user interface failed.
    Ui(egui_ash_renderer::RendererError),
}

impl fmt::Display for RendererError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loading(e) => write!(f, "could not load Vulkan, is a driver installed? ({e})"),
            Self::WindowHandle(e) => write!(f, "could not get the native window handle: {e}"),
            Self::NoSuitableDevice => write!(f, "no Vulkan device can draw to this window"),
            Self::Vulkan { operation, result } => {
                write!(f, "Vulkan error: could not {operation}: {result}")
            }
            Self::Shader(e) => write!(f, "could not read the shaders: {e}"),
            Self::Ui(e) => write!(f, "could not draw the user interface: {e}"),
        }
    }
}

impl Error for RendererError {}

/// Adds a description of the failed operation to a Vulkan result.
pub(crate) trait VkResultExt<T> {
    /// `operation` completes the sentence "could not ...".
    fn context(self, operation: &'static str) -> Result<T, RendererError>;
}

impl<T> VkResultExt<T> for Result<T, vk::Result> {
    fn context(self, operation: &'static str) -> Result<T, RendererError> {
        self.map_err(|result| RendererError::Vulkan { operation, result })
    }
}
