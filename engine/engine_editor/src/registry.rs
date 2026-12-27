use std::{error::Error, fmt};

use crate::{EditorWindow, WindowDescriptor};

type WindowFactory = Box<dyn Fn() -> Box<dyn EditorWindow>>;

struct RegisteredWindow {
    descriptor: WindowDescriptor,
    factory: WindowFactory,
}

/// Every kind of window the editor can open, in registration order.
#[derive(Default)]
pub struct WindowRegistry {
    windows: Vec<RegisteredWindow>,
}

impl WindowRegistry {
    pub fn register<W, F>(
        &mut self,
        descriptor: WindowDescriptor,
        factory: F,
    ) -> Result<(), RegistryError>
    where
        W: EditorWindow + 'static,
        F: Fn() -> W + 'static,
    {
        if self.descriptor(&descriptor.id).is_some() {
            return Err(RegistryError::DuplicateId(descriptor.id));
        }
        self.windows.push(RegisteredWindow {
            descriptor,
            factory: Box::new(move || Box::new(factory())),
        });
        Ok(())
    }

    pub fn descriptor(&self, id: &str) -> Option<&WindowDescriptor> {
        self.descriptors().find(|d| d.id == id)
    }

    pub fn descriptors(&self) -> impl Iterator<Item = &WindowDescriptor> {
        self.windows.iter().map(|w| &w.descriptor)
    }

    pub(crate) fn create(&self, id: &str) -> Option<(&WindowDescriptor, Box<dyn EditorWindow>)> {
        let window = self.windows.iter().find(|w| w.descriptor.id == id)?;
        Some((&window.descriptor, (window.factory)()))
    }
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RegistryError {
    DuplicateId(String),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "the id `{id}` is already registered"),
        }
    }
}

impl Error for RegistryError {}
